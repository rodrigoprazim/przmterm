# Security

## Reporting a vulnerability

Please report a vulnerability privately, not in a public issue: on GitHub,
open the repository's **Security** tab and choose **Report a vulnerability**
(GitHub's private vulnerability reporting). Say what you found, the version
(*About PrzmTerm*, or `przm --version`), the system, and how to
reproduce it. A proof of concept helps; please use test hosts and fictional
data, never real credentials.

The report stays private while a fix is prepared. The fix goes out in a
release with a line under **Security** in [CHANGELOG.md](CHANGELOG.md), and
the reporter is credited there unless they ask not to be.

## Supported versions

Fixes go into the newest release only (from 1.0.0, the newest 1.x). The
built-in update check offers it; older versions are not patched.

## What is in scope

- The desktop app (`PrzmTerm`) and the command line (`przm`), including
  `przm mcp`.
- How PrzmTerm handles what servers and devices send: SSH, Telnet, serial,
  SFTP, SCP, Xmodem, Ymodem and Zmodem, terminal escape sequences.
- Stored secrets: the password vault, the system keychain, host keys.
- Files PrzmTerm reads: backups and exports (`.przm`), imports from other
  terminals, scripts.
- The updater and the release signatures.

Out of scope: what a user chooses to do with their own access (a session's
*AI access* set to *full*, a script they wrote, a tunnel they open to
everyone with `0.0.0.0`), and weaknesses of a server PrzmTerm connects to.

## Verifying a release

Every release's `SHA256SUMS.txt` is signed with the release key in
[docs/release-key.asc](docs/release-key.asc); its fingerprint and the
commands to check a download are in the [README](README.md#install). The
updater installs a release only when that signature and the file's checksum
match.
