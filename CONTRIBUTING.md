# Contributing to PrzmTerm

## Before a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI runs the same checks on Linux, macOS and Windows (on a pull request
only when it touches something the program is built or tested from: one
that changes just the site, the README or the guide skips it, and `main`
runs everything after the merge; the list is in `.github/workflows/ci.yml`),
plus a build with the
minimum Rust version from `Cargo.toml` and `cargo deny check` (RustSec
advisories, licences, crate sources; settings in `deny.toml`). A new
dependency must have a licence listed there, and an advisory that does not
apply needs an entry with the reason.

## Conventions

- **Layers.** A crate depends only on crates below it:
  `core` ← `transport`, `term`, `session` ← `connect` ← `cli`, `app`. Front
  ends never talk to a transport except through a session; `connect` turns a
  session into its transport (jump hosts, vault entries, saved passwords) for
  both.
- **Commands first.** A new user action is a command on the bus, then a menu
  item or shortcut that calls it.
- **Tests.** Emulator changes come with a test that feeds bytes and checks the
  screen. Bug fixes come with a regression test.
- **Changelog.** User-visible changes add a line under `[Unreleased]` in
  `CHANGELOG.md`.
- **Commits.** Short imperative subject with a type prefix:
  `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `ci:`, `chore:`, `release:`.
- **Versions.** See [docs/VERSIONING.md](docs/VERSIONING.md).
- **Configuration files.** New keys only; never rename, remove or change the
  meaning of one in 1.x. Update [docs/CONFIG.md](docs/CONFIG.md) with the
  change.

## Clean-room rule

PrzmTerm reimplements workflows found in commercial terminal clients. Work only
from public documentation, published standards (ECMA-48, VT manuals, RFCs) and
your own use of the products. Do not copy, decompile or paraphrase another
vendor's code, icons, help text or other assets, and do not use their product
names in PrzmTerm's branding. Reading another product's documented file
formats to import user data is fine.

## Icons

The interface's icons are [Lucide](https://lucide.dev) (ISC licence), from
a font cut down to the icons in use: `assets/fonts/lucide-icons.ttf`. To
add one, put its Lucide name in `scripts/lucide-icons.py`, run it on the
`lucide-static` npm package (the script says how) and add the icon with its
code point to `Icon` in `crates/przmterm-app/src/icons.rs`; a test checks
that the font has every icon.

## Fonts

The interface is set in Inter (Regular, Medium, SemiBold) and monospace
text and the terminal in JetBrains Mono, all under the SIL Open Font
License, with their licences beside them in `assets/fonts/`. Colours,
corner radii, spacing and text sizes come from `crates/przmterm-app/src/theme.rs`
(the `Palette` tokens and the constants after it): use those rather than
numbers of your own. Buttons, fields, switches, segmented choices and the rows and
sections of settings pages are in `crates/przmterm-app/src/widgets/`; a new
dialog builds on them, so it looks the same and works with the keyboard.

## Installer artwork

The disk image background (`packaging/macos/`) and the setup pictures
(`packaging/windows/*.bmp`) are drawn by `scripts/installer-art.py` from the
app icon and Inter; change the script and run it again rather than editing
the pictures. The icon positions in `packaging/macos/dmg-settings.py` must
match the ones the script draws the arrow between.
