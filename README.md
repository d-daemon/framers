# Framers - Lightweight terminal frame

<!-- <p align="center">
  <img src="images/framers-snow.png" alt="Framers Snow terminal icon" width="160">
</p> -->

![Rust](https://img.shields.io/badge/Rust-orange?style=flat-square&logo=rust&logoColor=white)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Unix-blue?style=flat-square)

`Framers` is an interactive shell inside a terminal frame that keeps your
shell's native prompt and line editor. Enjoy a lightweight render in a
bordered viewport.

![framers screenshot 1](images/screenshot-1.png)

![framers screenshot 2](images/screenshot-2.png)

## Install and run

```sh
cargo install --path . --locked
framers
```

Desktop bundles are available in GitHub releases for macOS and Linux. The
macOS app opens Framers in Terminal or WezTerm and keeps its own Dock icon while
the session is running; the terminal application retains its separate Dock
icon. Quitting the Framers Dock app does not close the terminal session. The
Linux bundle includes an installer for a desktop launcher that opens Framers
in the default terminal. The Windows release executable includes the
application icon.

To build the macOS app bundle locally:

```sh
cargo build --release --locked
packaging/macos/package.sh target/release/framers target 0.1.0
```

The app is written to `target/Framers.app`.

## Controls

- **Ctrl+O** — open or close the settings menu
- **Arrow keys**, **Enter**, and **Space** — navigate and change settings
- **s** — save settings; **Escape** — close without saving (changes remain for this session)
- **`Ctrl+/`**, then **`Ctrl+\`** — stop the shell and exit

The mouse wheel scrolls terminal output by default. Change it to shell command
history in the settings menu. Alternate-screen apps use the full viewport.

## Options and configuration

```text
framers [--config PATH] [--shell PATH] [--no-profile] [--no-border] [-- SHELL_ARGS...]
framers --gen-config [--config PATH]
```

The default config is `~/.config/framers/config.toml`. Use `--gen-config` to
create it, or open the settings menu with **Ctrl+O** to customize the frame,
theme, colors, title, and scrolling behavior.

The settings menu's **Terminal** choice selects Terminal or WezTerm for the
macOS app bundle, and cmd or PowerShell (`pwsh`) as the shell on Windows. Save
the choice and launch Framers again for it to take effect. On Windows,
`framers` does not change or bypass PowerShell execution policies. macOS
command-line launches continue to use `$SHELL` (or `/bin/zsh`).

## Contributing and development

Run the checks from the repository root before submitting changes:

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked -- -D warnings
```

Build a release executable with `cargo build --release --locked`. The executable
is written to `target/release/framers` (`framers.exe` on Windows).

To validate and create a source-package archive for publishing,
run `cargo package --locked`; the archive is written to `target/package/`.

## Releases

Releases use `vMAJOR.MINOR.PATCH` tags that match the version in `Cargo.toml`.
Pushing a matching tag runs release checks, publishes to crates.io, and creates
a GitHub release with Linux x86_64, macOS x86_64/ARM64, and Windows x86_64
binaries. The first crates.io publish must be done manually; then configure a
crates.io Trusted Publisher for this repository's `release.yml` workflow and
`crates.io` environment before tagging the next version.

## License

Copyright (C) 2026 Armani Tran Ung. Licensed under GPL-3.0-or-later; see
[LICENSE](./LICENSE).
