#!/usr/bin/env bash
# Package a built Linux x86_64 binary as .deb, .rpm and AppImage, each with a
# .sha256 beside it.
#
#   scripts/package-linux.sh <binary> <version> <outdir>
#
# Needs dpkg-deb, rpmbuild, curl and sha256sum. appimagetool is downloaded
# (pinned and checksummed) unless APPIMAGETOOL points at one.
set -euo pipefail

BINARY="$(realpath "${1:?usage: package-linux.sh <binary> <version> <outdir>}")"
VERSION="${2:?missing version}"
mkdir -p "${3:?missing outdir}"
OUT="$(realpath "$3")"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

URL="https://github.com/aydiler/md-viewer"
APP_ID="io.github.aydiler.md-viewer"
SUMMARY="Fast, lightweight markdown viewer"
DESCRIPTION="Markdown viewer with LaTeX math, mermaid diagrams, tabs, file explorer and live reload."
BASE="md-viewer-${VERSION}-linux-x86_64"

APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"

# The runtime is the code that starts inside every AppImage; appimagetool would
# otherwise fetch it from a moving release.
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# --- the installed tree shared by deb, rpm and AppImage -----------------------
TREE="$WORK/tree"
install -Dm755 "$BINARY" "$TREE/usr/bin/md-viewer"
install -Dm644 "$ROOT/data/md-viewer.desktop" "$TREE/usr/share/applications/md-viewer.desktop"
# The repository's desktop file names a theme icon; packages ship the app's own.
sed -i "s|^Icon=.*|Icon=$APP_ID|" "$TREE/usr/share/applications/md-viewer.desktop"
install -Dm644 "$ROOT/data/$APP_ID.png" "$TREE/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -Dm644 "$ROOT/data/$APP_ID.metainfo.xml" "$TREE/usr/share/metainfo/$APP_ID.metainfo.xml"
sed -i 's|<launchable type="desktop-id">[^<]*</launchable>|<launchable type="desktop-id">md-viewer.desktop</launchable>|' \
    "$TREE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm644 "$ROOT/LICENSE" "$TREE/usr/share/doc/md-viewer/LICENSE"
install -Dm644 "$ROOT/THIRD_PARTY_NOTICES" "$TREE/usr/share/doc/md-viewer/THIRD_PARTY_NOTICES"

# --- deb ------------------------------------------------------------------------
# winit, the font loader and the file dialog dlopen their libraries, so no tool
# can read them off the binary: they are listed here (and in the rpm below).
DEB="$WORK/deb"
cp -a "$TREE" "$DEB"
mkdir -p "$DEB/DEBIAN"
GLIBC="$(objdump -T "$BINARY" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)"
cat > "$DEB/DEBIAN/control" <<EOF
Package: md-viewer
Version: ${VERSION}
Architecture: amd64
Maintainer: Ahmet Diler <ahmet.diler@hotmail.de>
Installed-Size: $(du -sk "$TREE" | cut -f1)
Section: utils
Priority: optional
Homepage: ${URL}
Depends: libc6 (>= ${GLIBC}), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxrender1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libgl1, libegl1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libdbus-1-3
Recommends: xdg-desktop-portal, zenity
Description: ${SUMMARY}
 ${DESCRIPTION}
EOF
dpkg-deb --root-owner-group -Zxz --build "$DEB" "$OUT/md-viewer_${VERSION}_amd64.deb"

# --- rpm ------------------------------------------------------------------------
# Libraries are required by soname, which every rpm distribution provides,
# whatever it calls the package.
RPMTOP="$WORK/rpm"
mkdir -p "$RPMTOP/SPECS"
{
    cat <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none

Name:    md-viewer
Version: ${VERSION}
Release: 1
Summary: ${SUMMARY}
License: GPL-3.0-or-later
URL:     ${URL}
EOF
    for lib in libX11.so.6 libX11-xcb.so.1 libXcursor.so.1 libXrender.so.1 libXi.so.6 \
        libXrandr.so.2 libxkbcommon.so.0 libxkbcommon-x11.so.0 libfontconfig.so.1 \
        libGL.so.1 libEGL.so.1 libwayland-client.so.0 libwayland-cursor.so.0 \
        libwayland-egl.so.1 libdbus-1.so.3; do
        echo "Requires: ${lib}()(64bit)"
    done
    cat <<EOF
Recommends: xdg-desktop-portal
Recommends: zenity

%description
${DESCRIPTION}

%install
cp -a "${TREE}/." "%{buildroot}/"

%files
/usr/bin/md-viewer
/usr/share/applications/md-viewer.desktop
/usr/share/icons/hicolor/256x256/apps/${APP_ID}.png
/usr/share/metainfo/${APP_ID}.metainfo.xml
%doc /usr/share/doc/md-viewer
EOF
} > "$RPMTOP/SPECS/md-viewer.spec"
rpmbuild -bb --target x86_64 --define "_topdir $RPMTOP" "$RPMTOP/SPECS/md-viewer.spec"
cp "$RPMTOP"/RPMS/x86_64/*.rpm "$OUT/md-viewer-${VERSION}-1.x86_64.rpm"

# --- AppImage -------------------------------------------------------------------
APPDIR="$WORK/md-viewer.AppDir"
cp -a "$TREE" "$APPDIR"
ln -s usr/bin/md-viewer "$APPDIR/AppRun"
cp "$APPDIR/usr/share/applications/md-viewer.desktop" "$APPDIR/md-viewer.desktop"
cp "$ROOT/data/$APP_ID.png" "$APPDIR/$APP_ID.png"
ln -s "$APP_ID.png" "$APPDIR/.DirIcon"

if [ -z "${APPIMAGETOOL:-}" ]; then
    APPIMAGETOOL="$WORK/appimagetool"
    curl -fsSL --retry 3 -o "$APPIMAGETOOL" "$APPIMAGETOOL_URL"
    echo "$APPIMAGETOOL_SHA256  $APPIMAGETOOL" | sha256sum -c -
    chmod +x "$APPIMAGETOOL"
fi
curl -fsSL --retry 3 -o "$WORK/runtime" "$RUNTIME_URL"
echo "$RUNTIME_SHA256  $WORK/runtime" | sha256sum -c -
# Extract-and-run: CI runners and containers have no FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$APPIMAGETOOL" --no-appstream --runtime-file "$WORK/runtime" "$APPDIR" "$OUT/$BASE.AppImage"

# --- checksums ------------------------------------------------------------------
(
    cd "$OUT"
    for f in "$BASE.AppImage" \
        "md-viewer_${VERSION}_amd64.deb" "md-viewer-${VERSION}-1.x86_64.rpm"; do
        sha256sum "$f" > "$f.sha256"
    done
)
ls -l "$OUT"
