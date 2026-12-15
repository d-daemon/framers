# Framers

![Rust](https://img.shields.io/badge/Rust-orange?style=flat-square&logo=rust&logoColor=white)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Unix-blue?style=flat-square)

Framers runs your shell inside a bordered terminal frame while keeping its
native prompt and line editor.

![framers basic](images/screenshot-3.png)

## Framers with Starship

![framers with starship](images/screenshot-1.png)

## Configuration menu

![framers with option menu](images/screenshot-2.png)

## Install

Download the archive for your platform and architecture from the
[latest release](https://github.com/d-daemon/framers/releases/latest).

### macOS and Linux

Extract the command-line archive, then install and run Framers:

```sh
sh install.sh
"$HOME/.local/share/framers/framers"
```

Add `$HOME/.local/share/framers` to your `PATH` to run `framers` by name.

On macOS, you can instead download the `-app.zip` archive and install the app:

```sh
sh install.sh
```

Then open `~/.local/share/framers/Framers.app`. On Linux, extract the separate
`-desktop.tar.gz` archive and run `sh install.sh` to add an application-menu
launcher.

### Windows

Extract the Windows archive, then run the installer in PowerShell:

```powershell
.\install.ps1
```

You can run `.\framers.exe` directly from the extracted folder.

## Use

```text
framers [--config PATH] [--shell PATH] [--no-profile] [--no-border] [-- SHELL_ARGS...]
framers --gen-config [--config PATH]
```

Framers starts your default shell. Pass shell-specific arguments after `--`.
Run `framers --help` for all options.

- **Ctrl+O** — open or close settings
- **Arrow keys**, **Enter**, and **Space** — navigate and change settings
- **s** — save settings; **Escape** — close without saving
- **Ctrl+/**, then **Ctrl+\\** — stop the shell and exit

The mouse wheel scrolls terminal output by default. Change it to shell command
history in settings. Alternate-screen apps use the full viewport.

## Configuration

Use `--gen-config` to create the default settings file, or press **Ctrl+O** to
customize the frame, theme, colors, title, and scrolling behavior.

The **Terminal** setting selects Terminal or WezTerm for the macOS app, and
Command Prompt or PowerShell for Windows. Restart Framers after changing it.

### Apply Framers on Terminal Start

<details>
<summary>WezTerm + zsh</summary>

1. Open your `wezterm.lua` configuration file
2. Add the following line to set the default program to Framers with Zsh as the
shell:

    ```lua
    config.default_prog = { wezterm.home_dir .. "/.local/share/framers/framers", "--shell", "/bin/zsh", "--", "-il" }
    ```

3. Save the configuration file and restart WezTerm for the changes to take effect.

</details>

<details>
<summary>PowerShell 7</summary>

   1. Open `PowerShell`
   2. Enter `ctrl + ,` to open the settings menu
   3. Under `Profiles`, select `PowerShell`
   4. Under `Command Line`, enter `$HOME/.local/share/framers/framers.exe --shell pwsh.exe`
   5. Save and restart PowerShell

</details>

## Build and contribute

Install and run from source with Rust:

```sh
cargo install --path . --locked
framers
```

Before submitting changes, run:

```sh
mise run check
```

Build a release binary with `mise run build`. On macOS, use
`mise run package-macos` to build and package the app. Installer checks are
available as `mise run test-install-unix`, `mise run test-install-macos`,
and `mise run test-install-windows`.

## License

GPL-3.0-or-later; see [LICENSE](./LICENSE).
