#!/usr/bin/env bash
# Writes the Homebrew cask for a release to stdout. The cask lives in the
# tap rodrigoprazim/homebrew-przmterm (Casks/przmterm.rb), where the
# package-managers workflow puts it after each release (docs/VERSIONING.md).
#
#   scripts/homebrew-cask.sh 1.0.0 <sha256 of przmterm-1.0.0-macos-universal.dmg>
set -euo pipefail

die() { echo "error: $*" >&2; exit 1; }

[[ $# -eq 2 ]] || die "usage: $0 VERSION SHA256"
version=$1
sha=$2
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || die "not a version: $version"
[[ $sha =~ ^[0-9a-f]{64}$ ]] || die "not a SHA-256: $sha"

cat <<EOF
# Written by scripts/homebrew-cask.sh in rodrigoprazim/przmterm after each
# release: changes made here are replaced by the next one.
cask "przmterm" do
  version "$version"
  sha256 "$sha"

  url "https://github.com/rodrigoprazim/przmterm/releases/download/v#{version}/przmterm-#{version}-macos-universal.dmg"
  name "PrzmTerm"
  desc "Terminal for SSH, Telnet and serial sessions"
  homepage "https://rodrigoprazim.github.io/przmterm/"

  livecheck do
    url :url
    strategy :github_releases
  end

  # Help > Check for Updates installs new releases in place.
  auto_updates true
  depends_on macos: ">= :catalina"

  app "PrzmTerm.app"
  binary "#{appdir}/PrzmTerm.app/Contents/MacOS/przm"

  zap trash: [
    "~/Library/Application Support/PrzmTerm",
    "~/Library/Logs/PrzmTerm",
    "~/Library/Saved Application State/io.github.rodrigoprazim.przmterm.savedState",
  ]

  caveats <<~EOS
    PrzmTerm is not notarised yet, so macOS refuses it the first time it opens:
    open System Settings > Privacy & Security and choose Open Anyway, once.
  EOS
end
EOF
