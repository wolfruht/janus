#!/bin/bash
# Janus installieren: Pakete, Programm, Klangthema und Rechte für die
# globale Tastatur. Für alle gängigen Linux-Distributionen (apt, dnf, yum,
# zypper, pacman, apk, xbps, eopkg).
#
# Liegen fertige Programme im Ordner prebuilt/ (so in der .run-Datei) und
# laufen sie auf diesem System, werden sie direkt installiert. Sonst baut
# das Skript Janus aus dem Quellcode (Rust wird bei Bedarf eingerichtet).
#
# Aufruf (als normaler Benutzer, NICHT mit sudo; das Skript fragt selbst):
#   ./scripts/install.sh                     installieren
#   ./scripts/install.sh -y, --ja            keine Rückfragen
#   ./scripts/install.sh -n, --trocken       nur zeigen, was passieren würde
#   ./scripts/install.sh -s, --selbst-bauen  immer aus dem Quellcode bauen
#   ./scripts/install.sh -u, --deinstallieren   alles wieder entfernen
#                                    (oder: ./scripts/uninstall.sh)
#   Die englischen Namen gehen auch: --yes, --dry-run, --build,
#   --uninstall, --language
#   ./scripts/install.sh -l, --sprache de|en    Sprache der Installation
#                                                    (sonst wird gefragt)
#   Kurzoptionen lassen sich zusammenfassen: -yn
#
# Danach startet man Janus einfach mit "janus" oder über das Startmenü.
#
# Die Ausgaben sind schlichter Text ohne Farben, damit sie sich gut mit
# Screenreader und Braillezeile lesen lassen.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

PREFIX=/usr/local
BIN="$PREFIX/bin/janus"
SOUNDS="$PREFIX/share/janus/sound-themes"
DESKTOP_FILE="$PREFIX/share/applications/janus.desktop"
SETTINGS_BIN="$PREFIX/bin/janus-settings"
SETTINGS_DESKTOP="$PREFIX/share/applications/janus-settings.desktop"
EXERCISES_DESKTOP="$PREFIX/share/applications/janus-exercises.desktop"
WINE_DESKTOP="$PREFIX/share/applications/janus-wine-bridge.desktop"
EXT_DESKTOP="$PREFIX/share/applications/janus-extensions.desktop"
UPD_DESKTOP="$PREFIX/share/applications/janus-update.desktop"
VOICE_DESKTOP="$PREFIX/share/applications/janus-voice.desktop"
AUTOSTART_FILE="$HOME/.config/autostart/janus.desktop"
UDEV_RULE=/etc/udev/rules.d/99-janus-uinput.rules
# Textkonsole: Leserechte auf /dev/vcsa* für den, der am Rechner sitzt.
# Muss vor 73-seat-late.rules kommen, sonst wirkt "uaccess" nicht.
CONSOLE_RULE=/etc/udev/rules.d/70-janus-console.rules
MODULES_CONF=/etc/modules-load.d/janus-uinput.conf

BRAILLE=1  # Braille ist immer dabei; --braille gibt es nur noch für alte Anleitungen.
YES=0
DRY=0
UNINSTALL=0
FORCE_BUILD=0
# Sprache: Deutsch oder Englisch. Vorgabe aus LANG, mit -l oder JANUS_SPRACHE
# fest, sonst wird am Anfang gefragt. Janus selbst spricht danach dieselbe
# Sprache (Einstellung oberflaeche / interface_language).
case "${JANUS_SPRACHE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}}" in
    de*) UI_LANG=de ;;
    *) UI_LANG=en ;;
esac
LANG_CHOSEN=0
[ -n "${JANUS_SPRACHE:-}" ] && LANG_CHOSEN=1
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }
# Kurzoptionen (-yn) in einzelne Buchstaben zerlegen.
ARGS=()
for arg in "$@"; do
    if [[ "$arg" =~ ^-[a-zA-Z]{2,}$ ]]; then
        for ((k = 1; k < ${#arg}; k++)); do ARGS+=("-${arg:k:1}"); done
    else
        ARGS+=("$arg")
    fi
done
SHOW_HELP=0
EXPECT_LANG=0
for arg in "${ARGS[@]+"${ARGS[@]}"}"; do
    if [ "$EXPECT_LANG" = 1 ]; then
        case "${arg,,}" in
            de*|deutsch|german) UI_LANG=de ;;
            en*|englisch) UI_LANG=en ;;
            *) echo "$(t "Unbekannte Sprache: $arg (de oder en)" "Unknown language: $arg (de or en)")"; exit 2 ;;
        esac
        LANG_CHOSEN=1
        EXPECT_LANG=0
        continue
    fi
    case "$arg" in
        -l|--sprache|--language) EXPECT_LANG=1 ;;
        --sprache=*|--language=*)
            case "${arg#*=}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
            LANG_CHOSEN=1 ;;
        --braille) BRAILLE=1 ;;
        --ja|--yes|-y) YES=1 ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -u|--deinstallieren|--uninstall) UNINSTALL=1 ;;
        -s|--selbst-bauen|--build) FORCE_BUILD=1 ;;
        -h|--hilfe|--help) SHOW_HELP=1 ;;
        *) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
    esac
done
if [ "$SHOW_HELP" = 1 ]; then
    if [ "$UI_LANG" = en ]; then
        cat <<'HILFE'
Install Janus: packages, program, sound theme and permissions for the
global keyboard. For all common Linux distributions (apt, dnf, yum,
zypper, pacman, apk, xbps, eopkg).

Usage (as a normal user, NOT with sudo; the script asks itself):
  ./scripts/install.sh                        install
  ./scripts/install.sh -y, --yes              no questions
  ./scripts/install.sh -n, --dry-run          only show what would happen
  ./scripts/install.sh -s, --build            always build from source
  ./scripts/install.sh -u, --uninstall        remove everything again
                                           (or: ./scripts/uninstall.sh)
  ./scripts/install.sh -l, --language de|en   language of the installation
                                           (otherwise you are asked)
  Short options can be combined: -yn

Afterwards start Janus simply with "janus" or from the start menu.
HILFE
    else
        sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'
    fi
    exit 0
fi

# Projektordner = Ordner über diesem Skript
PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STEP=0

say()  { echo "$*"; }
step() { STEP=$((STEP + 1)); echo; echo "$(t Schritt Step) $STEP: $*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }

# Befehl ausführen (oder bei --trocken nur zeigen)
run() {
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde ausführen: $*" "  would run: $*")"
    else
        "$@"
    fi
}

# Befehl mit Root-Rechten (sudo, sonst doas)
SUDO=sudo
command -v sudo > /dev/null 2>&1 || { command -v doas > /dev/null 2>&1 && SUDO=doas; }
root() {
    if [ "$(id -u)" = 0 ]; then run "$@"; else run "$SUDO" "$@"; fi
}

# Datei mit Root-Rechten schreiben: root_write DATEI INHALT
root_write() {
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $1 schreiben mit: $2" "  would write $1 with: $2")"
    elif [ "$(id -u)" = 0 ]; then
        printf '%s\n' "$2" > "$1"
    else
        printf '%s\n' "$2" | "$SUDO" tee "$1" > /dev/null
    fi
}

ask() {
    [ "$YES" = 1 ] && return 0
    local answer
    read -r -p "$1 $(t "[J/n]" "[Y/n]") " answer || answer=""
    case "${answer,,}" in
        ""|j|ja|y|yes) return 0 ;;
        *) return 1 ;;
    esac
}

# Der Benutzer, für den eingerichtet wird (auch wenn doch mit sudo gestartet).
TARGET_USER="${SUDO_USER:-${USER:-$(id -un)}}"

# shellcheck source=package-manager.sh
source "$(dirname "${BASH_SOURCE[0]}")/package-manager.sh"
PM="${JANUS_PAKETVERWALTUNG:-$(detect_pm)}"
# shellcheck source=version.sh
source "$(dirname "${BASH_SOURCE[0]}")/version.sh"

# ─────────────────────────── Sprache ───────────────────────────

# Ohne -l und mit Tastatur: zuerst nach der Sprache fragen (zweisprachig).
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
    LANG_CHOSEN=1
    echo
fi

# Die gewählte Sprache auch für Janus selbst eintragen. Eine vorhandene
# Einstellungsdatei bleibt erhalten, nur die Sprachzeile wird gesetzt.
set_janus_language() {
    [ "$LANG_CHOSEN" = 1 ] || return 0
    local dir="${XDG_CONFIG_HOME:-$HOME/.config}/janus"
    local file="$dir/settings.ini" value
    if [ "$UI_LANG" = de ]; then value=deutsch; else value=english; fi
    if [ "$DRY" = 1 ]; then
        echo "  $(t "würde in $file die Sprache $value eintragen" "would set the language $value in $file")"
        return 0
    fi
    mkdir -p "$dir"
    # Alte Datei einstellungen.ini übernehmen, sonst verdeckt die neue sie.
    [ ! -f "$file" ] && [ -f "$dir/einstellungen.ini" ] && cp "$dir/einstellungen.ini" "$file"
    if [ -f "$file" ] && grep -qiE '^[[:space:]]*(oberflaeche|oberfläche|interface_language)[[:space:]]*=' "$file"; then
        sed -i -E "s/^([[:space:]]*(oberflaeche|oberfläche|interface_language)[[:space:]]*=).*/\1 $value/I" "$file"
    elif [ -f "$file" ]; then
        if [ "$UI_LANG" = de ]; then
            printf '\n[Allgemein]\noberflaeche = %s\n' "$value" >> "$file"
        else
            printf '\n[General]\ninterface_language = %s\n' "$value" >> "$file"
        fi
    elif [ "$UI_LANG" = de ]; then
        printf '# Einstellungen von Janus (Janus+J öffnet das Einstellungsfenster)\n[Allgemein]\noberflaeche = %s\n' "$value" > "$file"
    else
        printf '# Janus settings (Janus+J opens the settings window)\n[General]\ninterface_language = %s\n' "$value" > "$file"
    fi
    say "$(t "Janus spricht Deutsch (Einstellung in $file)." "Janus speaks English (setting in $file).")"
}

# ─────────────────────────── Deinstallieren ───────────────────────────

if [ "$UNINSTALL" = 1 ]; then
    say "$(t "Janus wird entfernt." "Removing Janus.")"
    step "$(t "Programm und Klangthema entfernen" "Remove program and sound theme")"
    root rm -f "$BIN" "$DESKTOP_FILE" "$SETTINGS_BIN" "$SETTINGS_DESKTOP" "$EXERCISES_DESKTOP" "$WINE_DESKTOP" \
        "$PREFIX/bin/janus-ext" "$PREFIX/bin/janus-demo" "$EXT_DESKTOP" "$UPD_DESKTOP" "$VOICE_DESKTOP"
    # frühere deutsche Dateinamen
    root rm -f "$PREFIX/bin/janus-einstellungen" "$PREFIX/share/applications/janus-einstellungen.desktop" \
        "$PREFIX/share/applications/janus-uebungen.desktop" "$PREFIX/share/applications/janus-wine-bruecke.desktop"
    root rm -rf "$PREFIX/share/janus" "$PREFIX/lib/janus"
    run rm -f "$AUTOSTART_FILE"
    step "$(t "Regel für die virtuelle Tastatur entfernen" "Remove the rule for the virtual keyboard")"
    root rm -f "$UDEV_RULE" "$CONSOLE_RULE" "$MODULES_CONF"
    if [ -f /etc/lightdm/lightdm.conf.d/90-janus.conf ]; then
        run "$PROJECT/scripts/login-screen.sh" ausschalten
    fi
    root rm -rf /etc/janus
    command -v udevadm > /dev/null && root udevadm control --reload-rules
    echo
    say "$(t "Fertig. Die Gruppe 'input' wurde nicht verändert, weil andere Programme" "Done. The group 'input' was left unchanged because other programs")"
    say "$(t "sie auch brauchen können. Wer sie nicht mehr braucht:" "may need it too. If you no longer need it:")"
    say "  sudo gpasswd -d $TARGET_USER input"
    [ -d "$PROJECT/crates" ] && say "$(t "Der Projektordner $PROJECT bleibt erhalten." "The project folder $PROJECT is kept.")"
    exit 0
fi

# ─────────────────────────── Prüfungen ───────────────────────────

say "$(t "Janus wird installiert." "Installing Janus.")"
say "$(t "System: $(distro_name), $(uname -m), Paketverwaltung: ${PM%-get}" "System: $(distro_name), $(uname -m), package manager: ${PM%-get}")"
if [ -x "$BIN" ]; then
    # Schon installiert: von welcher Fassung auf welche? Bei derselben oder
    # einer älteren Fassung lieber nachfragen (Standard: nein).
    OLD_VERSION="$("$BIN" --version 2>/dev/null || t 'ältere Fassung' 'older version')"
    NEW_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$PROJECT/Cargo.toml" 2>/dev/null | head -n 1)"
    [ -n "$NEW_VERSION" ] || NEW_VERSION="$("$PROJECT/prebuilt/janus" --version 2>/dev/null || true)"
    confirm_version "$OLD_VERSION" "$NEW_VERSION" || exit 0
fi
[ "$DRY" = 1 ] && say "$(t "Trockenlauf: Es wird nichts verändert." "Dry run: nothing will be changed.")"

if [ "$(id -u)" = 0 ] && [ -z "${SUDO_USER:-}" ]; then
    fail "$(t "Bitte als normaler Benutzer starten, nicht als root. Das Skript fragt selbst nach dem Passwort." "Please run as a normal user, not as root. The script asks for the password itself.")"
fi
if [ -n "${SUDO_USER:-}" ]; then
    fail "$(t "Bitte ohne sudo starten: ./scripts/install.sh – sonst landet Rust beim falschen Benutzer." "Please run without sudo: ./scripts/install.sh – otherwise Rust ends up with the wrong user.")"
fi
[ "$(uname -s)" = Linux ] || fail "$(t "Dieses Skript ist nur für Linux." "This script is for Linux only.")"
if [ "$PM" = none ]; then
    say "$(t "Keine bekannte Paketverwaltung gefunden. Bitte diese Pakete von Hand" "No known package manager found. Please install these packages")"
    say "$(t "installieren: speech-dispatcher, espeak-ng, at-spi2-core, GTK 3, brltty." "by hand: speech-dispatcher, espeak-ng, at-spi2-core, GTK 3, brltty.")"
fi

# Fertige Programme (aus der .run-Datei) verwenden, wenn sie hier laufen.
PREBUILT="$PROJECT/prebuilt"
USE_PREBUILT=0
if [ "$FORCE_BUILD" = 0 ] && [ -x "$PREBUILT/janus" ] && [ -x "$PREBUILT/janus-settings" ]; then
    if "$PREBUILT/janus" --version > /dev/null 2>&1; then
        USE_PREBUILT=1
        say "$(t "Die mitgelieferten Programme laufen auf diesem System; es muss nichts gebaut werden." "The included programs run on this system; nothing needs to be built.")"
    else
        say "$(t "Die mitgelieferten Programme laufen hier nicht (andere Architektur oder" "The included programs do not run here (different architecture or")"
        say "$(t "ältere Systembibliotheken). Janus wird deshalb aus dem Quellcode gebaut." "older system libraries). Janus will therefore be built from source.")"
    fi
fi
if [ "$USE_PREBUILT" = 0 ]; then
    [ -f "$PROJECT/Cargo.toml" ] || fail "$(t "Weder lauffähige fertige Programme noch Quellcode (Cargo.toml) gefunden." "Found neither working prebuilt programs nor source code (Cargo.toml).")"
fi

if [ "$DRY" = 0 ] && [ "$(id -u)" != 0 ]; then
    command -v "$SUDO" > /dev/null || fail "$(t "Weder sudo noch doas gefunden." "Found neither sudo nor doas.")"
    say "$(t "Für Pakete und Rechte wird gleich dein Passwort für $SUDO gebraucht." "Your password for $SUDO is needed in a moment for packages and permissions.")"
    if [ "$SUDO" = sudo ]; then
        sudo -v || fail "$(t "sudo hat nicht geklappt." "sudo failed.")"
    fi
fi

# ─────────────────────────── Pakete ───────────────────────────

step "$(t "Systempakete installieren" "Install system packages")"
# brltty bringt die Treiber für die Braillezeilen; Janus spricht BrlAPI selbst.
# Zum Bauen kommen Compiler und mingw (für die Wine-Brücke) dazu.
PACKAGES="$(runtime_packages "$PM")"
if [ "$USE_PREBUILT" = 0 ]; then
    PACKAGES="$(build_packages "$PM") $PACKAGES"
fi
if [ "$PM" != none ]; then
    say "$(t "Pakete: $PACKAGES" "Packages: $PACKAGES")"
    pm_refresh "$PM" || say "$(t "Paketquellen ließen sich nicht auffrischen; es geht trotzdem weiter." "Could not refresh the package sources; continuing anyway.")"
    pm_install "$PM" "$PACKAGES"
fi

BIN_DIR="$PROJECT/target/release"
BRIDGE_EXE="$PROJECT/target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
BRIDGE_OK=0
if [ "$USE_PREBUILT" = 1 ]; then
    BIN_DIR="$PREBUILT"
    if [ -f "$PREBUILT/janus-wine-bridge.exe" ]; then
        BRIDGE_EXE="$PREBUILT/janus-wine-bridge.exe"
        BRIDGE_OK=1
    fi
fi

if [ "$USE_PREBUILT" = 0 ]; then
# ─────────────────────────── Rust ───────────────────────────

step "$(t "Rust prüfen" "Check Rust")"
if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
fi
if command -v cargo > /dev/null; then
    say "$(t "Rust ist da: $(rustc --version)" "Rust is present: $(rustc --version)")"
else
    say "$(t "Rust ist noch nicht installiert." "Rust is not installed yet.")"
    if ask "$(t "Rust jetzt über rustup installieren?" "Install Rust via rustup now?")"; then
        if [ "$DRY" = 1 ]; then
            echo "$(t "  würde rustup von https://sh.rustup.rs installieren" "  would install rustup from https://sh.rustup.rs")"
        else
            curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
            # shellcheck disable=SC1091
            source "$HOME/.cargo/env"
        fi
    elif [ "$PM" != none ]; then
        say "$(t "Dann Rust aus den Paketen der Distribution (ohne Wine-Brücke)." "Then Rust from the distribution packages (without the Wine bridge).")"
        pm_install "$PM" "$(rust_packages "$PM")"
        command -v cargo > /dev/null || [ "$DRY" = 1 ] || fail "$(t "Ohne Rust lässt sich Janus nicht bauen." "Janus cannot be built without Rust.")"
    else
        fail "$(t "Ohne Rust lässt sich Janus nicht bauen." "Janus cannot be built without Rust.")"
    fi
fi

# ─────────────────────────── Bauen ───────────────────────────

step "$(t "Janus bauen (das dauert beim ersten Mal ein bis zwei Minuten)" "Build Janus (takes one or two minutes the first time)")"
(cd "$PROJECT" && run cargo build --release -p janus -p janus-settings -p janus-ext -p janus-clock -p janus-demo -p janus-demo-extension)

fi # Ende: nur beim Bauen aus dem Quellcode

if [ "$BRIDGE_OK" = 0 ] && [ "$USE_PREBUILT" = 1 ]; then
    [ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
fi
if [ "$BRIDGE_OK" = 1 ]; then
    : # mitgeliefert
elif [ "$USE_PREBUILT" = 1 ] && ! { command -v cargo > /dev/null && command -v rustup > /dev/null \
        && command -v x86_64-w64-mingw32-gcc > /dev/null && [ -f "$PROJECT/Cargo.toml" ]; }; then
    step "$(t "Wine-Brücke" "Wine bridge")"
    say "$(t "Die Wine-Brücke liegt nicht bei und lässt sich hier nicht bauen (dafür" "The Wine bridge is not included and cannot be built here (that")"
    say "$(t "braucht es Rust mit rustup und mingw). Janus läuft trotzdem; Wine-Programme" "needs Rust with rustup and mingw). Janus still works; Wine programs")"
    say "$(t "werden dann nur erkannt, aber nicht vorgelesen. Später nachholen mit:" "are then only detected, not read. To add it later:")"
    say "$(t "$PREFIX/share/janus/scripts/install-wine-bridge.sh" "$PREFIX/share/janus/scripts/install-wine-bridge.sh")"
else
step "$(t "Wine-Brücke bauen (Windows-Programm für Wine)" "Build the Wine bridge (Windows program for Wine)")"
if command -v rustup > /dev/null || [ "$DRY" = 1 ]; then
    if run rustup target add x86_64-pc-windows-gnu \
        && (cd "$PROJECT" && run cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge); then
        BRIDGE_OK=1
    else
        say "$(t "Die Wine-Brücke ließ sich nicht bauen. Janus läuft trotzdem; Wine-Programme" "The Wine bridge could not be built. Janus still works; Wine programs")"
        say "$(t "werden dann nur erkannt, aber nicht vorgelesen." "are then only detected, not read.")"
    fi
else
    say "$(t "rustup fehlt (Rust stammt aus Paketen). Ohne rustup gibt es kein Windows-Ziel;" "rustup is missing (Rust comes from packages). Without rustup there is no Windows target;")"
    say "$(t "die Wine-Brücke wird übersprungen." "the Wine bridge is skipped.")"
fi
fi # Ende Wine-Brücke

if [ "$USE_PREBUILT" = 0 ]; then
step "$(t "Tests laufen lassen" "Run tests")"
if [ "$DRY" = 1 ]; then
    echo "$(t "  würde ausführen: cargo test --release --workspace" "  would run: cargo test --release --workspace")"
elif (cd "$PROJECT" && cargo test --release --workspace -q > /dev/null 2>&1); then
    say "$(t "Alle Tests in Ordnung." "All tests passed.")"
else
    say "$(t "Achtung: Einige Tests sind fehlgeschlagen. Die Installation geht trotzdem weiter." "Warning: some tests failed. The installation continues anyway.")"
    say "$(t "Mit 'cargo test --workspace' im Projektordner siehst du die Einzelheiten." "Run 'cargo test --workspace' in the project folder for details.")"
fi
fi

# ─────────────────────────── Installieren ───────────────────────────

step "$(t "Programm nach $BIN und Klangthema nach $SOUNDS kopieren" "Copy program to $BIN and sound theme to $SOUNDS")"
root install -m 755 "$BIN_DIR/janus" "$BIN"
root install -m 755 "$BIN_DIR/janus-settings" "$SETTINGS_BIN"
# Frühere deutsche Dateinamen (bis 1.0.0-beta.6) wegräumen.
root rm -f "$PREFIX/bin/janus-einstellungen" "$PREFIX/share/applications/janus-einstellungen.desktop" \
    "$PREFIX/share/applications/janus-uebungen.desktop" "$PREFIX/share/applications/janus-wine-bruecke.desktop"
root rm -rf "$PREFIX/share/janus/klangthemen/standard"
root mkdir -p "$SOUNDS"
root rm -rf "$SOUNDS/standard"
root cp -r "$PROJECT/sounds/standard" "$SOUNDS/standard"
if [ "$BRIDGE_OK" = 1 ]; then
    root mkdir -p "$PREFIX/lib/janus"
    root install -m 644 "$BRIDGE_EXE" "$PREFIX/lib/janus/janus-wine-bridge.exe"
    say "$(t "Wine-Brücke nach $PREFIX/lib/janus kopiert." "Wine bridge copied to $PREFIX/lib/janus.")"
fi
# Skripte mitnehmen: Deinstallieren und Anmeldebildschirm funktionieren dann
# auch, wenn der Projektordner (z. B. aus der .run-Datei) weg ist.
root mkdir -p "$PREFIX/share/janus"
root rm -rf "$PREFIX/share/janus/scripts" "$PREFIX/share/janus/system"
root cp -r "$PROJECT/scripts" "$PREFIX/share/janus/scripts"
[ -d "$PROJECT/system" ] && root cp -r "$PROJECT/system" "$PREFIX/share/janus/system"
EXT_BIN_DIR="$BIN_DIR"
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
if ! command -v wine > /dev/null; then
    say "$(t "Hinweis: Wine ist nicht installiert. Für Windows-Programme das Paket wine installieren." "Note: Wine is not installed. For Windows programs, install the package wine.")"
fi

step "$(t "Menüeintrag anlegen" "Create menu entries")"
DESKTOP='[Desktop Entry]
Type=Application
Name=Janus Screenreader
GenericName=Screenreader
GenericName[en]=Screen reader
Comment=Screenreader für Linux- und Windows-Programme (Wine)
Comment[en]=Screen reader for Linux and Windows programs (Wine)
Exec=janus
Terminal=false
Categories=Accessibility;Utility;
Keywords=Screenreader;Barrierefreiheit;Braille;Wine;'
root mkdir -p "$PREFIX/share/applications"
root_write "$DESKTOP_FILE" "$DESKTOP"
root_write "$SETTINGS_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus Einstellungen
Name[en]=Janus Settings
Comment=Sprachausgabe, Braille, Tastatur und Klänge von Janus einstellen
Comment[en]=Set up speech, braille, keyboard and sounds of Janus
Exec=janus-settings
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Sprachausgabe;Braille;Einstellungen;'
root_write "$WINE_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus Wine-Brücke
Name[en]=Janus Wine bridge
Comment=Wine-Brücke einstellen und installieren (Windows-Programme in Wine lesen)
Comment[en]=Set up and install the Wine bridge (read Windows programs in Wine)
Exec=janus-settings --wine
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Wine;Windows;Brücke;Bridge;'
root_write "$UPD_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus aktualisieren
Name[en]=Janus update
Comment=Neuere Version von Janus suchen und installieren (Downloads oder GitHub)
Comment[en]=Find and install a newer version of Janus (Downloads or GitHub)
Exec=janus --update --wait
Terminal=true
Categories=Accessibility;System;
Keywords=Screenreader;Update;Aktualisieren;Aktualisierung;Version;'
root_write "$VOICE_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus Spracheingabe einrichten
Name[en]=Janus set up voice input
Comment=Whisper oder Vosk für die Spracheingabe von Janus einrichten (Janus+V)
Comment[en]=Set up Whisper or Vosk for the voice input of Janus (Janus+V)
Exec=janus-settings --setup-voice
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Spracheingabe;Whisper;Vosk;Diktieren;Voice;Dictation;'
root_write "$EXT_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus Erweiterung erstellen
Name[en]=Janus Create extension
Comment=Eigene Erweiterung für Janus Schritt für Schritt anlegen (im Terminal)
Comment[en]=Create your own extension for Janus step by step (in a terminal)
Exec=janus-ext new
Terminal=true
Categories=Accessibility;Development;
Keywords=Screenreader;Erweiterung;Extension;Script;Skript;Rust;'
root_write "$EXERCISES_DESKTOP" '[Desktop Entry]
Type=Application
Name=Janus Übungen
Name[en]=Janus Exercises
Comment=Einführung in Janus mit Übungen zum Mitmachen
Comment[en]=Introduction to Janus with exercises to try out
Exec=janus --exercises
Terminal=false
Categories=Accessibility;Education;
Keywords=Screenreader;Einführung;Übungen;Tutorial;Exercises;'
say "$(t "Janus, Janus Einstellungen, Janus Übungen, Janus Wine-Brücke, Janus Erweiterung erstellen und Janus aktualisieren stehen jetzt im Startmenü unter Barrierefreiheit." "Janus, Janus Settings, Janus Exercises, Janus Wine bridge, Janus Create extension and Janus update are now in the start menu under Accessibility.")"
say "$(t "Die Einstellungen öffnest du auch mit Janus+J." "You can also open the settings with Janus+J.")"

# ─────────────────────────── Rechte ───────────────────────────

step "$(t "Rechte für die globale Tastatur einrichten" "Set up permissions for the global keyboard")"
say "$(t "Janus liest die Tastatur direkt und braucht dafür die Gruppe 'input'" "Janus reads the keyboard directly and needs the group 'input'")"
say "$(t "und Schreibrechte auf die virtuelle Tastatur /dev/uinput." "and write access to the virtual keyboard /dev/uinput.")"
say "$(t "Hinweis: Programme in der Gruppe 'input' können alle Tastendrücke lesen." "Note: programs in the group 'input' can read all key presses.")"
say "$(t "Das ist bei Screenreadern so üblich, sollte man aber wissen." "That is usual for screen readers, but you should know it.")"
NEED_RELOGIN=0
getent group input > /dev/null || root groupadd -r input || true
if id -nG "$TARGET_USER" | tr ' ' '\n' | grep -qx input; then
    say "$(t "$TARGET_USER ist schon in der Gruppe 'input'." "$TARGET_USER is already in the group 'input'.")"
else
    root usermod -aG input "$TARGET_USER" || root addgroup "$TARGET_USER" input || true
    NEED_RELOGIN=1
fi
# Modul uinput bei jedem Start laden: systemd (modules-load.d) oder OpenRC/runit (/etc/modules).
if [ -d /etc/modules-load.d ] || command -v systemctl > /dev/null; then
    root mkdir -p /etc/modules-load.d
    root_write "$MODULES_CONF" 'uinput'
elif [ -f /etc/modules ] && ! grep -qx uinput /etc/modules; then
    root sh -c 'echo uinput >> /etc/modules'
fi
root modprobe uinput || say "$(t "Modul uinput ließ sich nicht laden; nach einem Neustart wird es geladen." "Could not load the uinput module; it will be loaded after a restart.")"
if [ -d /etc/udev ] || command -v udevadm > /dev/null; then
    root mkdir -p /etc/udev/rules.d
    root_write "$UDEV_RULE" 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"'
    root_write "$CONSOLE_RULE" 'SUBSYSTEM=="vc", KERNEL=="vcs[au]*", TAG+="uaccess"'
    root udevadm control --reload-rules || true
    root udevadm trigger --name-match=uinput || true
    root udevadm trigger --subsystem-match=vc || true
else
    say "$(t "Kein udev gefunden: Rechte für /dev/uinput werden nur bis zum Neustart gesetzt." "No udev found: permissions for /dev/uinput last only until the next restart.")"
    [ -e /dev/uinput ] && { root chgrp input /dev/uinput; root chmod 660 /dev/uinput; }
fi

if [ "$BRAILLE" = 1 ]; then
    step "$(t "BRLTTY einrichten" "Set up BRLTTY")"
    # Nur Mitglieder der Gruppe brlapi dürfen mit BRLTTY sprechen.
    if getent group brlapi > /dev/null && ! id -nG "$TARGET_USER" | grep -qw brlapi; then
        root usermod -aG brlapi "$TARGET_USER"
        NEED_RELOGIN=1
    fi
    # USB-Braillezeilen startet udev selbst mit einer eigenen BRLTTY-Instanz.
    # Ein zusätzlich eingeschalteter brltty.service streitet sich mit ihr um
    # die Zeile; dann beendet sich BRLTTY und startet immer wieder neu.
    say "$(t "BRLTTY startet von selbst, sobald eine USB-Braillezeile angesteckt ist." "BRLTTY starts by itself as soon as a USB braille display is plugged in.")"
    if command -v systemctl > /dev/null && systemctl is-enabled brltty.service > /dev/null 2>&1; then
        say "$(t "brltty.service ist zusätzlich eingeschaltet; das führt zu zwei BRLTTY," "brltty.service is also enabled; that leads to two BRLTTY instances")"
        say "$(t "die sich um die Zeile streiten. Er wird ausgeschaltet." "fighting over the display. It will be disabled.")"
        say "$(t "(Nur bei einer seriellen Braillezeile braucht man ihn: dann" "(Only a serial braille display needs it: then")"
        say " sudo systemctl enable --now brltty.service)"
        root systemctl disable --now brltty.service || true
    fi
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

step "$(t "Janus im Anmeldebildschirm" "Janus on the login screen")"
say "$(t "Janus kann schon im Anmeldebildschirm (LightDM) sprechen, damit du dich" "Janus can already speak on the login screen (LightDM), so you can")"
say "$(t "ohne Orca anmelden kannst. Ein- und ausschalten geht jederzeit mit" "log in without Orca. Turn it on or off at any time with")"
say "$(t "./scripts/login-screen.sh einschalten bzw. ausschalten." "./scripts/login-screen.sh einschalten or ausschalten.")"
GREETER=0
if [ "$YES" = 1 ]; then
    say "$(t "Mit --ja wird das nicht eingerichtet (lieber selbst entscheiden)." "With --ja this is not set up (better decide yourself).")"
elif command -v lightdm > /dev/null || [ "$DRY" = 1 ]; then
    answer=""
    read -r -p "$(t "Janus auch im Anmeldebildschirm sprechen lassen? [j/N] " "Let Janus speak on the login screen too? [y/N] ")" answer || answer=""
    case "${answer,,}" in j|ja|y|yes) GREETER=1 ;; esac
else
    say "$(t "LightDM nicht gefunden, übersprungen." "LightDM not found, skipped.")"
fi
if [ "$GREETER" = 1 ]; then
    if [ "$DRY" = 1 ]; then
        "$PROJECT/scripts/login-screen.sh" einschalten --trocken
    else
        "$PROJECT/scripts/login-screen.sh" einschalten
    fi
fi

step "$(t "Automatischer Start bei der Anmeldung" "Automatic start at login")"
say "$(t "Janus kann bei jeder Anmeldung von selbst starten." "Janus can start by itself at every login.")"
say "$(t "Läuft Orca ebenfalls automatisch, sprechen dann beide; Orca lässt sich" "If Orca also starts automatically, both will speak; Orca can be")"
say "$(t "unter Einstellungen, Barrierefreiheit ausschalten." "turned off under Settings, Accessibility.")"
AUTOSTART=0
if [ "$YES" = 1 ]; then
    say "$(t "Mit --ja wird der automatische Start nicht eingerichtet (lieber selbst entscheiden)." "With --ja automatic start is not set up (better decide yourself).")"
else
    answer=""
    read -r -p "$(t "Janus bei jeder Anmeldung automatisch starten? [j/N] " "Start Janus automatically at every login? [y/N] ")" answer || answer=""
    case "${answer,,}" in j|ja|y|yes) AUTOSTART=1 ;; esac
fi
if [ "$AUTOSTART" = 1 ]; then
    run mkdir -p "$(dirname "$AUTOSTART_FILE")"
    if [ "$DRY" = 1 ]; then
        echo "$(t "  würde $AUTOSTART_FILE anlegen" "  would create $AUTOSTART_FILE")"
    else
        printf '%s\nX-GNOME-Autostart-enabled=true\n' "$DESKTOP" > "$AUTOSTART_FILE"
    fi
    say "$(t "Janus startet ab der nächsten Anmeldung automatisch." "Janus starts automatically from the next login.")"
    say "$(t "Wieder abschalten: rm $AUTOSTART_FILE" "To turn it off again: rm $AUTOSTART_FILE")"
fi

# ─────────────────────────── Prüfen ───────────────────────────

step "$(t "Installation prüfen" "Check the installation")"
if [ "$DRY" = 0 ]; then
    "$BIN" --help > /dev/null && say "$(t "janus startet." "janus starts.")"
    "$BIN" --sound-themes | head -n 3
    if [ -e /dev/uinput ]; then
        say "/dev/uinput: $(stat -c "%G, $(t Rechte permissions) %A" /dev/uinput)"
    fi
fi

step "$(t "Sprache von Janus" "Language of Janus")"
set_janus_language

# ─────────────────────────── Fertig ───────────────────────────

echo
say "$(t "Janus ist installiert." "Janus is installed.")"
if [ "$NEED_RELOGIN" = 1 ]; then
    say "$(t "WICHTIG: Bitte einmal abmelden und wieder anmelden (oder neu starten)," "IMPORTANT: Please log out and back in once (or restart)")"
    say "$(t "damit die neue Gruppe gilt. Vorher funktioniert die globale Tastatur nicht." "so the new group applies. Until then the global keyboard does not work.")"
fi
echo
say "$(t "Starten (Orca vorher mit Super+Alt+S ausschalten): einfach" "Start (turn off Orca first with Super+Alt+S): simply")"
say "  janus"
say "$(t "oder über das Startmenü, Barrierefreiheit, Janus Screenreader." "or from the start menu, Accessibility, Janus Screenreader.")"
say "$(t "Janus erkennt selbst, ob du in einem Linux- oder einem Wine-Programm bist," "Janus detects by itself whether you are in a Linux or a Wine program")"
say "$(t "und startet für Wine-Programme die Wine-Brücke von selbst." "and starts the Wine bridge for Wine programs by itself.")"
say "$(t "Beenden: Janus+Q (Janus-Taste ist die Feststelltaste oder Einfügen)" "Quit: Janus+Q (the Janus key is Caps Lock or Insert)")"
say "$(t "Ausprobieren ohne Desktop: janus --demo" "Try it without a desktop: janus --demo")"
say "$(t "Entfernen: $PREFIX/share/janus/scripts/install.sh --deinstallieren" "Remove: $PREFIX/share/janus/scripts/install.sh --deinstallieren")"
