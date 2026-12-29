# Versioning and releases

## Scheme

PrzmTerm follows [Semantic Versioning](https://semver.org/). Every crate in the
workspace shares one version, set once in the root `Cargo.toml`
(`[workspace.package] version`).

| Change | Before 1.0 | From 1.0 |
| --- | --- | --- |
| A roadmap version (new features) | `0.Y.0` | `X.Y.0` |
| Bug fixes only | `0.Y.Z` | `X.Y.Z` |
| Breaking change to config files or CLI | `0.Y.0` | `X.0.0` |
| Release candidate | — | `1.0.0-rc.N` |

Each `0.Y.0` maps to one entry in [ROADMAP.md](../ROADMAP.md), from 0.1.0 to 1.0.0.

## Development versions

Between releases, `main` carries the next version with a `-dev` suffix, for
example `0.2.0-dev` right after 0.1.0 ships. Builds from `main` therefore
never claim to be a release.

## Configuration files

From 1.0.0 the configuration files are covered by the compatibility promise
in [CONFIG.md](CONFIG.md#compatibility): a 1.x release may add keys and
values, never rename, remove or change the meaning of one. A change that
needs to break a file waits for the next major version. Every change to a
file's keys updates CONFIG.md in the same pull request (a test checks that
its examples read without unknown keys and that every session setting has
a row).

## Changelog

Every user-visible change adds a line under `## [Unreleased]` in
[CHANGELOG.md](../CHANGELOG.md), in the same pull request as the change.

## Release procedure

1. Check the version's gate in ROADMAP.md is met and CI is green on `main`.
2. Run `scripts/release.sh 0.Y.0`. It sets the version, dates the changelog
   section, commits `release: v0.Y.0` and creates the tag `v0.Y.0`.
   It refuses to run unless the checkout is on `main` and `main` matches
   `origin/main` exactly, so the tag always lands on what `main` holds.
3. Push: `git push origin main v0.Y.0`.
4. The `release` workflow verifies the tag matches the workspace version,
   builds Linux, macOS and Windows binaries and publishes a GitHub release.
   Versions before 1.0.0 and release candidates are marked as pre-releases.
5. Bump `main` to the next `-dev` version: `scripts/release.sh --next 0.(Y+1).0`.

## Updates in the app

*Check for Updates* lists the GitHub releases and shows the newest one's
notes (the release body, taken from CHANGELOG.md). When GitHub's API
refuses (it answers 60 requests an hour per address, which a company
network shares), the app reads the releases' Atom feed instead, the file
names from the release's `SHA256SUMS.txt` and the notes from CHANGELOG.md
at the release's tag: so releases keep `SHA256SUMS.txt` listing every file
and their tags' CHANGELOG.md a `## [version]` section. *Install and Restart*
downloads `SHA256SUMS.txt` and `SHA256SUMS.txt.asc`, checks the signature
with the release key built into the app (`docs/release-key.asc`), then
downloads the file for the system (`-macos-universal.dmg`,
`-windows-x86_64.zip`, `-linux-x86_64.tar.gz`; `-windows-x86_64.msi` for a
copy installed with the `.msi` or the setup program before it, installed by
`msiexec /passive` once PrzmTerm has quit;
`-linux-x86_64.deb` for one installed from the package, installed with
`pkexec dpkg -i`)
and compares its checksum.
Only then is it installed. So releases must keep these asset names and be
signed: an unsigned release can be downloaded by hand but not installed
from the app. Only binaries built by the release workflow (which sets
`PRZMTERM_RELEASE_BUILD`) replace themselves; copies built with
`cargo build` only download.

## Homebrew and winget

After each release the release workflow calls
[package-managers.yml](../.github/workflows/package-managers.yml), which can
also be run by hand (*Actions › Package managers › Run workflow*) for a
release already out. Each part runs only when its token is set, as a
repository secret (not in the `release` environment):

| Where | What the workflow does | Set up once |
| --- | --- | --- |
| Homebrew, the tap [rodrigoprazim/homebrew-przmterm](https://github.com/rodrigoprazim/homebrew-przmterm) | writes `Casks/przmterm.rb` with `scripts/homebrew-cask.sh` (the `.dmg`'s checksum from `SHA256SUMS.txt`) and pushes it; every release, candidates included | create the public repository `homebrew-przmterm`; secret `HOMEBREW_TAP_TOKEN`, a fine-grained token with *Contents: read and write* on that repository only |
| winget, [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) | writes the manifests with `scripts/winget-manifests.sh` (from the `.msi`, read with msitools) and opens a pull request from the token owner's fork with `scripts/winget-submit.sh`; stable releases only, or a candidate when asked for in a manual run | fork `microsoft/winget-pkgs`; secret `WINGET_TOKEN`, a classic token with the `public_repo` scope; sign Microsoft's CLA on the first pull request |

Users install with `brew install --cask rodrigoprazim/przmterm/przmterm`,
which trusts only that cask in the tap (Homebrew 6's tap trust), and
`winget install RodrigoPrazim.PrzmTerm`. The cask says `auto_updates`,
since the app updates itself; winget installs the `.msi` for the user
unless given `--scope machine`. Without the tokens the manifests are still
written, as the run's artifact. The site shows each command once `PKG` in
`site/index.html` says the package is there.

## Signing

The release workflow signs what it can with free services. Windows signing
runs only when its secret is set, so a release still builds without it; the
GPG signature of the checksums is required: without `RELEASE_GPG_KEY` the
publish job stops before anything is published, since the updater installs
only signed releases. The key reaches the signing step alone (not the other
actions of the job) in a keyring deleted after it, every action is pinned
to a commit (the tag in a comment beside it), and the workflows' token can
only read except in the publish job.

| What | How | Secrets and variables (repository settings) |
| --- | --- | --- |
| Windows `.exe` | Authenticode through the [SignPath Foundation](https://signpath.org) (free for open source; not approved yet, so releases are unsigned); the job waits until the request is approved on SignPath | secret `SIGNPATH_API_TOKEN`; variable `SIGNPATH_ORGANIZATION_ID`; optional `SIGNPATH_PROJECT_SLUG` (default `przmterm`) and `SIGNPATH_POLICY_SLUG` (default `release-signing`) |
| macOS app | `PrzmTerm.app` on a disk image, made by `scripts/macos-app.sh`, with an ad-hoc signature (`codesign -s -`); not notarised, which needs a paid Apple Developer account | none |
| `SHA256SUMS.txt` | detached GPG signature `SHA256SUMS.txt.asc`, covering every archive | secrets `RELEASE_GPG_KEY` (armoured private key) and `RELEASE_GPG_PASSPHRASE`, in the `release` environment (see [Release key](#release-key)) |

SignPath checks the files against [.signpath/artifact-configuration.xml](../.signpath/artifact-configuration.xml),
which goes into the SignPath project: both executables must say product
`PrzmTerm` and the version being released, which `build.rs` in
`przmterm-app` and `przmterm-cli` writes into them.

The release key, made once:

```sh
gpg --quick-generate-key "PrzmTerm releases" ed25519 sign 5y
gpg --armor --export-secret-keys "PrzmTerm releases" | gh secret set RELEASE_GPG_KEY
gh secret set RELEASE_GPG_PASSPHRASE          # the passphrase chosen above
gpg --armor --export "PrzmTerm releases" > docs/release-key.asc   # commit it
```

## Release key

The app checks an update's `SHA256SUMS.txt.asc` against the keys compiled
into it (`RELEASE_KEYS` in `crates/przmterm-app/src/openpgp.rs`, today only
`docs/release-key.asc`). A signature is good only when it was made while
the key was valid and the key has not expired since; the expiry is read from
the key's newest self-signature, as `gpg` reads it. The current key was made
on 2026-11-08 and expires on 2031-11-07.

`RELEASE_GPG_KEY` and `RELEASE_GPG_PASSPHRASE` hold it in the `release`
environment only.

A change of key was started and called off: 1.0.0-rc.18 also accepts
`980C F280 D945 850F 226B 0BA3 1408 256E BC7E 47C0` (made 2026-12-06),
which never signed a release that is out. 1.0.0-rc.18 first went out
signed with it (it was already in the `release` environment, whose secrets
win over the repository's), so copies before it refused the update; its
`SHA256SUMS.txt.asc` was replaced with one made by the current key, with
`.github/workflows/resign.yml`. The releases after 1.0.0-rc.18 accept the
current key only.

**Changing the key** (before the old one expires, or to shorten its life):

1. Make the next key and keep it offline:
   `gpg --quick-generate-key "PrzmTerm releases <date>" ed25519 sign 2y`.
2. Commit its public key as `docs/release-key-next.asc` and add it to
   `RELEASE_KEYS`. Release this version as usual, signed with the current
   key: every copy that installs it trusts both.
3. From the next release, sign with the new key: put it in the
   `RELEASE_GPG_KEY` secret (only once the release of step 2 is out: the
   `release` environment's secrets win over the repository's, so a key put
   there early signs that release too), move it to `docs/release-key.asc`, update the
   fingerprint in README.md, and keep the old one listed for a release or
   two (copies that skipped a version still find it).
4. Take the old key out of `RELEASE_KEYS`.

A release signed with a key its predecessors do not know yet can be signed
again with the old key, without rebuilding anything: put it in the
repository's own `RELEASE_GPG_KEY` and `RELEASE_GPG_PASSPHRASE` secrets
(the repository keeps none otherwise), run *Actions › Re-sign a release's
checksums › Run workflow* with its tag, and delete them again. It checks
the signature comes from the expected fingerprint before it replaces
`SHA256SUMS.txt.asc`.

A copy whose keys have all expired says so and asks for the new version to
be downloaded by hand. To give a key longer, `gpg --quick-set-expire <fpr>
2y` and commit the exported key: the newest self-signature counts.

**A key that leaked** cannot be revoked in copies already installed: they
have no way to learn of it but an update. Release at once, signed with a new
key, a version that lists only the new key, and announce it; copies that
install it stop trusting the old one. What keeps the key from leaking:

- The private key lives only in the `RELEASE_GPG_KEY` secret of the
  `release` environment (repository *Settings › Environments*), with the
  maintainer as required reviewer and *Deployment branches and tags*
  limited to tags `v*`: the publish job, the only one that signs, waits for
  that approval, and test builds never reach it.
- A tag ruleset (*Settings › Rules › Rulesets*, target tags `v*`) lets only
  the maintainer create, move or delete release tags.
- Two-factor authentication on the GitHub account.

## Test builds

*Actions › Release › Run workflow* (or `gh workflow run release.yml --ref
main`) builds the release files of a branch, named after the version, the run's
number and the commit (`przmterm-1.0.0-rc.11+test.85.0f122fd-macos-universal.dmg`,
which *Help › About* shows too), without a tag or a release: download them
from the run's *Artifacts*, each named with the version and the system
(`przmterm-1.0.1+test.230.0f122fd-windows-x86_64-msi.zip`). Its *Windows*, *macOS* and *Linux* boxes choose
what is built (`gh workflow run release.yml --ref main -f macos=false`
builds Windows and Linux): a change tested on one system needs only that
one's files, and macOS runners are the scarcest. A release always builds
all three. The run number makes each test `.deb` newer
than the one before for dpkg, so installing it replaces the installed one. Windows signing applies
as in a release; the checksums are not signed.

## Patch releases

Fixes land on `main` first. If `main` already carries features for the next
version, cherry-pick the fix to a `release/0.Y` branch cut from the `v0.Y.0`
tag and release `0.Y.1` from there.
