#!/usr/bin/env bash
# Writes the winget manifests for a release's Windows Installer package into
# OUT/manifests/r/RodrigoPrazim/PrzmTerm/VERSION, as microsoft/winget-pkgs
# lays them out. Reads the package's ProductCode with msiinfo (msitools).
#
#   scripts/winget-manifests.sh 1.0.0 przmterm-1.0.0-windows-x86_64.msi OUT
#
# The package installs for the current user or for everyone, so the
# manifest lists it twice, once for each scope (packaging/windows/przmterm.wxs).
set -euo pipefail

die() { echo "error: $*" >&2; exit 1; }

[[ $# -eq 3 ]] || die "usage: $0 VERSION MSI OUT"
version=$1
msi=$2
out=$3
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || die "not a version: $version"
[[ -f $msi ]] || die "no such file: $msi"
command -v msiinfo >/dev/null || die "msiinfo is missing (install msitools)"

id=RodrigoPrazim.PrzmTerm
manifest_version=1.10.0
schema=https://aka.ms/winget-manifest
repo=https://github.com/rodrigoprazim/przmterm
url="$repo/releases/download/v$version/przmterm-$version-windows-x86_64.msi"
sha=$(sha256sum "$msi" | cut -d' ' -f1 | tr a-f A-F)

property() {
  msiinfo export "$msi" Property | tr -d '\r' | awk -F'\t' -v k="$1" '$1 == k { print $2 }'
}
product_code=$(property ProductCode)
upgrade_code=$(property UpgradeCode)
[[ $product_code =~ ^\{[0-9A-F-]{36}\}$ ]] || die "no ProductCode in $msi"
[[ $upgrade_code == "{AE81AB33-DAD8-4278-9774-89287631E7C7}" ]] \
  || die "unexpected UpgradeCode $upgrade_code in $msi"

dir="$out/manifests/r/RodrigoPrazim/PrzmTerm/$version"
mkdir -p "$dir"

cat > "$dir/$id.yaml" <<EOF
# yaml-language-server: \$schema=$schema.version.$manifest_version.schema.json
PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $manifest_version
EOF

cat > "$dir/$id.installer.yaml" <<EOF
# yaml-language-server: \$schema=$schema.installer.$manifest_version.schema.json
PackageIdentifier: $id
PackageVersion: $version
InstallerType: wix
UpgradeBehavior: install
ProductCode: '$product_code'
AppsAndFeaturesEntries:
- UpgradeCode: '$upgrade_code'
Installers:
- Architecture: x64
  Scope: user
  InstallerUrl: $url
  InstallerSha256: $sha
  InstallerSwitches:
    Custom: ALLUSERS=2 MSIINSTALLPERUSER=1
- Architecture: x64
  Scope: machine
  InstallerUrl: $url
  InstallerSha256: $sha
  InstallerSwitches:
    Custom: ALLUSERS=1
ManifestType: installer
ManifestVersion: $manifest_version
EOF

cat > "$dir/$id.locale.en-US.yaml" <<EOF
# yaml-language-server: \$schema=$schema.defaultLocale.$manifest_version.schema.json
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: Rodrigo Prazim
PublisherUrl: https://github.com/rodrigoprazim
PublisherSupportUrl: $repo/issues
Author: Rodrigo Prazim
PackageName: PrzmTerm
PackageUrl: https://rodrigoprazim.github.io/przmterm/
License: MIT OR Apache-2.0
LicenseUrl: $repo#license
ShortDescription: Terminal for SSH, Telnet and serial sessions.
Description: |-
  PrzmTerm is a native terminal client for SSH, Telnet and serial sessions,
  with a session manager, tabs and split panes, SFTP and SCP file transfers,
  port forwarding, jump hosts, logging, button bars and Rhai scripts. It
  imports sessions from other terminal clients.
Moniker: przmterm
Tags:
- serial
- sftp
- ssh
- telnet
- terminal
- terminal-emulator
ReleaseNotesUrl: $repo/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $manifest_version
EOF

echo "$dir"
