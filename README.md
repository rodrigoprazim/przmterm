# PrzmTerm

[![CI](https://github.com/rodrigoprazim/przmterm/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/rodrigoprazim/przmterm/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/rodrigoprazim/przmterm?include_prereleases&sort=semver)](https://github.com/rodrigoprazim/przmterm/releases)
[![Downloads](https://img.shields.io/github/downloads/rodrigoprazim/przmterm/total)](https://github.com/rodrigoprazim/przmterm/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
[![Rust](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#install)
[![Stars](https://img.shields.io/github/stars/rodrigoprazim/przmterm?style=flat)](https://github.com/rodrigoprazim/przmterm/stargazers)
[![Visitors](https://hits.sh/github.com/rodrigoprazim/przmterm.svg?label=visitors)](https://hits.sh/github.com/rodrigoprazim/przmterm/)

A native terminal client for SSH, Telnet and serial consoles, for anyone who
works on servers, cloud VMs, home labs or network gear: a session tree with
inherited settings, logging and automation. Written in Rust, one binary per
platform for macOS, Windows and Linux. No Electron, no web view.

> **Status:** 0.9.0 is out; 1.0.0 is being prepared through release
> candidates. See the [roadmap](ROADMAP.md).

## Goals

- **Native and fast.** egui on the GPU; the terminal grid has its own wgpu
  renderer, glyphs drawn once into an atlas.
- **Built for network gear.** Serial with BREAK, Telnet, legacy SSH algorithms
  per session, and sessions imported from SecureCRT, PuTTY, MTPuTTY,
  Xshell, MobaXterm, ZOC, iTerm2, Royal TS, WezTerm and OpenSSH's config.
- **Everything is a command.** The GUI, the `przm` CLI, scripts and an MCP server
  call the same command bus.
- **Plain-text configuration.** Sessions are TOML files you can keep in Git.
  Passwords live in the OS keychain, never in the files.

## Install

Download the file for your system from the
[releases](https://github.com/rodrigoprazim/przmterm/releases). To remove
PrzmTerm, delete what you installed, and the settings folder if you no
longer want your sessions (see
[Sessions and folders](docs/GUIDE.md#sessions-and-folders)).

- **Windows:** open the `.msi` (Windows Installer). It asks whether to
  install only for you (no administrator needed) or for everyone (Program
  Files, needs an administrator), adds PrzmTerm to the Start menu and can
  put `przm` (the command line) on the PATH; it is removed in *Settings ›
  Apps*. It installs over a copy from the setup program of 1.0.0-rc.20 and
  earlier, in the same folder, and takes its place in *Apps*.
  Or unpack the `.zip` anywhere and run `PrzmTerm.exe` (the desktop app)
  or `przm.exe`. Or take the portable program, `…-portable.exe`: one file
  that needs no installing and keeps its settings, sessions and vault in
  *PrzmTerm Data* beside it, not in your user folder, so it can live on a
  USB stick or in a folder of its own. It stays portable while "portable"
  is in its name; any copy becomes portable with a file or folder named
  `portable` next to it. The files are not signed yet (see
  [Code signing policy](#code-signing-policy)), so the first time Windows
  shows *Windows protected your PC*: choose *More info › Run anyway*.
- **macOS:** open the `.dmg` and drag PrzmTerm to Applications. The app is
  universal (Apple Silicon and Intel) but not notarised, which needs a paid
  Apple account, so the first time macOS refuses to open it: go to
  *System Settings › Privacy & Security* and choose *Open Anyway* (once).
  When macOS asks whether PrzmTerm may find devices on your local network,
  allow it, or hosts on your network cannot be reached. The command line is
  inside the app; to type `przm` in Terminal:
  `sudo ln -s /Applications/PrzmTerm.app/Contents/MacOS/przm /usr/local/bin/przm`.
- **With a package manager:** on macOS,
  `brew install --cask rodrigoprazim/przmterm/przmterm` (Homebrew, from the
  tap [rodrigoprazim/homebrew-przmterm](https://github.com/rodrigoprazim/homebrew-przmterm),
  once called `rodrigoprazim/tap`, a name that still works; it also puts
  `przm` on the PATH); on Windows, from 1.0.0,
  `winget install RodrigoPrazim.PrzmTerm` (the `.msi` for you; add
  `--scope machine` for everyone). Either way PrzmTerm then updates itself
  as below.
- **Linux** (x86_64, Ubuntu 22.04, Debian 12, Fedora 36, RHEL / Rocky /
  AlmaLinux 9 or newer, a desktop with OpenGL or Vulkan): on Ubuntu and
  Debian, open the `.deb` (or
  `sudo apt install ./przmterm-…-linux-x86_64.deb`); on Fedora, RHEL, Rocky,
  AlmaLinux and openSUSE, the `.rpm` (or
  `sudo dnf install ./przmterm-…-linux-x86_64.rpm`). Both put PrzmTerm in
  the applications menu and `przm` on the PATH. Elsewhere, unpack the
  `.tar.gz` and run `przmterm`. For serial ports, add yourself to the
  `dialout` group (`sudo usermod -aG dialout $USER`, then log in again).

*Help* › *Check for Updates*
looks for a newer release on GitHub; PrzmTerm also looks when it starts,
opens that window when it finds one and shows it in the status bar. The
window shows what is new; *Skip This Version* keeps it from opening for that
release, until a newer one comes out.
*Install and Restart* downloads the release, checks it against the signed
checksums below, and replaces this copy: PrzmTerm.app on macOS, the
programs in their folder elsewhere; a copy installed with the Windows
`.msi` (or the setup program before it) is updated by the new `.msi`, for
everyone or for you as before, one installed from the `.deb` or the `.rpm`
by the new package (Linux asks for your password), and the portable
program by the new portable program, under the same name. When it cannot (no right to write
there), the checked file is left in Downloads and opened. The download
goes to a new folder of a random name (for you alone on Linux and macOS),
and the file is checked against the signed checksum again right where it
is used: an archive is unpacked from the bytes that were checked, and the
Windows `.msi` is checked, and kept from changing, when PrzmTerm restarts
to install it: a copy of PrzmTerm waits for it to quit, runs Windows
Installer (`msiexec`, which shows its progress and, for everyone, asks for
an administrator) and starts the new version. *Skip This
Version* stops a release from being announced at start. Nothing is
downloaded or installed until you click.

`SHA256SUMS.txt` lists every file's checksum. When it comes with
`SHA256SUMS.txt.asc`, that is signed with the release key in
[docs/release-key.asc](docs/release-key.asc), fingerprint
`7DD0 DEC1 0FB0 F51E E1AD 6455 96A1 88FD 92F2 8ECF` (expires 2031-11-07):

```sh
gpg --import docs/release-key.asc
gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt
sha256sum --check --ignore-missing SHA256SUMS.txt
```

## Build

Requires Rust 1.95 or newer, and on Linux the D-Bus headers for saved
passwords (`libdbus-1-dev` on Debian and Ubuntu, `dbus-devel` on Fedora
and RHEL).

```sh
git clone https://github.com/rodrigoprazim/przmterm
cd przmterm
cargo run --release            # desktop app (przmterm)
cargo run --release -p przmterm-cli -- --help   # CLI (przm)
```

The terminal grid is drawn with wgpu. If text looks wrong on a graphics
driver, `PRZMTERM_RENDERER=egui` paints it with egui instead, as before
0.9.0.

## Using PrzmTerm

Type `user@host:port` in **Quick connect**, or create sessions with **+**
next to *Sessions* and double-click one to connect. Sessions live in folders
that pass their settings down (user name, keyword set, logging…), and every
setting is a plain TOML file you can edit, keep in Git or sync between
computers. Passwords go to the system keychain or to an encrypted vault,
never to those files.

- **[User guide](docs/GUIDE.md):** sessions and folders, connecting, the
  password vault, serial and Telnet, tunnels and jump hosts, splits and tab
  groups, buttons, shortcuts and triggers, keyword highlighting, logging,
  SFTP, SCP and Zmodem, `przm run`, AI assistants (MCP), backups and moving
  from another terminal.
- **[Configuration reference](docs/CONFIG.md):** every file and setting, and
  what stays compatible from 1.0 on.
- **[Scripting reference](docs/SCRIPTING.md):** everything a Rhai script can
  do, with examples.

| Action | Linux / Windows | macOS |
| --- | --- | --- |
| New tab (same session, no new login) | Ctrl+Shift+T | ⌘⇧T |
| New PrzmTerm tab (to connect to another host) | Ctrl+Shift+N | ⌘⇧N |
| Split: grid / side by side / stacked | Ctrl+Shift+G / D / E | ⌘⇧G / D / E |
| Copy / paste | Ctrl+Shift+C / Ctrl+Shift+V | ⌘C / ⌘V |
| Hide / show the session list | Ctrl+Shift+S | ⌘⇧S |
| Zoom the font in / out, reset | Ctrl+wheel, Ctrl+= / Ctrl+- / Ctrl+0 | ⌘+wheel or pinch, ⌘= / ⌘- / ⌘0 |

A sample configuration is in [examples/config](examples/config). Try it with
`PRZMTERM_HOME=examples/config cargo run`.

## Workspace

| Crate | Role |
| --- | --- |
| `przmterm-core` | Command bus, shared types |
| `przmterm-transport` | `Transport` trait; SSH, Telnet, serial and local implementations |
| `przmterm-term` | Escape-sequence parser, grid, scrollback |
| `przmterm-session` | Session files and inheritance |
| `przmterm-script` | Rhai scripts that drive a session |
| `przmterm-connect` | A session's transport: jump hosts, vault entries, saved passwords |
| `przmterm-cli` | The `przm` binary |
| `przmterm-app` | The `przmterm` desktop binary |

## Code signing policy

Releases are built from this repository's source by the
[release workflow](.github/workflows/release.yml) on GitHub Actions. Their
checksums are signed with the release key (see [Install](#install)). Windows
executables are not signed yet: the free code signing of the
[SignPath Foundation](https://signpath.org) is for projects with a wider
following, and PrzmTerm will apply again once it has one. The workflow is
ready to sign through SignPath, each signing approved by hand.

| Role | Who |
| --- | --- |
| Committers and reviewers | [Rodrigo Prazim](https://github.com/rodrigoprazim) |
| Approvers | [Rodrigo Prazim](https://github.com/rodrigoprazim) |

**Privacy:** PrzmTerm does not send any information to other networked
systems unless the user asks for it: it connects to the hosts you open and,
when it starts, asks GitHub for the list of PrzmTerm releases to tell you of
a newer one (turn that off in *Check for Updates*), and downloads a release
only when you choose to install it. No telemetry.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). PrzmTerm is a clean-room project: it
reproduces workflows from public documentation and everyday use, never from
another vendor's code or assets.

## Security

To report a vulnerability, see [SECURITY.md](SECURITY.md): privately,
through GitHub's *Report a vulnerability*, not in a public issue.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT) at your option.
