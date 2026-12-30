#!/usr/bin/env bash
# Builds the RPM package (Fedora, RHEL, Rocky, AlmaLinux, openSUSE) from
# release binaries:
#
#   scripts/linux-rpm.sh VERSION BIN_DIR OUT.rpm
#
# BIN_DIR holds przmterm and przm. The package puts the same files as the
# .deb (scripts/linux-deb.sh) where they go; PrzmTerm updates it through
# `pkexec rpm -U`. Needs rpmbuild (the `rpm` package on Debian / Ubuntu).
set -euo pipefail

[[ $# -eq 3 ]] || { echo "usage: $0 VERSION BIN_DIR OUT.rpm" >&2; exit 2; }
version=$1
bin=$(cd "$2" && pwd)
out=$3
root=$(cd "$(dirname "$0")/.." && pwd)
id=io.github.rodrigoprazim.przmterm

# 1.0.0-rc.3 is 1.0.0~rc.3 for rpm, so it sorts before 1.0.0.
rpm_version=${version/-/\~}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
stage=$work/stage

install -Dm755 "$bin/przmterm" "$stage/usr/bin/przmterm"
install -Dm755 "$bin/przm" "$stage/usr/bin/przm"
install -Dm644 "$root/packaging/linux/$id.desktop" "$stage/usr/share/applications/$id.desktop"
install -Dm644 "$root/assets/icon-256.png" "$stage/usr/share/icons/hicolor/256x256/apps/$id.png"
install -Dm644 "$root/assets/icon.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "$root/packaging/linux/$id.xml" "$stage/usr/share/mime/packages/$id.xml"
install -Dm644 "$root/LICENSE-MIT" "$stage/usr/share/licenses/przmterm/LICENSE-MIT"
install -Dm644 "$root/LICENSE-APACHE" "$stage/usr/share/licenses/przmterm/LICENSE-APACHE"
install -d "$stage/usr/share/metainfo"
sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u +%Y-%m-%d)/" \
  "$root/packaging/linux/$id.metainfo.xml" >"$stage/usr/share/metainfo/$id.metainfo.xml"
chmod 644 "$stage/usr/share/metainfo/$id.metainfo.xml"

mkdir -p "$work/SPECS" "$work/RPMS"
cat >"$work/SPECS/przmterm.spec" <<SPEC
Name:           przmterm
Version:        $rpm_version
Release:        1
Summary:        Terminal for network and systems engineers
License:        MIT OR Apache-2.0
URL:            https://github.com/rodrigoprazim/przmterm
BuildArch:      x86_64
# The libraries the programs link to (the C library, libdbus) are found by
# rpmbuild;
# drawing needs OpenGL or Vulkan and X11 or Wayland, loaded at run time.
Recommends:     (mesa-libGL or libglvnd-glx or vulkan-loader)
Recommends:     (libxkbcommon-x11 or libxkbcommon-x11-0)
Recommends:     (libwayland-client or libwayland-client0)

%description
SSH, Telnet and serial consoles with a session tree and inherited
settings, logging, buttons, scripts, SFTP and a password vault.
A native program: no Electron, no web view.

%install
cp -a "$stage/." "%{buildroot}/"

%files
%license /usr/share/licenses/przmterm/LICENSE-MIT
%license /usr/share/licenses/przmterm/LICENSE-APACHE
/usr/bin/przmterm
/usr/bin/przm
/usr/share/applications/$id.desktop
/usr/share/icons/hicolor/256x256/apps/$id.png
/usr/share/icons/hicolor/scalable/apps/$id.svg
/usr/share/mime/packages/$id.xml
/usr/share/metainfo/$id.metainfo.xml
SPEC

rpmbuild --quiet -bb \
  --define "_topdir $work" \
  --define "_build_id_links none" \
  --define "__strip /bin/true" \
  "$work/SPECS/przmterm.spec"
cp "$work"/RPMS/x86_64/*.rpm "$out"
echo "$out: przmterm $rpm_version"
