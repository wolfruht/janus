#!/usr/bin/env bash
# Pakete für Janus bauen: .deb (Debian, Ubuntu, Mint) und .rpm (Fedora,
# openSUSE, RHEL, Alma, Rocky). Build packages for Janus: .deb and .rpm.
#
#   ./scripts/build-packages.sh                 beide Pakete / both packages
#   ./scripts/build-packages.sh -d, --deb       nur .deb / only .deb
#   ./scripts/build-packages.sh -r, --rpm       nur .rpm / only .rpm
#   ./scripts/build-packages.sh -o, --ohne-bau  vorhandene Programme aus target/release
#                                             nehmen / use existing binaries
#   ./scripts/build-packages.sh -m, --mit-wine-bruecke
#                                             auch das eigene Paket der Wine-Brücke
#                                             bauen / also build the separate
#                                             Wine bridge package
#
# Für .deb braucht es dpkg-deb (auf Debian/Ubuntu/Mint immer da), für .rpm
# rpmbuild (Mint/Ubuntu: sudo apt install rpm; Fedora: sudo dnf install rpm-build).
# Die Pakete landen in dist/. Die Wine-Brücke ist ein eigenes Paket
# (janus-wine-bridge, scripts/build-bridge-packages.sh); nachinstallieren lässt
# sie sich auch jederzeit mit scripts/install-wine-bridge.sh.
#
# Die Pakete installieren nach /usr (nicht /usr/local wie install.sh).
# Bei der Installation mit sudo kommt der Benutzer in die Gruppen input und
# brlapi; danach einmal ab- und wieder anmelden.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
PROJECT="$PWD"

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

WANT_DEB=1
WANT_RPM=1
BUILD=1
BRIDGE_REQUIRED=0
for arg in "$@"; do
    case "$arg" in
        -d|--deb) WANT_RPM=0 ;;
        -r|--rpm) WANT_DEB=0 ;;
        -o|--ohne-bau|--no-build) BUILD=0 ;;
        -w|--ohne-wine-bruecke|--without-wine-bridge) ;; # früher; Brücke ist jetzt eigenes Paket
        -m|--mit-wine-bruecke|--with-wine-bridge) BRIDGE_REQUIRED=1 ;;
        -h|--hilfe|--help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "$(t "Unbekannte Option: $arg" "Unknown option: $arg")"; exit 2 ;;
    esac
done

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
# 1.0.0-beta.5 → 1.0.0~beta.5: die Tilde sortiert vor 1.0.0, in dpkg wie in rpm.
PKG_VERSION="${VERSION/-/\~}"
ARCH_RUST="$(uname -m)"
case "$ARCH_RUST" in
    x86_64) DEB_ARCH=amd64 ;;
    aarch64) DEB_ARCH=arm64 ;;
    *) DEB_ARCH="$ARCH_RUST" ;;
esac

if [ "$BUILD" = 1 ]; then
    echo "$(t "Janus $VERSION bauen …" "Building Janus $VERSION …")"
    cargo build --release -p janus -p janus-settings -p janus-ext -p janus-clock -p janus-demo -p janus-demo-extension
fi
for b in janus janus-settings janus-ext janus-demo clock demo; do
    [ -x "target/release/$b" ] || { echo "$(t "target/release/$b fehlt" "target/release/$b is missing")"; exit 1; }
done

# Die Wine-Brücke hat ab 1.0.0-beta.21 ein eigenes Paket (janus-wine-bridge,
# scripts/build-bridge-packages.sh). Mit -m wird es gleich mitgebaut.
if [ "$BRIDGE_REQUIRED" = 1 ]; then
    BRIDGE_ARGS=()
    [ "$WANT_DEB" = 1 ] && [ "$WANT_RPM" = 0 ] && BRIDGE_ARGS+=(-d)
    [ "$WANT_RPM" = 1 ] && [ "$WANT_DEB" = 0 ] && BRIDGE_ARGS+=(-r)
    bash scripts/build-bridge-packages.sh "${BRIDGE_ARGS[@]+"${BRIDGE_ARGS[@]}"}"
fi

# ─────────────────────────── Dateibaum ───────────────────────────

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
ROOT="$WORK/root"
mkdir -p "$ROOT/usr/bin" "$ROOT/usr/share/janus" "$ROOT/usr/share/applications" \
         "$ROOT/usr/lib/udev/rules.d" "$ROOT/usr/lib/modules-load.d" "$ROOT/usr/share/doc/janus"
install -m 755 target/release/janus target/release/janus-settings target/release/janus-ext \
    target/release/janus-demo "$ROOT/usr/bin/"
strip "$ROOT/usr/bin/janus" "$ROOT/usr/bin/janus-settings" "$ROOT/usr/bin/janus-ext" \
    "$ROOT/usr/bin/janus-demo" 2>/dev/null || true
# Beispiel-Erweiterung "Uhr" (aus; einschalten: janus-ext enable clock)
mkdir -p "$ROOT/usr/share/janus/extensions/clock"
install -m 644 extensions/clock/extension.ini "$ROOT/usr/share/janus/extensions/clock/"
install -m 755 target/release/clock "$ROOT/usr/share/janus/extensions/clock/clock"
strip "$ROOT/usr/share/janus/extensions/clock/clock" 2>/dev/null || true
# Erweiterung "Vorführung" (aus; einschalten: janus-ext enable demo)
mkdir -p "$ROOT/usr/share/janus/extensions/demo"
install -m 644 extensions/demo/extension.ini "$ROOT/usr/share/janus/extensions/demo/"
install -m 755 target/release/demo "$ROOT/usr/share/janus/extensions/demo/demo"
strip "$ROOT/usr/share/janus/extensions/demo/demo" 2>/dev/null || true
mkdir -p "$ROOT/usr/share/janus/sound-themes"
cp -r sounds/standard "$ROOT/usr/share/janus/sound-themes/standard"
cp -r scripts "$ROOT/usr/share/janus/scripts"
[ -d system ] && cp -r system "$ROOT/usr/share/janus/system"
# Die Wine-Brücke kommt als eigenes Paket janus-wine-bridge (oder Janus
# bietet beim ersten Windows-Programm an, sie zu holen bzw. zu bauen).
# Quellcode (Kern, Hilfspaket, Wine-Brücke, Uhr; etwa 500 KB): So baut
# install-wine-bridge.sh die Brücke und janus-ext eigene Erweiterungen.
bash scripts/stage-source.sh . "$ROOT/usr/share/janus/source"
cat > "$ROOT/usr/share/applications/janus.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Screenreader
GenericName=Screenreader
GenericName[en]=Screen reader
Comment=Screenreader für Linux- und Windows-Programme (Wine)
Comment[en]=Screen reader for Linux and Windows programs (Wine)
Exec=janus
Terminal=false
Categories=Accessibility;Utility;
Keywords=Screenreader;Sprachausgabe;Braille;Wine;
EOF
cat > "$ROOT/usr/share/applications/janus-settings.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Einstellungen
Name[en]=Janus Settings
Comment=Sprachausgabe, Braille, Tastatur und Klänge von Janus einstellen
Comment[en]=Set up speech, braille, keyboard and sounds of Janus
Exec=janus-settings
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Sprachausgabe;Braille;Einstellungen;
EOF
cat > "$ROOT/usr/share/applications/janus-wine-bridge.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Wine-Brücke
Name[en]=Janus Wine bridge
Comment=Wine-Brücke einstellen und installieren (Windows-Programme in Wine lesen)
Comment[en]=Set up and install the Wine bridge (read Windows programs in Wine)
Exec=janus-settings --wine
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Wine;Windows;Brücke;Bridge;
EOF
cat > "$ROOT/usr/share/applications/janus-update.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus aktualisieren
Name[en]=Janus update
Comment=Neuere Version von Janus suchen und installieren (Downloads oder GitHub)
Comment[en]=Find and install a newer version of Janus (Downloads or GitHub)
Exec=janus --update --wait
Terminal=true
Categories=Accessibility;System;
Keywords=Screenreader;Update;Aktualisieren;Aktualisierung;Version;
EOF
cat > "$ROOT/usr/share/applications/janus-voice.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Spracheingabe einrichten
Name[en]=Janus set up voice input
Comment=Whisper oder Vosk für die Spracheingabe von Janus einrichten (Janus+V)
Comment[en]=Set up Whisper or Vosk for the voice input of Janus (Janus+V)
Exec=janus-settings --setup-voice
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Spracheingabe;Whisper;Vosk;Diktieren;Voice;Dictation;
EOF
cat > "$ROOT/usr/share/applications/janus-extensions.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Erweiterung erstellen
Name[en]=Janus Create extension
Comment=Eigene Erweiterung für Janus Schritt für Schritt anlegen (im Terminal)
Comment[en]=Create your own extension for Janus step by step (in a terminal)
Exec=janus-ext new
Terminal=true
Categories=Accessibility;Development;
Keywords=Screenreader;Erweiterung;Extension;Script;Skript;Rust;
EOF
cat > "$ROOT/usr/share/applications/janus-exercises.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Janus Übungen
Name[en]=Janus Exercises
Comment=Einführung in Janus mit Übungen zum Mitmachen
Comment[en]=Introduction to Janus with exercises to try out
Exec=janus --exercises
Terminal=false
Categories=Accessibility;Education;
Keywords=Screenreader;Einführung;Übungen;Tutorial;Exercises;
EOF
echo 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' \
    > "$ROOT/usr/lib/udev/rules.d/60-janus-uinput.rules"
# Textkonsole: Leserechte auf /dev/vcsa* für den, der am Rechner sitzt
# (vor 73-seat-late.rules, sonst wirkt uaccess nicht).
echo 'SUBSYSTEM=="vc", KERNEL=="vcs[au]*", TAG+="uaccess"' \
    > "$ROOT/usr/lib/udev/rules.d/70-janus-console.rules"
echo uinput > "$ROOT/usr/lib/modules-load.d/janus-uinput.conf"
install -m 644 README.md README.de.md LICENSE "$ROOT/usr/share/doc/janus/"
find "$ROOT" -type d -exec chmod 755 {} +

# Gemeinsame Skripte für beide Paketformate.
POSTINST='set -e
getent group input >/dev/null 2>&1 || groupadd -r input || true
modprobe uinput 2>/dev/null || true
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger --name-match=uinput 2>/dev/null || true
    udevadm trigger --subsystem-match=vc 2>/dev/null || true
fi
# Wer mit sudo installiert, kommt in die Gruppen für Tastatur und Braille.
USER_NAME="${SUDO_USER:-}"
if [ -z "$USER_NAME" ] && [ -n "${PKEXEC_UID:-}" ]; then
    USER_NAME="$(getent passwd "$PKEXEC_UID" | cut -d: -f1)"
fi
if [ -n "$USER_NAME" ] && [ "$USER_NAME" != root ]; then
    usermod -aG input "$USER_NAME" 2>/dev/null || true
    getent group brlapi >/dev/null 2>&1 && usermod -aG brlapi "$USER_NAME" 2>/dev/null || true
    echo "Janus: $USER_NAME ist jetzt in der Gruppe input (und brlapi). Bitte einmal ab- und wieder anmelden."
    echo "Janus: $USER_NAME is now in the group input (and brlapi). Please log out and back in once."
else
    echo "Janus: Bitte den Benutzer in die Gruppe input aufnehmen: sudo usermod -aG input BENUTZER"
    echo "Janus: Please add the user to the group input: sudo usermod -aG input USER"
fi
if [ ! -f /usr/lib/janus/janus-wine-bridge.exe ] && [ ! -f /usr/local/lib/janus/janus-wine-bridge.exe ]; then
    echo "Janus: Die Wine-Brücke ist nicht dabei. Beim ersten Windows-Programm bietet Janus an, sie zu installieren."
    echo "       Oder von Hand (als normaler Benutzer): /usr/share/janus/scripts/install-wine-bridge.sh"
    echo "Janus: The Wine bridge is not included. With the first Windows program Janus offers to install it."
    echo "       Or by hand (as a normal user): /usr/share/janus/scripts/install-wine-bridge.sh"
fi
if [ -x /usr/local/bin/janus ]; then
    echo "Janus: Es gibt noch eine Installation in /usr/local (install.sh); sie hat Vorrang."
    echo "       Entfernen mit: /usr/local/share/janus/scripts/install.sh --deinstallieren"
    echo "Janus: There is still an installation in /usr/local (install.sh); it takes precedence."
fi
exit 0'
POSTRM='if command -v udevadm >/dev/null 2>&1; then udevadm control --reload-rules 2>/dev/null || true; fi
exit 0'

mkdir -p dist

# ─────────────────────────── .deb ───────────────────────────

if [ "$WANT_DEB" = 1 ]; then
    if ! command -v dpkg-deb >/dev/null; then
        echo "$(t "dpkg-deb fehlt, .deb wird übersprungen." "dpkg-deb is missing, skipping .deb.")"
    else
        DEB="$WORK/deb"
        cp -a "$ROOT" "$DEB"
        mkdir -p "$DEB/DEBIAN"
        SIZE="$(du -sk "$ROOT" | cut -f1)"
        cat > "$DEB/DEBIAN/control" <<EOF
Package: janus
Version: $PKG_VERSION
Architecture: $DEB_ARCH
Maintainer: Janus <janus@localhost>
Installed-Size: $SIZE
Depends: speech-dispatcher, at-spi2-core, libgtk-3-0t64 | libgtk-3-0, alsa-utils | pipewire-bin | pulseaudio-utils
Recommends: espeak-ng, brltty, alsa-utils, pipewire-bin, pulseaudio-utils, wine
Suggests: janus-wine-bridge
Section: misc
Priority: optional
Homepage: https://github.com/wolfruht/janus
Description: Screenreader für Linux- und Windows-Programme (Wine)
 Janus liest Linux-Programme (AT-SPI) und Windows-Programme in Wine vor,
 mit Lesemodus, Braille über BRLTTY, Einführung mit Übungen,
 Tastaturhilfe, Fokusrahmen und Großschrift-Fenster.
 .
 Screen reader for Linux programs (AT-SPI) and Windows programs in Wine,
 with browse mode, braille via BRLTTY, an introduction with exercises,
 keyboard help, focus frame and a large print window.
EOF
        printf '#!/bin/sh\n%s\n' "$POSTINST" > "$DEB/DEBIAN/postinst"
        printf '#!/bin/sh\n%s\n' "$POSTRM" > "$DEB/DEBIAN/postrm"
        chmod 755 "$DEB/DEBIAN/postinst" "$DEB/DEBIAN/postrm"
        OUT="dist/janus_${PKG_VERSION}_${DEB_ARCH}.deb"
        dpkg-deb --root-owner-group -Zxz --build "$DEB" "$OUT" >/dev/null
        echo "$(t "Fertig:" "Done:") $OUT"
    fi
fi

# ─────────────────────────── .rpm ───────────────────────────

if [ "$WANT_RPM" = 1 ]; then
    if ! command -v rpmbuild >/dev/null; then
        echo "$(t "rpmbuild fehlt, .rpm wird übersprungen. Nachinstallieren: sudo apt install rpm (Mint/Ubuntu) bzw. sudo dnf install rpm-build (Fedora)." \
                  "rpmbuild is missing, skipping .rpm. Install it: sudo apt install rpm (Mint/Ubuntu) or sudo dnf install rpm-build (Fedora).")"
    else
        TOP="$WORK/rpm"
        mkdir -p "$TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS,BUILDROOT}
        FILES="$( (cd "$ROOT" && find . -type f -o -type l) | sed 's|^\.||' | sort)"
        DIRS="$( (cd "$ROOT" && find ./usr/share/janus ./usr/lib/janus ./usr/share/doc/janus -type d 2>/dev/null || true) | sed 's|^\.|%dir |' | sort)"
        cat > "$TOP/SPECS/janus.spec" <<EOF
Name:           janus
Version:        $PKG_VERSION
Release:        1
Summary:        Screen reader for Linux and Windows programs (Wine)
License:        GPL-3.0-or-later
URL:            https://github.com/wolfruht/janus
Requires:       speech-dispatcher
Requires:       at-spi2-core
Requires:       gtk3
Requires:       (alsa-utils or pipewire-utils or pulseaudio-utils)
Recommends:     espeak-ng
Recommends:     brltty
Recommends:     alsa-utils
Recommends:     pipewire-utils
Recommends:     pulseaudio-utils
Suggests:       janus-wine-bridge
AutoReqProv:    no

%description
Janus reads Linux programs (AT-SPI) and Windows programs in Wine, with
browse mode, braille via BRLTTY, an introduction with exercises, keyboard
help, focus frame and a large print window.

Janus liest Linux-Programme (AT-SPI) und Windows-Programme in Wine vor.

%install
mkdir -p %{buildroot}
cp -a $ROOT/. %{buildroot}/

%post
$POSTINST

%postun
$POSTRM

%files
$DIRS
$FILES
EOF
        rpmbuild --define "_topdir $TOP" --define "_build_id_links none" \
                 --define "debug_package %{nil}" --define "__strip /bin/true" \
                 -bb "$TOP/SPECS/janus.spec" >/dev/null
        find "$TOP/RPMS" -name '*.rpm' -exec cp {} dist/ \;
        echo "$(t "Fertig:" "Done:") $(find "$TOP/RPMS" -name '*.rpm' -printf 'dist/%f\n')"
    fi
fi
