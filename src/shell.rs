use std::io::{Read, Write};
use std::ops::{Deref, DerefMut};

use anyhow::{Context, Result, bail};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::config::Config;

pub struct SpawnedShell {
    pub master: Box<dyn MasterPty + Send>,
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub child: ManagedChild,
}

pub type ShellSession = SpawnedShell;

impl SpawnedShell {
    #[allow(dead_code)]
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        self.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("resizing shell PTY")
    }
}

pub struct ManagedChild(Box<dyn Child + Send + Sync>);

impl ManagedChild {
    pub fn stop(&mut self) -> Result<()> {
        if let Some(status) = self
            .0
            .try_wait()
            .context("checking shell status before stopping")?
        {
            let _ = status;
            return Ok(());
        }

        if let Err(kill_error) = self.0.kill() {
            if let Some(status) = self
                .0
                .try_wait()
                .context("re-checking shell status after failed stop")?
            {
                let _ = status;
                return Ok(());
            }
            return Err(kill_error).context("stopping shell");
        }

        Ok(())
    }
}

impl Deref for ManagedChild {
    type Target = dyn Child + Send + Sync;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl DerefMut for ManagedChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.0
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        match self.0.try_wait() {
            Ok(Some(_)) => {}
            Ok(None) => stop_child(&mut *self.0),
            Err(error) => {
                eprintln!("framers: failed to check child shell status: {error}");
                stop_child(&mut *self.0);
            }
        }
    }
}

fn stop_child(child: &mut (dyn Child + Send + Sync)) {
    if let Err(kill_error) = child.kill() {
        eprintln!("framers: failed to stop child shell: {kill_error}");
        match child.try_wait() {
            Ok(Some(_)) => {
                if let Err(wait_error) = child.wait() {
                    eprintln!("framers: failed to reap exited child shell: {wait_error}");
                }
            }
            Ok(None) => {
                eprintln!("framers: child shell may still be running after kill failed");
            }
            Err(status_error) => {
                eprintln!("framers: failed to re-check child shell status: {status_error}");
            }
        }
        return;
    }

    if let Err(wait_error) = child.wait() {
        eprintln!("framers: failed to wait for stopped child shell: {wait_error}");
    }
}

pub fn spawn(config: &Config, cols: u16, rows: u16) -> Result<ShellSession> {
    validate_options(config)?;

    let system = native_pty_system();
    let pair = system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .context("opening pseudo-terminal")?;

    let command = build_shell_command(config);

    let child = ManagedChild(
        pair.slave
            .spawn_command(command)
            .with_context(|| format!("starting shell {}", config.shell.display()))?,
    );
    drop(pair.slave);

    let reader = pair
        .master
        .try_clone_reader()
        .context("cloning PTY reader")?;
    let writer = pair.master.take_writer().context("opening PTY writer")?;

    Ok(SpawnedShell {
        master: pair.master,
        reader,
        writer,
        child,
    })
}

fn build_shell_command(config: &Config) -> CommandBuilder {
    let mut command = CommandBuilder::new(&config.shell);
    for arg in platform_default_args(config) {
        command.arg(arg);
    }
    for arg in &config.shell_args {
        command.arg(arg);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command
}

#[cfg(target_os = "windows")]
fn validate_options(config: &Config) -> Result<()> {
    if config.no_profile && !is_powershell(config) {
        bail!("--no-profile requires a PowerShell executable on Windows");
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn validate_options(config: &Config) -> Result<()> {
    if config.no_profile {
        bail!("--no-profile is only supported when running PowerShell on Windows");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn platform_default_args(config: &Config) -> Vec<&'static str> {
    if config.shell_args.is_empty() {
        vec!["-i"]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portable_pty::{ChildKiller, ExitStatus};
    use std::{
        collections::VecDeque,
        ffi::OsString,
        io,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    #[derive(Debug)]
    struct ExitedChildKiller;

    impl ChildKiller for ExitedChildKiller {
        fn kill(&mut self) -> io::Result<()> {
            Err(io::Error::other("process already exited"))
        }

        fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
            Box::new(Self)
        }
    }

    #[derive(Debug)]
    struct ExitedChild {
        statuses: VecDeque<Option<ExitStatus>>,
        waits: Arc<AtomicUsize>,
    }

    impl ChildKiller for ExitedChild {
        fn kill(&mut self) -> io::Result<()> {
            Err(io::Error::other("process already exited"))
        }

        fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
            Box::new(ExitedChildKiller)
        }
    }

    impl Child for ExitedChild {
        fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            Ok(self.statuses.pop_front().unwrap_or(None))
        }

        fn wait(&mut self) -> io::Result<ExitStatus> {
            self.waits.fetch_add(1, Ordering::SeqCst);
            Ok(ExitStatus::with_exit_code(0))
        }

        fn process_id(&self) -> Option<u32> {
            Some(1)
        }

        #[cfg(windows)]
        fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
            None
        }
    }

    #[test]
    fn failed_kill_rechecks_and_reaps_child_that_exited_in_race() {
        let waits = Arc::new(AtomicUsize::new(0));
        let child = ManagedChild(Box::new(ExitedChild {
            statuses: VecDeque::from([None, Some(ExitStatus::with_exit_code(0))]),
            waits: Arc::clone(&waits),
        }));

        drop(child);

        assert_eq!(waits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stop_rechecks_child_that_exits_during_the_stop_request() {
        let waits = Arc::new(AtomicUsize::new(0));
        let mut child = ManagedChild(Box::new(ExitedChild {
            statuses: VecDeque::from([None, Some(ExitStatus::with_exit_code(0))]),
            waits: Arc::clone(&waits),
        }));

        child.stop().unwrap();

        assert_eq!(waits.load(Ordering::SeqCst), 0);
    }

    fn test_config(shell: &str, shell_args: Vec<OsString>, no_profile: bool) -> Config {
        Config {
            shell: shell.into(),
            shell_overridden: false,
            shell_args,
            no_profile,
            no_border: false,
            config_path: None,
        }
    }

    #[test]
    fn builds_command_and_preserves_passed_arguments() {
        let config = test_config(
            "/bin/test-shell",
            vec![OsString::from("-c"), OsString::from("echo ok")],
            false,
        );

        let argv = build_shell_command(&config).get_argv().clone();

        assert_eq!(argv[0], OsString::from("/bin/test-shell"));
        assert_eq!(argv[1], OsString::from("-c"));
        assert_eq!(argv[2], OsString::from("echo ok"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_builder_adds_interactive_flag_only_for_default_arguments() {
        let default = test_config("/bin/zsh", Vec::new(), false);
        assert_eq!(
            build_shell_command(&default).get_argv(),
            &vec![OsString::from("/bin/zsh"), OsString::from("-i")]
        );

        let explicit = test_config(
            "/bin/zsh",
            vec![OsString::from("-c"), OsString::from("echo ok")],
            false,
        );
        assert_eq!(
            build_shell_command(&explicit).get_argv(),
            &vec![
                OsString::from("/bin/zsh"),
                OsString::from("-c"),
                OsString::from("echo ok"),
            ]
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_powershell_builder_uses_native_flags_and_passes_arguments() {
        let logo_only = test_config("pwsh.exe", Vec::new(), false);
        assert_eq!(
            build_shell_command(&logo_only).get_argv(),
            &vec![OsString::from("pwsh.exe"), OsString::from("-NoLogo")]
        );

        let no_profile = test_config(
            "powershell.exe",
            vec![
                OsString::from("-Command"),
                OsString::from("Write-Output ok"),
            ],
            true,
        );
        assert_eq!(
            build_shell_command(&no_profile).get_argv(),
            &vec![
                OsString::from("powershell.exe"),
                OsString::from("-NoLogo"),
                OsString::from("-NoProfile"),
                OsString::from("-Command"),
                OsString::from("Write-Output ok"),
            ]
        );
    }
}

#[cfg(target_os = "windows")]
fn platform_default_args(config: &Config) -> Vec<&'static str> {
    if !is_powershell(config) {
        return Vec::new();
    }
    if config.no_profile {
        vec!["-NoLogo", "-NoProfile"]
    } else {
        vec!["-NoLogo"]
    }
}

#[cfg(target_os = "windows")]
fn is_powershell(config: &Config) -> bool {
    config
        .shell
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("pwsh")
                || name.eq_ignore_ascii_case("pwsh.exe")
                || name.eq_ignore_ascii_case("powershell.exe")
        })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_default_args(config: &Config) -> Vec<&'static str> {
    if config.shell_args.is_empty() {
        vec!["-i"]
    } else {
        Vec::new()
    }
}
