#!/usr/bin/env bash
# Eigene Pakete für die Wine-Brücke von Janus bauen: .deb, .rpm und die
# blanke .exe. / Build separate packages for the Janus Wine bridge: .deb,
# .rpm and the plain .exe.
#
#   ./scripts/build-bridge-packages.sh               alles / everything
#   ./scripts/build-bridge-packages.sh -d, --deb     nur .deb / only .deb
#   ./scripts/build-bridge-packages.sh -r, --rpm     nur .rpm / only .rpm
#   ./scripts/build-bridge-packages.sh -e, --exe DATEI
#                                  fertige janus-wine-bridge.exe nehmen statt
#                                  sie zu bauen / use a ready .exe
#
# Ergebnis in dist/ (Version wie Janus):
#   janus-wine-bridge_<version>_amd64.deb        Debian, Ubuntu, Mint
#   janus-wine-bridge-<version>-1.x86_64.rpm     Fedora, openSUSE, RHEL …
#   janus-wine-bridge-<version>.exe              für install-wine-bridge.sh
#
# Bauen braucht rustup mit dem Ziel x86_64-pc-windows-gnu und mingw
# (sudo apt install mingw-w64; rustup target add x86_64-pc-windows-gnu),
# für .rpm zusätzlich rpmbuild (sudo apt install rpm).
#
# Die Pakete legen nur /usr/lib/janus/janus-wine-bridge.exe ab und brauchen
# das Paket janus. Janus findet die Brücke ohne Neustart.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
PROJECT="$PWD"

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }
fail() { echo "$(t FEHLER ERROR): $*"; exit 1; }

WANT_DEB=1
WANT_RPM=1
EXE=""
EXPECT_EXE=0
for arg in "$@"; do
    if [ "$EXPECT_EXE" = 1 ]; then EXE="$arg"; EXPECT_EXE=0; continue; fi
    case "$arg" in
        -d|--deb) WANT_RPM=0 ;;
        -r|--rpm) WANT_DEB=0 ;;
        -e|--exe) EXPECT_EXE=1 ;;
        -h|--hilfe|--help) sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "$(t "Unbekannte Option: $arg" "Unknown option: $arg")"; exit 2 ;;
    esac
done

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
# 1.0.0-beta.21 → 1.0.0~beta.21 (sortiert vor 1.0.0, in dpkg wie in rpm)
PKG_VERSION="${VERSION/-/\~}"
mkdir -p dist

# ──────────────────────────── Brücke bauen ────────────────────────────
if [ -z "$EXE" ]; then
    [ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
    command -v x86_64-w64-mingw32-gcc > /dev/null \
        || fail "$(t "mingw fehlt: sudo apt install mingw-w64 (oder mit -e eine fertige .exe angeben)" \
                     "mingw is missing: sudo apt install mingw-w64 (or give a ready .exe with -e)")"
    if command -v rustup > /dev/null && ! rustup target list --installed | grep -q x86_64-pc-windows-gnu; then
        echo "$(t "Windows-Ziel für Rust hinzufügen …" "Adding the Windows target for Rust …")"
        rustup target add x86_64-pc-windows-gnu
    fi
    echo "$(t "Wine-Brücke $VERSION bauen …" "Building the Wine bridge $VERSION …")"
    cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge
    EXE="target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
fi
[ -f "$EXE" ] || fail "$(t "Datei nicht gefunden: $EXE" "File not found: $EXE")"
[ "$(head -c 2 "$EXE")" = "MZ" ] || fail "$(t "$EXE ist kein Windows-Programm." "$EXE is not a Windows program.")"

cp "$EXE" "dist/janus-wine-bridge-$VERSION.exe"
echo "$(t "Fertig:" "Done:") dist/janus-wine-bridge-$VERSION.exe"

DESC_DE="Wine-Brücke für den Screenreader Janus: liest Windows-Programme in Wine vor."
DESC_EN="Wine bridge for the Janus screen reader: reads Windows programs in Wine."

# ──────────────────────────────── .deb ────────────────────────────────
if [ "$WANT_DEB" = 1 ]; then
    command -v dpkg-deb > /dev/null || fail "$(t "dpkg-deb fehlt" "dpkg-deb is missing")"
    ROOT="$(mktemp -d)"
    chmod 755 "$ROOT"
    mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/lib/janus" "$ROOT/usr/share/doc/janus-wine-bridge"
    install -m 644 "$EXE" "$ROOT/usr/lib/janus/janus-wine-bridge.exe"
    install -m 644 LICENSE "$ROOT/usr/share/doc/janus-wine-bridge/copyright"
    SIZE="$(du -sk "$ROOT/usr" | cut -f1)"
    cat > "$ROOT/DEBIAN/control" <<EOF
Package: janus-wine-bridge
Version: $PKG_VERSION
Architecture: amd64
Maintainer: Wolfram <wolfruht@users.noreply.github.com>
Installed-Size: $SIZE
Depends: janus (>= $PKG_VERSION)
Recommends: wine | wine64
Replaces: janus (<< 1.0.0~beta.21)
Breaks: janus (<< 1.0.0~beta.21)
Section: utils
Priority: optional
Homepage: https://github.com/wolfruht/janus
Description: $DESC_EN
 $DESC_DE
 .
 Janus starts the bridge by itself as soon as a Windows program runs in
 Wine; no restart is needed. / Janus startet die Brücke von selbst, sobald
 ein Windows-Programm in Wine läuft; ein Neustart ist nicht nötig.
EOF
    DEB="dist/janus-wine-bridge_${PKG_VERSION}_amd64.deb"
    dpkg-deb --root-owner-group --build "$ROOT" "$DEB" > /dev/null
    rm -rf "$ROOT"
    echo "$(t "Fertig:" "Done:") $DEB"
fi

# ──────────────────────────────── .rpm ────────────────────────────────
if [ "$WANT_RPM" = 1 ]; then
    if ! command -v rpmbuild > /dev/null; then
        echo "$(t "rpmbuild fehlt, kein .rpm (sudo apt install rpm)." "rpmbuild is missing, no .rpm (sudo apt install rpm).")"
    else
        TOP="$(mktemp -d)"
        mkdir -p "$TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
        cp "$EXE" "$TOP/SOURCES/janus-wine-bridge.exe"
        cp LICENSE "$TOP/SOURCES/LICENSE"
        RPM_VERSION="$PKG_VERSION"
        cat > "$TOP/SPECS/janus-wine-bridge.spec" <<EOF
# Windows-Programm: nichts strippen, keine Debug-Pakete.
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
Name:           janus-wine-bridge
Version:        $RPM_VERSION
Release:        1
Summary:        $DESC_EN
License:        GPL-3.0-or-later
URL:            https://github.com/wolfruht/janus
BuildArch:      x86_64
Requires:       janus >= $RPM_VERSION
Recommends:     wine
Source0:        janus-wine-bridge.exe
Source1:        LICENSE
AutoReqProv:    no

%description
$DESC_EN
$DESC_DE

%install
mkdir -p %{buildroot}/usr/lib/janus %{buildroot}/usr/share/licenses/janus-wine-bridge
install -m 644 %{SOURCE0} %{buildroot}/usr/lib/janus/janus-wine-bridge.exe
install -m 644 %{SOURCE1} %{buildroot}/usr/share/licenses/janus-wine-bridge/LICENSE

%files
/usr/lib/janus/janus-wine-bridge.exe
%license /usr/share/licenses/janus-wine-bridge/LICENSE
EOF
        rpmbuild --quiet --define "_topdir $TOP" -bb "$TOP/SPECS/janus-wine-bridge.spec"
        find "$TOP/RPMS" -name '*.rpm' -exec cp {} dist/ \;
        rm -rf "$TOP"
        echo "$(t "Fertig:" "Done:") dist/janus-wine-bridge-${RPM_VERSION}-1.x86_64.rpm"
    fi
fi
