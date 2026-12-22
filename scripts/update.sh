#!/bin/bash
# Janus aktualisieren, ohne alles neu einzurichten.
#
# Pakete, Rust und die Rechte für die Tastatur bleiben, wie sie sind. Das
# Skript baut nur Janus, die Wine-Brücke und das Klangthema neu und ersetzt
# die installierten Dateien. Läuft Janus gerade, wird es dafür kurz beendet
# und danach wieder gestartet.
#
# Aufruf (als normaler Benutzer, NICHT mit sudo):
#   ./scripts/update.sh                   diesen Projektordner bauen und installieren
#   ./scripts/update.sh ~/Downloads/janus.zip
#                                                neue Fassung aus einer Zip-Datei übernehmen
#   ./scripts/update.sh -n, --trocken     nur zeigen, was passieren würde
#   ./scripts/update.sh -y, --ja          keine Rückfragen
#   ./scripts/update.sh -l, --sprache de|en   Sprache (sonst wird gefragt)
#
# Ist der Projektordner ein Git-Repository, holt das Skript vorher die
# neueste Fassung mit "git pull".

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

PREFIX=/usr/local
BIN="$PREFIX/bin/janus"
SOUNDS="$PREFIX/share/janus/sound-themes"
LIBDIR="$PREFIX/lib/janus"

DRY=0
YES=0
ZIP=""
# Sprache: -l, sonst JANUS_SPRACHE, sonst wird gefragt; Vorgabe ist die
# Sprache, die in Janus eingestellt ist (settings.ini), sonst LANG.
janus_language() {
    local dir="${XDG_CONFIG_HOME:-$HOME/.config}/janus" f v
    for f in "$dir/settings.ini" "$dir/einstellungen.ini"; do
        [ -f "$f" ] || continue
        v="$(sed -n -E 's/^[[:space:]]*(oberflaeche|oberfläche|interface_language)[[:space:]]*=[[:space:]]*([^[:space:];#]*).*/\2/Ip' "$f" | head -n 1)"
        case "${v,,}" in
            deutsch|german|de) echo de; return ;;
            englisch|english|en) echo en; return ;;
        esac
        return
    done
}
LANG_CHOSEN=0
UI_LANG="$(janus_language)"
if [ -n "${JANUS_SPRACHE:-}" ]; then UI_LANG="$JANUS_SPRACHE"; LANG_CHOSEN=1; fi
if [ -z "$UI_LANG" ]; then
    case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
fi
case "$UI_LANG" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }
SHOW_HELP=0
EXPECT_LANG=0
# Kurzoptionen (-ny) in einzelne Buchstaben zerlegen.
ARGS=()
for arg in "$@"; do
    if [[ "$arg" =~ ^-[a-zA-Z]{2,}$ ]]; then
        for ((k = 1; k < ${#arg}; k++)); do ARGS+=("-${arg:k:1}"); done
    else
        ARGS+=("$arg")
    fi
done
for arg in "${ARGS[@]+"${ARGS[@]}"}"; do
    if [ "$EXPECT_LANG" = 1 ]; then
        case "${arg,,}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
        LANG_CHOSEN=1
        EXPECT_LANG=0
        continue
    fi
    case "$arg" in
        -n|--trocken|--dry-run) DRY=1 ;;
        -y|--ja|--yes) YES=1 ;;
        -l|--sprache|--language) EXPECT_LANG=1 ;;
        --sprache=de*|--language=de*) UI_LANG=de; LANG_CHOSEN=1 ;;
        --sprache=*|--language=*) UI_LANG=en; LANG_CHOSEN=1 ;;
        -h|--hilfe|--help) SHOW_HELP=1 ;;
        *.zip) ZIP="$arg" ;;
        *) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
    esac
done
if [ "$SHOW_HELP" = 1 ]; then
    if [ "$UI_LANG" = en ]; then
        cat <<'HILFE'
Update Janus without setting everything up again.

Packages, Rust and the keyboard permissions stay as they are. The script
only rebuilds Janus, the Wine bridge and the sound theme and replaces the
installed files. If Janus is running, it is stopped briefly and started
again afterwards.

Usage (as a normal user, NOT with sudo):
  ./scripts/update.sh                   build and install this project folder
  ./scripts/update.sh ~/Downloads/janus.zip
                                               take a new version from a zip file
  ./scripts/update.sh -n, --dry-run     only show what would happen
  ./scripts/update.sh -y, --yes         no questions
  ./scripts/update.sh -l, --language de|en   language (otherwise you are asked)

If the project folder is a git repository, the script first gets the
newest version with "git pull".
HILFE
    else
        sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
    fi
    exit 0
fi

# Zuerst nach der Sprache fragen (zweisprachig), wenn jemand davor sitzt.
if [ "$LANG_CHOSEN" = 0 ] && [ "$YES" = 0 ] && [ -t 0 ]; then
    echo "Sprache wählen / Choose language:"
    echo "  1 = Deutsch"
    echo "  2 = English"
    if [ "$UI_LANG" = de ]; then default=1; else default=2; fi
    choice=""
    read -r -p "1/2 [$default]: " choice || choice=""
    case "${choice:-$default}" in
        1|d|de|deutsch) UI_LANG=de ;;
        2|e|en|english|englisch) UI_LANG=en ;;
    esac
    echo
fi

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STEP=0
say()  { echo "$*"; }
step() { STEP=$((STEP + 1)); echo; echo "$(t Schritt Step) $STEP: $*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }
run()  { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $*"; else "$@"; fi; }
SUDO=sudo
command -v sudo > /dev/null 2>&1 || { command -v doas > /dev/null 2>&1 && SUDO=doas; }
root() { if [ "$(id -u)" = 0 ]; then run "$@"; else run "$SUDO" "$@"; fi; }
# shellcheck source=package-manager.sh
source "$(dirname "${BASH_SOURCE[0]}")/package-manager.sh"
# shellcheck source=version.sh
source "$(dirname "${BASH_SOURCE[0]}")/version.sh"
PM="${JANUS_PAKETVERWALTUNG:-$(detect_pm)}"
ME="${USER:-$(id -un)}"

# Menüeintrag für das Einstellungsfenster anlegen.
root_write_desktop_settings() {
    local f="$PREFIX/share/applications/janus-settings.desktop"
    local text='[Desktop Entry]
Type=Application
Name=Janus Einstellungen
Name[en]=Janus Settings
Comment=Sprachausgabe, Braille, Tastatur und Klänge von Janus einstellen
Comment[en]=Set up speech, braille, keyboard and sounds of Janus
Exec=janus-settings
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Sprachausgabe;Braille;Einstellungen;'
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $f anlegen" "  would create $f")"
    else
        root mkdir -p "$PREFIX/share/applications"
        printf '%s\n' "$text" | "$SUDO" tee "$f" > /dev/null
        say "$(t "Neu im Startmenü: Janus Einstellungen (oder Janus+J)." "New in the start menu: Janus Settings (or Janus+J).")"
    fi
}

if [ -n "${SUDO_USER:-}" ] || { [ "$(id -u)" = 0 ] && [ "$DRY" = 0 ]; }; then
    fail "$(t "Bitte als normaler Benutzer starten, ohne sudo. Das Skript fragt selbst nach dem Passwort." "Please run as a normal user, without sudo. The script asks for the password itself.")"
fi
[ -x "$BIN" ] || [ "$DRY" = 1 ] || fail "$(t "Janus ist noch nicht installiert. Bitte zuerst ./scripts/install.sh ausführen." "Janus is not installed yet. Please run ./scripts/install.sh first.")"

OLD_VERSION="$("$BIN" --version 2>/dev/null || echo "janus ($(t "ältere Fassung" "older version"))")"
say "$(t "Janus wird aktualisiert." "Updating Janus.")"
say "$(t "Installiert: $OLD_VERSION" "Installed: $OLD_VERSION")"
[ "$DRY" = 1 ] && say "$(t "Trockenlauf: Es wird nichts verändert." "Dry run: nothing will be changed.")"

# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
if ! command -v cargo > /dev/null; then
    [ "$DRY" = 1 ] && say "$(t "Achtung: Rust (cargo) nicht gefunden." "Warning: Rust (cargo) not found.")" \
        || fail "$(t "Rust (cargo) nicht gefunden. Bitte ./scripts/install.sh ausführen." "Rust (cargo) not found. Please run ./scripts/install.sh.")"
fi

# ─────────────────────────── Neue Fassung holen ───────────────────────────

if [ -n "$ZIP" ]; then
    step "$(t "Neue Fassung aus $ZIP übernehmen" "Take the new version from $ZIP")"
    [ -f "$ZIP" ] || fail "$(t "Datei $ZIP nicht gefunden." "File $ZIP not found.")"
    command -v unzip > /dev/null || fail "$(t "unzip fehlt: bitte das Paket unzip installieren" "unzip is missing: please install the package unzip")"
    TMP="$(mktemp -d)"
    unzip -q "$ZIP" -d "$TMP"
    NEW="$TMP/janus"
    [ -f "$NEW/Cargo.toml" ] || fail "$(t "In der Zip-Datei steckt kein Ordner janus mit Cargo.toml." "The zip file contains no folder janus with Cargo.toml.")"
    NEW_VER="$(sed -n 's/^version = "\(.*\)"/\1/p' "$NEW/Cargo.toml" | head -n 1)"
    say "$(t "Neue Fassung in der Zip: $NEW_VER" "New version in the zip: $NEW_VER")"
    # Vor dem Austausch der Ordner fragen.
    confirm_version "$OLD_VERSION" "$NEW_VER" || { rm -rf "$TMP"; exit 0; }
    ASKED=1
    # Den alten Ordner als Sicherung behalten (nur die letzte), den
    # Bauordner "target" übernehmen, damit nicht alles neu übersetzt wird.
    BACKUP="$PROJECT.vorher"
    run rm -rf "$BACKUP"
    run mv "$PROJECT" "$BACKUP"
    run mv "$NEW" "$PROJECT"
    if [ -d "$BACKUP/target" ]; then
        run mv "$BACKUP/target" "$PROJECT/target"
    fi
    rm -rf "$TMP"
    say "$(t "Alter Ordner gesichert unter $BACKUP" "Old folder backed up as $BACKUP")"
elif [ -d "$PROJECT/.git" ]; then
    step "$(t "Neueste Fassung mit git holen" "Get the newest version with git")"
    (cd "$PROJECT" && run git pull --ff-only) || say "$(t "git pull ging nicht, baue den vorhandenen Stand." "git pull failed, building the current state.")"
fi

NEW_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$PROJECT/Cargo.toml" | head -n 1)"
[ "${ASKED:-0}" = 1 ] || confirm_version "$OLD_VERSION" "$NEW_VERSION" || exit 0

# ─────────────────────────── Bauen ───────────────────────────

step "$(t "Janus $NEW_VERSION bauen" "Build Janus $NEW_VERSION")"
# Braille braucht keine Bauoption: Janus spricht BrlAPI selbst (reines Rust).
(cd "$PROJECT" && run cargo build --release -p janus -p janus-settings -p janus-ext -p janus-clock -p janus-demo -p janus-demo-extension)

BRIDGE_EXE="$PROJECT/target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
BRIDGE_OK=0
if rustup target list --installed 2>/dev/null | grep -q x86_64-pc-windows-gnu; then
    step "$(t "Wine-Brücke bauen" "Build the Wine bridge")"
    if (cd "$PROJECT" && run cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge); then
        BRIDGE_OK=1
    else
        say "$(t "Wine-Brücke ließ sich nicht bauen; die alte bleibt installiert." "The Wine bridge could not be built; the old one stays installed.")"
    fi
fi

# ─────────────────────────── Janus anhalten ───────────────────────────

WAS_RUNNING=0
if pgrep -x janus > /dev/null; then
    WAS_RUNNING=1
    step "$(t "Laufendes Janus kurz beenden" "Stop the running Janus briefly")"
    run pkill -x janus
    sleep 1
fi

# ─────────────────────────── Installieren ───────────────────────────

step "$(t "Neue Dateien installieren" "Install the new files")"
if [ "$DRY" = 0 ]; then
    if [ "$SUDO" = sudo ]; then sudo -v || fail "$(t "sudo hat nicht geklappt." "sudo failed.")"; fi
fi
root install -m 755 "$PROJECT/target/release/janus" "$BIN"
root install -m 755 "$PROJECT/target/release/janus-settings" "$PREFIX/bin/janus-settings"
EXT_BIN_DIR="$PROJECT/target/release"
# Erweiterungen: Werkzeug janus-ext, Beispiel "Uhr" (aus; einschalten mit
# janus-ext enable clock) und der Quellcode für eigene Erweiterungen und die
# Wine-Brücke (share/janus/source).
if [ -x "$EXT_BIN_DIR/janus-ext" ]; then
    root install -m 755 "$EXT_BIN_DIR/janus-ext" "$PREFIX/bin/janus-ext"
fi
if [ -x "$EXT_BIN_DIR/clock" ]; then
    root mkdir -p "$PREFIX/share/janus/extensions/clock"
    root install -m 644 "$PROJECT/extensions/clock/extension.ini" "$PREFIX/share/janus/extensions/clock/extension.ini"
    root install -m 755 "$EXT_BIN_DIR/clock" "$PREFIX/share/janus/extensions/clock/clock"
fi
# Vorführung: Zusatzprogramm janus-demo und Erweiterung "demo" (aus;
# einschalten mit janus-ext enable demo).
if [ -x "$EXT_BIN_DIR/janus-demo" ]; then
    root install -m 755 "$EXT_BIN_DIR/janus-demo" "$PREFIX/bin/janus-demo"
fi
if [ -x "$EXT_BIN_DIR/demo" ]; then
    root mkdir -p "$PREFIX/share/janus/extensions/demo"
    root install -m 644 "$PROJECT/extensions/demo/extension.ini" "$PREFIX/share/janus/extensions/demo/extension.ini"
    root install -m 755 "$EXT_BIN_DIR/demo" "$PREFIX/share/janus/extensions/demo/demo"
fi
if [ -f "$PROJECT/crates/janus-extension/Cargo.toml" ]; then
    SRC_TMP="$(mktemp -d)"
    bash "$PROJECT/scripts/stage-source.sh" "$PROJECT" "$SRC_TMP/source"
    root rm -rf "$PREFIX/share/janus/source"
    root mkdir -p "$PREFIX/share/janus"
    root cp -r "$SRC_TMP/source" "$PREFIX/share/janus/source"
    rm -rf "$SRC_TMP"
fi
# Menüeintrag "Janus Spracheingabe einrichten" (neu ab 1.0.0-beta.20)
VOICE_DESKTOP="$PREFIX/share/applications/janus-voice.desktop"
if [ ! -f "$VOICE_DESKTOP" ]; then
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $VOICE_DESKTOP anlegen" "  would create $VOICE_DESKTOP")"
    else
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus Spracheingabe einrichten
Name[en]=Janus set up voice input
Comment=Whisper oder Vosk für die Spracheingabe von Janus einrichten (Janus+V)
Comment[en]=Set up Whisper or Vosk for the voice input of Janus (Janus+V)
Exec=janus-settings --setup-voice
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Spracheingabe;Whisper;Vosk;Diktieren;Voice;Dictation;' | "$SUDO" tee "$VOICE_DESKTOP" > /dev/null
        say "$(t "Neu im Startmenü: Janus Spracheingabe einrichten." "New in the start menu: Janus set up voice input.")"
    fi
fi

# Menüeintrag "Janus aktualisieren" (neu ab 1.0.0-beta.13)
UPD_DESKTOP="$PREFIX/share/applications/janus-update.desktop"
if [ ! -f "$UPD_DESKTOP" ]; then
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $UPD_DESKTOP anlegen" "  would create $UPD_DESKTOP")"
    else
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus aktualisieren
Name[en]=Janus update
Comment=Neuere Version von Janus suchen und installieren (Downloads oder GitHub)
Comment[en]=Find and install a newer version of Janus (Downloads or GitHub)
Exec=janus --update --wait
Terminal=true
Categories=Accessibility;System;
Keywords=Screenreader;Update;Aktualisieren;Aktualisierung;Version;' | "$SUDO" tee "$UPD_DESKTOP" > /dev/null
        say "$(t "Neu im Startmenü: Janus aktualisieren." "New in the start menu: Janus update.")"
    fi
fi
# Menüeintrag "Janus Erweiterung erstellen" (neu ab 1.0.0-beta.11)
EXT_DESKTOP="$PREFIX/share/applications/janus-extensions.desktop"
if [ ! -f "$EXT_DESKTOP" ]; then
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $EXT_DESKTOP anlegen" "  would create $EXT_DESKTOP")"
    else
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus Erweiterung erstellen
Name[en]=Janus Create extension
Comment=Eigene Erweiterung für Janus Schritt für Schritt anlegen (im Terminal)
Comment[en]=Create your own extension for Janus step by step (in a terminal)
Exec=janus-ext new
Terminal=true
Categories=Accessibility;Development;
Keywords=Screenreader;Erweiterung;Extension;Script;Skript;Rust;' | "$SUDO" tee "$EXT_DESKTOP" > /dev/null
        say "$(t "Neu im Startmenü: Janus Erweiterung erstellen." "New in the start menu: Janus Create extension.")"
    fi
fi
# Menüeintrag für die Wine-Brücke (neu ab 1.0.0-beta.6; früher deutscher Dateiname)
WINE_DESKTOP="$PREFIX/share/applications/janus-wine-bridge.desktop"
OLD_WINE_DESKTOP="$PREFIX/share/applications/janus-wine-bruecke.desktop"
[ -f "$OLD_WINE_DESKTOP" ] && run "$SUDO" rm -f "$OLD_WINE_DESKTOP"
if [ ! -f "$WINE_DESKTOP" ]; then
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $WINE_DESKTOP anlegen" "  would create $WINE_DESKTOP")"
    else
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus Wine-Brücke
Name[en]=Janus Wine bridge
Comment=Wine-Brücke einstellen und installieren (Windows-Programme in Wine lesen)
Comment[en]=Set up and install the Wine bridge (read Windows programs in Wine)
Exec=janus-settings --wine
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Wine;Windows;Brücke;Bridge;' | "$SUDO" tee "$WINE_DESKTOP" > /dev/null
        say "$(t "Neu im Startmenü: Janus Wine-Brücke." "New in the start menu: Janus Wine bridge.")"
    fi
fi
# Menüeintrag für die Übungen (neu ab 1.0.0-beta.5)
EXERCISES_DESKTOP="$PREFIX/share/applications/janus-exercises.desktop"
if [ ! -f "$EXERCISES_DESKTOP" ]; then
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $EXERCISES_DESKTOP anlegen" "  would create $EXERCISES_DESKTOP")"
    else
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus Übungen
Name[en]=Janus Exercises
Comment=Einführung in Janus mit Übungen zum Mitmachen
Comment[en]=Introduction to Janus with exercises to try out
Exec=janus --exercises
Terminal=false
Categories=Accessibility;Education;
Keywords=Screenreader;Einführung;Übungen;Tutorial;Exercises;' | "$SUDO" tee "$EXERCISES_DESKTOP" > /dev/null
        say "$(t "Neu im Startmenü: Janus Übungen (oder Janus+E)." "New in the start menu: Janus Exercises (or Janus+E).")"
    fi
fi
# Menüeintrag für das Einstellungsfenster (neu ab 0.9.7)
if [ ! -f "$PREFIX/share/applications/janus-settings.desktop" ]; then
    root_write_desktop_settings
fi
# Frühere deutsche Dateinamen (bis 1.0.0-beta.6) wegräumen; die englischen
# sind eben angelegt worden.
for old in "$PREFIX/bin/janus-einstellungen" \
           "$PREFIX/share/applications/janus-einstellungen.desktop" \
           "$PREFIX/share/applications/janus-uebungen.desktop"; do
    if [ -e "$old" ]; then
        root rm -f "$old"
        say "$(t "Alter Name entfernt:" "Old name removed:") $old"
    fi
done
if [ -d "$PREFIX/share/janus/klangthemen/standard" ]; then
    root rm -rf "$PREFIX/share/janus/klangthemen/standard"
    root rmdir "$PREFIX/share/janus/klangthemen" 2>/dev/null || true
fi
root mkdir -p "$SOUNDS"
root rm -rf "$SOUNDS/standard"
root cp -r "$PROJECT/sounds/standard" "$SOUNDS/standard"
if [ "$BRIDGE_OK" = 1 ]; then
    root mkdir -p "$LIBDIR"
    root install -m 644 "$BRIDGE_EXE" "$LIBDIR/janus-wine-bridge.exe"
fi

# Ältere Janus-Fassungen haben die Desktop-Einstellung "Screenreader
# eingeschaltet" gesetzt; dann startet Cinnamon/GNOME Orca mit.
orca_check() {
    local on=0 key
    for schema in org.gnome.desktop.a11y.applications org.cinnamon.desktop.a11y.applications; do
        key="$(gsettings get "$schema" screen-reader-enabled 2>/dev/null || true)"
        [ "$key" = true ] && on=1
    done
    if [ "$on" = 0 ]; then
        say "$(t "Orca startet nicht automatisch mit. Gut." "Orca does not start automatically. Good.")"
        return
    fi
    say "$(t "Die Desktop-Einstellung \"Screenreader eingeschaltet\" ist an; deshalb" "The desktop setting \"screen reader enabled\" is on; that is why")"
    say "$(t "startet Orca bei der Anmeldung und zusammen mit Janus." "Orca starts at login and together with Janus.")"
    local answer=""
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde fragen und dann screen-reader-enabled auf false setzen" "  would ask and then set screen-reader-enabled to false")"
        return
    fi
    if [ "${YES:-0}" = 1 ]; then
        answer=j
    else
        read -r -p "$(t "Orca-Autostart ausschalten? [J/n] " "Turn off Orca autostart? [Y/n] ")" answer || answer=""
    fi
    case "${answer,,}" in
        ""|j|ja|y|yes)
            for schema in org.gnome.desktop.a11y.applications org.cinnamon.desktop.a11y.applications; do
                gsettings set "$schema" screen-reader-enabled false 2>/dev/null || true
            done
            say "$(t "Ausgeschaltet. Orca lässt sich weiterhin von Hand mit Super+Alt+S starten." "Disabled. Orca can still be started by hand with Super+Alt+S.")" ;;
        *) say "$(t "Unverändert gelassen." "Left unchanged.")" ;;
    esac
}

step "$(t "Orca-Mitstart prüfen" "Check whether Orca starts too")"
orca_check

# Ältere Janus-Fassungen haben brltty.service eingeschaltet. Bei USB-Zeilen
# startet udev aber schon eine eigene BRLTTY-Instanz; zwei BRLTTY streiten
# sich um die Zeile, beenden sich und starten immer wieder neu.
if systemctl is-enabled brltty.service > /dev/null 2>&1; then
    say "$(t "Hinweis: brltty.service ist eingeschaltet (von einer älteren Janus-Fassung)." "Note: brltty.service is enabled (by an older Janus version).")"
    say "$(t "Bei einer USB-Braillezeile startet udev BRLTTY schon selbst; zwei BRLTTY" "With a USB braille display udev already starts BRLTTY itself; two BRLTTY")"
    say "$(t "streiten sich dann um die Zeile und starten ständig neu." "instances then fight over the display and keep restarting.")"
    answer=""
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde fragen, ob brltty.service ausgeschaltet werden soll" "  would ask whether to disable brltty.service")"
    else
        read -r -p "$(t "brltty.service ausschalten (empfohlen bei USB-Zeilen)? [J/n] " "Disable brltty.service (recommended for USB displays)? [Y/n] ")" answer || answer=""
        case "${answer,,}" in
            ""|j|ja|y|yes)
                root systemctl disable --now brltty.service || true
                say "$(t "Ausgeschaltet. Braillezeile einmal ab- und wieder anstecken." "Disabled. Unplug the braille display once and plug it in again.")" ;;
        esac
    fi
fi

# Braille ist jetzt immer dabei: BRLTTY muss installiert sein und du musst
# in der Gruppe brlapi sein, sonst lässt BRLTTY Janus nicht an die Zeile.
step "$(t "Braillezeile vorbereiten" "Prepare the braille display")"
BRL_RELOGIN=0
if ! command -v brltty > /dev/null 2>&1; then
    say "$(t "BRLTTY fehlt und wird installiert." "BRLTTY is missing and will be installed.")"
    pm_install "$PM" brltty
fi
if getent group brlapi > /dev/null && ! id -nG "$ME" | tr ' ' '\n' | grep -qx brlapi; then
    root usermod -aG brlapi "$ME"
    BRL_RELOGIN=1
    say "$(t "Du bist jetzt in der Gruppe brlapi. Das wirkt erst nach Ab- und Anmelden." "You are now in the group brlapi. This takes effect after logging out and in.")"
else
    say "$(t "BRLTTY und Gruppe brlapi sind bereit." "BRLTTY and the group brlapi are ready.")"
fi

# Ist Janus im Anmeldebildschirm eingeschaltet, dessen Startskripte erneuern.
if [ -f /etc/lightdm/lightdm.conf.d/90-janus.conf ] && [ -d "$PROJECT/system" ]; then
    root install -m 755 "$PROJECT/system/janus-greeter-wrapper" "$LIBDIR/janus-greeter-wrapper"
    root install -m 755 "$PROJECT/system/janus-greeter-inner" "$LIBDIR/janus-greeter-inner"
    say "$(t "Startskripte für den Anmeldebildschirm erneuert." "Start scripts for the login screen renewed.")"
fi

# Rechte nur prüfen, nicht ändern.
if ! id -nG "$ME" | tr ' ' '\n' | grep -qx input; then
    say "$(t "Hinweis: Du bist nicht in der Gruppe 'input'. Für die globale Tastatur einmal" "Note: you are not in the group 'input'. For the global keyboard, run")"
    say "$(t "./scripts/install.sh ausführen." "./scripts/install.sh once.")"
fi

# ─────────────────────────── Fertig ───────────────────────────

echo
if [ "$DRY" = 0 ]; then
    NOW_VERSION="$("$BIN" --version)"
    say "$(t "Aktualisiert: $OLD_VERSION → $NOW_VERSION" "Updated: $OLD_VERSION → $NOW_VERSION")"
else
    say "$(t "Trockenlauf beendet: $OLD_VERSION → janus $NEW_VERSION" "Dry run finished: $OLD_VERSION → janus $NEW_VERSION")"
fi
if [ "$WAS_RUNNING" = 1 ]; then
    say "$(t "Janus wird wieder gestartet." "Starting Janus again.")"
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde ausführen: janus (im Hintergrund)" "  would run: janus (in the background)")"
    else
        setsid "$BIN" > /dev/null 2>&1 < /dev/null &
    fi
fi
if [ "$BRL_RELOGIN" = 1 ]; then
    say "$(t "Wichtig für die Braillezeile: einmal ab- und wieder anmelden." "Important for the braille display: log out and back in once.")"
fi
