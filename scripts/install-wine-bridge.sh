#!/usr/bin/env bash
# Wine-Brücke für Janus nachinstallieren – zum Beispiel, wenn Janus aus der
# .deb- oder .rpm-Datei ohne Wine-Brücke kommt. Die Brücke liest
# Windows-Programme in Wine aus und meldet sie an Janus.
# Install the Wine bridge for Janus afterwards, e.g. when Janus came from a
# .deb or .rpm without it.
#
# Ohne Angabe holt das Skript zuerst die fertige Brücke passend zur
# installierten Janus-Version: aus dem Download-Ordner (janus-wine-bridge…
# .deb/.rpm/.exe) oder aus dem GitHub-Release (mit Prüfsumme). Nur wenn das
# nicht geht, baut es die Brücke aus dem Quellcode.
#
# Aufruf / usage (als normaler Benutzer, NICHT mit sudo / as a normal user):
#   ./scripts/install-wine-bridge.sh                 fertige Brücke holen, sonst bauen
#   ./scripts/install-wine-bridge.sh -b, --bauen     gleich aus dem Quellcode bauen
#   ./scripts/install-wine-bridge.sh ORDNER          aus einem Quellcode-Ordner bauen
#   ./scripts/install-wine-bridge.sh janus.zip       aus der Zip mit dem Quellcode bauen
#   ./scripts/install-wine-bridge.sh datei.exe       fertige janus-wine-bridge.exe nehmen
#   ./scripts/install-wine-bridge.sh paket.deb       Paket janus-wine-bridge installieren (.deb/.rpm)
#   ./scripts/install-wine-bridge.sh -y, --ja, --yes        keine Rückfragen / no questions
#   ./scripts/install-wine-bridge.sh -n, --trocken, --dry-run   nur zeigen / dry run
#   ./scripts/install-wine-bridge.sh -u, --deinstallieren   wieder entfernen / remove
#   ./scripts/install-wine-bridge.sh -l, --sprache de|en    Sprache / language
#
# Zum Bauen braucht es rustup und mingw; fehlt etwas, bietet das Skript an,
# es zu installieren. Janus muss danach nicht neu starten: Beim nächsten
# Wine-Programm findet er die Brücke von selbst.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

# ─────────────────────────── Sprache ───────────────────────────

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
UI_LANG="${JANUS_SPRACHE:-$(janus_language)}"
if [ -z "$UI_LANG" ]; then
    case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
fi
case "$UI_LANG" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

# ─────────────────────────── Optionen ───────────────────────────

YES=0
DRY=0
UNINSTALL=0
BUILD_ONLY=0
SOURCE=""
EXPECT_LANG=0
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
        EXPECT_LANG=0
        continue
    fi
    case "$arg" in
        -y|--ja|--yes) YES=1 ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -u|--deinstallieren|--uninstall) UNINSTALL=1 ;;
        -b|--bauen|--build) BUILD_ONLY=1 ;;
        -l|--sprache|--language) EXPECT_LANG=1 ;;
        -h|--hilfe|--help)
            if [ "$UI_LANG" = en ]; then
                cat <<'HELP'
Install the Wine bridge for Janus afterwards, e.g. when Janus came from a
.deb or .rpm without it. The bridge reads Windows programs in Wine.

Without arguments the script first fetches the ready bridge for the
installed Janus version: from the Downloads folder (janus-wine-bridge…
.deb/.rpm/.exe) or from the GitHub release (with checksum). Only if that
does not work does it build the bridge from the source code.

Usage (as a normal user, NOT with sudo):
  install-wine-bridge.sh                   fetch the ready bridge, else build it
  install-wine-bridge.sh -b, --build       build from the source code right away
  install-wine-bridge.sh FOLDER            build from a source folder
  install-wine-bridge.sh janus.zip         build from the source zip
  install-wine-bridge.sh file.exe          use a ready janus-wine-bridge.exe
  install-wine-bridge.sh package.deb       install the janus-wine-bridge package (.deb/.rpm)
  install-wine-bridge.sh -y, --yes         no questions
  install-wine-bridge.sh -n, --dry-run     only show what would happen
  install-wine-bridge.sh -u, --uninstall   remove it again
  install-wine-bridge.sh -l, --language de|en

Building needs rustup and mingw; if something is missing, the script offers
to install it. Janus does not need a restart.
HELP
            else
                sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'
            fi
            exit 0 ;;
        -*) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
        *) SOURCE="$arg" ;;
    esac
done

say()  { echo "$*"; }
STEP=0
step() { STEP=$((STEP + 1)); echo; echo "$(t Schritt Step) $STEP: $*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }
run()  { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $*"; else "$@"; fi; }
ask() {
    [ "$YES" = 1 ] && return 0
    local answer=""
    read -r -p "$1 $(t "[J/n]" "[Y/n]") " answer || answer=""
    case "${answer,,}" in ""|j|ja|y|yes) return 0 ;; *) return 1 ;; esac
}

if [ -n "${SUDO_USER:-}" ] || { [ "$(id -u)" = 0 ] && [ "$DRY" = 0 ]; }; then
    fail "$(t "Bitte als normaler Benutzer starten, ohne sudo. Das Skript fragt selbst nach dem Passwort." \
              "Please run as a normal user, without sudo. The script asks for the password itself.")"
fi
SUDO=sudo
command -v sudo >/dev/null 2>&1 || { command -v doas >/dev/null 2>&1 && SUDO=doas; }
root() { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $SUDO $*"; else "$SUDO" "$@"; fi; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=package-manager.sh
source "$SCRIPT_DIR/package-manager.sh"
PM="${JANUS_PAKETVERWALTUNG:-$(detect_pm)}"

# Wohin? Neben die vorhandene Janus-Installation: /usr (Paket) oder /usr/local (.run).
JANUS_BIN="$(command -v janus || true)"
case "$JANUS_BIN" in
    /usr/local/bin/janus) TARGET_DIR=/usr/local/lib/janus ;;
    /usr/bin/janus) TARGET_DIR=/usr/lib/janus ;;
    "") TARGET_DIR=/usr/lib/janus ;;
    *) TARGET_DIR="$(dirname "$(dirname "$JANUS_BIN")")/lib/janus" ;;
esac
TARGET="$TARGET_DIR/janus-wine-bridge.exe"

# ─────────────────────────── Entfernen ───────────────────────────

if [ "$UNINSTALL" = 1 ]; then
    say "$(t "Wine-Brücke wird entfernt." "Removing the Wine bridge.")"
    for f in /usr/local/lib/janus/janus-wine-bridge.exe /usr/lib/janus/janus-wine-bridge.exe; do
        if [ -f "$f" ]; then
            # Gehört die Datei einem Paket, lieber das Paket entfernen.
            if command -v dpkg >/dev/null && dpkg -S "$f" >/dev/null 2>&1; then
                OWNER="$(dpkg -S "$f" 2>/dev/null | cut -d: -f1 | head -n 1)"
                if [ "$OWNER" = janus-wine-bridge ]; then
                    say "$(t "Paket janus-wine-bridge wird entfernt." "Removing the package janus-wine-bridge.")"
                    root apt-get remove -y janus-wine-bridge 2>/dev/null || root dpkg -r janus-wine-bridge
                else
                    say "$(t "$f gehört zum Paket $OWNER; bitte mit der Paketverwaltung entfernen." \
                             "$f belongs to the package $OWNER; please remove it with the package manager.")"
                fi
                continue
            fi
            if command -v rpm >/dev/null && rpm -qf "$f" >/dev/null 2>&1; then
                OWNER="$(rpm -qf --qf '%{NAME}' "$f")"
                say "$(t "$f gehört zum Paket $OWNER; bitte mit der Paketverwaltung entfernen (z. B. sudo dnf remove $OWNER)." \
                         "$f belongs to the package $OWNER; please remove it with the package manager (e.g. sudo dnf remove $OWNER).")"
                continue
            fi
            root rm -f "$f"
            say "$(t "Entfernt:" "Removed:") $f"
        fi
    done
    exit 0
fi

say "$(t "Wine-Brücke für Janus installieren." "Installing the Wine bridge for Janus.")"
[ -n "$JANUS_BIN" ] || say "$(t "Hinweis: Janus selbst ist noch nicht installiert; die Brücke kommt trotzdem nach $TARGET_DIR." \
                                "Note: Janus itself is not installed yet; the bridge still goes to $TARGET_DIR.")"
[ "$DRY" = 1 ] && say "$(t "Trockenlauf: Es wird nichts verändert." "Dry run: nothing will be changed.")"

# ─────────────────────────── Fertige .exe ───────────────────────────

EXE=""
if [ -n "$SOURCE" ] && [[ "${SOURCE,,}" == *.exe ]]; then
    [ -f "$SOURCE" ] || fail "$(t "Datei $SOURCE nicht gefunden." "File $SOURCE not found.")"
    # Ein Windows-Programm beginnt mit "MZ".
    [ "$(head -c 2 "$SOURCE")" = "MZ" ] || fail "$(t "$SOURCE ist kein Windows-Programm." "$SOURCE is not a Windows program.")"
    EXE="$SOURCE"
fi

# ─────────────────────────── Fertiges Paket ───────────────────────────

# Paket janus-wine-bridge (.deb/.rpm) mit der Paketverwaltung installieren.
install_package() {
    local file
    file="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
    step "$(t "Paket installieren:" "Install the package:") $(basename "$file")"
    case "${file,,}" in
        *.deb)
            if command -v apt-get >/dev/null; then root apt-get install -y "$file"
            else root dpkg -i "$file"; fi ;;
        *.rpm)
            if command -v dnf >/dev/null; then root dnf install -y "$file"
            elif command -v zypper >/dev/null; then root zypper --non-interactive install "$file"
            else root rpm -U "$file"; fi ;;
    esac
    echo
    say "$(t "Fertig. Die Wine-Brücke ist installiert; Janus findet sie ohne Neustart." \
             "Done. The Wine bridge is installed; Janus finds it without a restart.")"
    exit 0
}

if [ -n "$SOURCE" ] && [[ "${SOURCE,,}" == *.deb || "${SOURCE,,}" == *.rpm ]]; then
    [ -f "$SOURCE" ] || fail "$(t "Datei $SOURCE nicht gefunden." "File $SOURCE not found.")"
    install_package "$SOURCE"
fi

# ─────────────────── Fertige Brücke holen (Downloads, GitHub) ───────────────────

if [ -z "$EXE" ] && [ -z "$SOURCE" ] && [ "$BUILD_ONLY" = 0 ]; then
    JVER="$(janus --version 2>/dev/null | awk '{print $2}' || true)"
    if [ -n "$JVER" ]; then
        step "$(t "Fertige Wine-Brücke $JVER suchen" "Look for the ready Wine bridge $JVER")"
        # 1. Download-Ordner
        DL="$(xdg-user-dir DOWNLOAD 2>/dev/null || true)"
        [ -d "$DL" ] || DL="$HOME/Downloads"
        PV="${JVER/-/\~}"
        for f in "$DL/janus-wine-bridge_${PV}_amd64.deb" "$DL/janus-wine-bridge_${JVER/-/.}_amd64.deb" \
                 "$DL/janus-wine-bridge-${PV}-1.x86_64.rpm" "$DL/janus-wine-bridge-${JVER/-/.}-1.x86_64.rpm" \
                 "$DL/janus-wine-bridge-$JVER.exe"; do
            [ -f "$f" ] || continue
            say "$(t "Gefunden:" "Found:") $f"
            case "$f" in
                *.deb) command -v dpkg >/dev/null && install_package "$f" ;;
                *.rpm) command -v rpm >/dev/null && ! command -v dpkg >/dev/null && install_package "$f" ;;
                *.exe) [ "$(head -c 2 "$f")" = "MZ" ] && EXE="$f" && break ;;
            esac
        done
        # 2. GitHub-Release (Repository wie beim Updater; „keins“ = nicht ins Internet)
        if [ -z "$EXE" ] && command -v curl >/dev/null; then
            CFG="${XDG_CONFIG_HOME:-$HOME/.config}/janus/settings.ini"
            [ -f "$CFG" ] || CFG="${XDG_CONFIG_HOME:-$HOME/.config}/janus/einstellungen.ini"
            REPO="$(sed -n -E 's/^[[:space:]]*(repository|repositorium)[[:space:]]*=[[:space:]]*([^[:space:];#]*).*/\2/p' "$CFG" 2>/dev/null | head -n 1 || true)"
            REPO="${REPO#https://github.com/}"
            case "${REPO,,}" in none|keins|kein|-) REPO="" ;; "") REPO="wolfruht/janus" ;; esac
            if [ -n "$REPO" ] && [[ "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]]; then
                BASE="https://github.com/$REPO/releases/download/v$JVER"
                NAME="janus-wine-bridge-$JVER.exe"
                say "$(t "Von GitHub holen:" "Fetch from GitHub:") $BASE/$NAME"
                if [ "$DRY" = 1 ]; then
                    say "  $(t "würde herunterladen und die Prüfsumme prüfen" "would download and check the checksum")"
                else
                    DLTMP="$(mktemp -d)"
                    if curl -fsSL --max-time 120 -o "$DLTMP/$NAME" "$BASE/$NAME" \
                        && curl -fsSL --max-time 30 -o "$DLTMP/SHA256SUMS" "$BASE/SHA256SUMS"; then
                        WANT="$(awk -v n="$NAME" '$2 == n || $2 == "*" n {print $1}' "$DLTMP/SHA256SUMS" | head -n 1)"
                        HAVE="$(sha256sum "$DLTMP/$NAME" | cut -d' ' -f1)"
                        if [ -n "$WANT" ] && [ "$WANT" = "$HAVE" ] && [ "$(head -c 2 "$DLTMP/$NAME")" = "MZ" ]; then
                            say "$(t "Prüfsumme stimmt." "Checksum matches.")"
                            EXE="$DLTMP/$NAME"
                        else
                            say "$(t "Prüfsumme stimmt nicht – die Datei wird nicht benutzt." "Checksum does not match – the file is not used.")"
                        fi
                    else
                        say "$(t "Im GitHub-Release gibt es keine fertige Brücke für $JVER." "The GitHub release has no ready bridge for $JVER.")"
                    fi
                fi
            fi
        fi
        [ -n "$EXE" ] || say "$(t "Keine fertige Brücke gefunden – sie wird aus dem Quellcode gebaut." \
                                  "No ready bridge found – it is built from the source code.")"
    fi
fi

# ─────────────────────────── Quellcode finden ───────────────────────────

if [ -z "$EXE" ]; then
    step "$(t "Quellcode finden" "Find the source code")"
    TMP=""
    cleanup() { [ -n "$TMP" ] && rm -rf "$TMP"; }
    trap cleanup EXIT
    PROJECT=""
    if [ -n "$SOURCE" ] && [[ "${SOURCE,,}" == *.zip ]]; then
        [ -f "$SOURCE" ] || fail "$(t "Datei $SOURCE nicht gefunden." "File $SOURCE not found.")"
        command -v unzip >/dev/null || fail "$(t "unzip fehlt: bitte das Paket unzip installieren" "unzip is missing: please install the package unzip")"
        TMP="$(mktemp -d)"
        unzip -q "$SOURCE" -d "$TMP"
        FOUND="$(find "$TMP" -maxdepth 5 -path '*/bridge/janus-wine-bridge/Cargo.toml' | head -n 1)"
        # …/janus/bridge/janus-wine-bridge/Cargo.toml → …/janus
        [ -n "$FOUND" ] && PROJECT="$(dirname "$(dirname "$(dirname "$FOUND")")")"
    elif [ -n "$SOURCE" ]; then
        PROJECT="$SOURCE"
    else
        # Projektordner, oder der Quellcode, der im Paket mitkommt.
        for d in "$SCRIPT_DIR/.." "$SCRIPT_DIR/../source" "$HOME/rust-screenreader/janus" "$HOME/janus" \
                 /usr/share/janus/source /usr/local/share/janus/source; do
            if [ -f "$d/bridge/janus-wine-bridge/Cargo.toml" ]; then
                PROJECT="$d"
                break
            fi
        done
    fi
    if { [ -z "$PROJECT" ] || [ ! -f "$PROJECT/bridge/janus-wine-bridge/Cargo.toml" ]; } \
        && [ "$YES" = 0 ] && [ -t 0 ]; then
        # Aus dem Startmenü (Paket ohne Quellcode): nach der Zip fragen.
        say "$(t "Kein Quellcode gefunden. Wo liegt die janus.zip (oder der Projektordner)?" \
                 "No source code found. Where is janus.zip (or the project folder)?")"
        ANSWER=""
        read -r -e -p "$(t "Pfad, zum Beispiel ~/Downloads/janus.zip: " "Path, for example ~/Downloads/janus.zip: ")" ANSWER || ANSWER=""
        ANSWER="${ANSWER/#\~/$HOME}"
        if [[ "${ANSWER,,}" == *.zip ]] && [ -f "$ANSWER" ]; then
            command -v unzip >/dev/null || fail "$(t "unzip fehlt: bitte das Paket unzip installieren" "unzip is missing: please install the package unzip")"
            TMP="$(mktemp -d)"
            unzip -q "$ANSWER" -d "$TMP"
            FOUND="$(find "$TMP" -maxdepth 5 -path '*/bridge/janus-wine-bridge/Cargo.toml' | head -n 1)"
            [ -n "$FOUND" ] && PROJECT="$(dirname "$(dirname "$(dirname "$FOUND")")")"
        elif [ -n "$ANSWER" ]; then
            PROJECT="$ANSWER"
        fi
    fi
    if [ -z "$PROJECT" ] || [ ! -f "$PROJECT/bridge/janus-wine-bridge/Cargo.toml" ]; then
        fail "$(t "Kein Quellcode gefunden. Bitte den Ordner oder die janus.zip angeben, zum Beispiel:
  $0 ~/Downloads/janus.zip
oder eine fertige janus-wine-bridge.exe (etwa aus dem GitHub-Release)." \
"No source code found. Please give the folder or janus.zip, for example:
  $0 ~/Downloads/janus.zip
or a ready janus-wine-bridge.exe (e.g. from the GitHub release).")"
    fi
    PROJECT="$(cd "$PROJECT" && pwd)"
    say "$(t "Quellcode:" "Source code:") $PROJECT"

    # ─────────────────────────── Werkzeuge ───────────────────────────

    step "$(t "Werkzeuge prüfen (rustup, Windows-Ziel, mingw)" "Check tools (rustup, Windows target, mingw)")"
    [ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
    if ! command -v x86_64-w64-mingw32-gcc >/dev/null; then
        say "$(t "mingw (der Windows-Compiler) fehlt." "mingw (the Windows compiler) is missing.")"
        [ "$PM" = none ] && fail "$(t "Keine Paketverwaltung gefunden; bitte mingw-w64 von Hand installieren." \
                                      "No package manager found; please install mingw-w64 by hand.")"
        MINGW="$(build_packages "$PM" | tr ' ' '\n' | grep -i mingw | xargs)"
        [ -n "$MINGW" ] || fail "$(t "Für diese Distribution kenne ich das mingw-Paket nicht." "I do not know the mingw package for this distribution.")"
        ask "$(t "mingw jetzt installieren ($MINGW)?" "Install mingw now ($MINGW)?")" || fail "$(t "Ohne mingw lässt sich die Brücke nicht bauen." "The bridge cannot be built without mingw.")"
        pm_refresh "$PM" || true
        # shellcheck disable=SC2086
        pm_install "$PM" "$MINGW"
    fi
    if ! command -v rustup >/dev/null; then
        say "$(t "rustup fehlt. Rust aus den Paketen der Distribution kann kein Windows-Ziel bauen." \
                 "rustup is missing. Rust from distribution packages cannot build the Windows target.")"
        ask "$(t "rustup jetzt von https://sh.rustup.rs installieren?" "Install rustup from https://sh.rustup.rs now?")" \
            || fail "$(t "Ohne rustup lässt sich die Brücke nicht bauen." "The bridge cannot be built without rustup.")"
        command -v curl >/dev/null || fail "$(t "curl fehlt." "curl is missing.")"
        if [ "$DRY" = 1 ]; then
            say "  $(t "würde rustup installieren" "would install rustup")"
        else
            curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
            source "$HOME/.cargo/env"
        fi
    fi
    run rustup target add x86_64-pc-windows-gnu

    # ─────────────────────────── Bauen ───────────────────────────

    step "$(t "Wine-Brücke bauen" "Build the Wine bridge")"
    if [ "$DRY" = 1 ]; then
        if [ ! -w "$PROJECT" ]; then
            PROJECT="${XDG_CACHE_HOME:-$HOME/.cache}/janus/bridge-source"
            say "  $(t "würde den Quellcode kopieren nach" "would copy the source code to") $PROJECT"
        fi
        say "  $(t "würde ausführen" "would run"): cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge"
        EXE="$PROJECT/target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
    else
        if [ ! -w "$PROJECT" ]; then
            # Quellcode aus dem Paket (/usr/share, schreibgeschützt): in einen
            # eigenen Ordner kopieren und dort bauen.
            BUILD="${XDG_CACHE_HOME:-$HOME/.cache}/janus/bridge-source"
            rm -rf "$BUILD"
            mkdir -p "$BUILD"
            cp -r "$PROJECT/." "$BUILD/"
            PROJECT="$BUILD"
        fi
        (cd "$PROJECT" && cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge) \
            || fail "$(t "Die Wine-Brücke ließ sich nicht bauen (Meldungen siehe oben)." "The Wine bridge could not be built (see the messages above).")"
        EXE="$PROJECT/target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
        [ -f "$EXE" ] || fail "$(t "$EXE fehlt nach dem Bauen." "$EXE is missing after building.")"
    fi
fi

# ─────────────────────────── Installieren ───────────────────────────

step "$(t "Wine-Brücke nach $TARGET_DIR kopieren" "Copy the Wine bridge to $TARGET_DIR")"
root mkdir -p "$TARGET_DIR"
root install -m 644 "$EXE" "$TARGET"
# Startmenü-Eintrag "Janus Wine-Brücke" (Einstellungen und Neu-Bauen), falls er fehlt.
APPS="$(dirname "$(dirname "$TARGET_DIR")")/share/applications"
if [ ! -f "$APPS/janus-wine-bridge.desktop" ]; then
    if [ "$DRY" = 1 ]; then
        say "  $(t "würde $APPS/janus-wine-bridge.desktop anlegen" "would create $APPS/janus-wine-bridge.desktop")"
    else
        "$SUDO" mkdir -p "$APPS"
        printf '%s\n' '[Desktop Entry]
Type=Application
Name=Janus Wine-Brücke
Name[en]=Janus Wine bridge
Comment=Wine-Brücke einstellen und installieren (Windows-Programme in Wine lesen)
Comment[en]=Set up and install the Wine bridge (read Windows programs in Wine)
Exec=janus-settings --wine
Terminal=false
Categories=Accessibility;Settings;
Keywords=Screenreader;Wine;Windows;Brücke;Bridge;' | "$SUDO" tee "$APPS/janus-wine-bridge.desktop" > /dev/null
        say "$(t "Neu im Startmenü: Janus Wine-Brücke." "New in the start menu: Janus Wine bridge.")"
    fi
fi
command -v wine >/dev/null || say "$(t "Hinweis: Wine ist nicht installiert. Für Windows-Programme das Paket wine installieren." \
                                      "Note: Wine is not installed. For Windows programs, install the package wine.")"
echo
say "$(t "Fertig. Die Wine-Brücke liegt in $TARGET." "Done. The Wine bridge is in $TARGET.")"
say "$(t "Janus muss nicht neu starten: Beim nächsten Windows-Programm in Wine findet er sie von selbst." \
         "Janus does not need a restart: it finds the bridge by itself with the next Windows program in Wine.")"
say "$(t "Entfernen: $0 --deinstallieren" "Remove: $0 --uninstall")"
