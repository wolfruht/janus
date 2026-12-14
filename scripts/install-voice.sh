#!/usr/bin/env bash
# Spracheingabe für Janus einrichten: Vosk und/oder Whisper mit einem Modell
# nach ~/.local/share/janus/voice holen. Beides erkennt ohne Internet auf
# diesem Rechner. Danach: Janus+V spricht einen Befehl, Janus+Umschalt+V
# diktiert, Janus+Strg+V wechselt zwischen Vosk und Whisper.
# Set up voice input for Janus: download Vosk and/or Whisper with a model.
#
# Aufruf / usage (als normaler Benutzer, NICHT mit sudo / as a normal user):
#   ./scripts/install-voice.sh                    fragt, was installiert wird
#   ./scripts/install-voice.sh --vosk             nur Vosk (schnell, klein)
#   ./scripts/install-voice.sh --whisper          nur Whisper (genauer, größer)
#   ./scripts/install-voice.sh --both             beides (--beides)
#   ./scripts/install-voice.sh --large            größere, genauere Modelle (--gross)
#   ./scripts/install-voice.sh -y, --ja, --yes    keine Rückfragen / no questions
#   ./scripts/install-voice.sh -n, --trocken, --dry-run   nur zeigen / dry run
#   ./scripts/install-voice.sh -u, --deinstallieren       wieder entfernen / remove
#   ./scripts/install-voice.sh -l, --sprache de|en        Sprache / language
#
# Die Sprache der Modelle folgt der Sprache von Janus (Deutsch oder Englisch).
# Platz: Vosk etwa 60 MB, Whisper etwa 500 MB (groß: 1,9 GB bzw. 1,6 GB).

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
WANT=""        # vosk | whisper | both
LARGE=0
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
        --vosk) WANT=vosk ;;
        --whisper) WANT=whisper ;;
        --both|--beides) WANT=both ;;
        --large|--gross|--groß) LARGE=1 ;;
        -y|--ja|--yes) YES=1 ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -u|--deinstallieren|--uninstall) UNINSTALL=1 ;;
        -l|--sprache|--language) EXPECT_LANG=1 ;;
        -h|--hilfe|--help)
            if [ "$UI_LANG" = en ]; then
                cat <<'HELP'
Set up voice input for Janus: downloads Vosk and/or Whisper with a model to
~/.local/share/janus/voice. Both recognize offline on this computer.
Afterwards: Janus+V speaks a command, Janus+Shift+V dictates,
Janus+Ctrl+V switches between Vosk and Whisper.

Usage (as a normal user, NOT with sudo):
  install-voice.sh                  asks what to install
  install-voice.sh --vosk           only Vosk (fast, small)
  install-voice.sh --whisper        only Whisper (more accurate, larger)
  install-voice.sh --both           both
  install-voice.sh --large          larger, more accurate models
  install-voice.sh -y, --yes        no questions
  install-voice.sh -n, --dry-run    only show what would happen
  install-voice.sh -u, --uninstall  remove it again
  install-voice.sh -l, --language de|en

The language of the models follows the language of Janus (German or English).
Space: Vosk about 60 MB, Whisper about 500 MB (large: 1.9 GB and 1.6 GB).
HELP
            else
                sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
            fi
            exit 0 ;;
        -*) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
        *) echo "$(t "Unbekannte Angabe: $arg" "Unknown argument: $arg")"; exit 2 ;;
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

VOICE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/janus/voice"

# Sprache der Modelle: die Spracheingabe-Sprache aus settings.ini, sonst die von Janus.
MODEL_LANG="$(sed -n -E 's/^[[:space:]]*(sprache|language)[[:space:]]*=[[:space:]]*([a-z][a-z])[[:space:]]*$/\2/Ip' \
    "${XDG_CONFIG_HOME:-$HOME/.config}/janus/settings.ini" 2>/dev/null \
    | sed -n '$p' || true)"
# (Die letzte "sprache/language = xx"-Zeile steht im Abschnitt Spracheingabe.)
case "${MODEL_LANG,,}" in de|en) MODEL_LANG="${MODEL_LANG,,}" ;; *) MODEL_LANG="$UI_LANG" ;; esac

# ─────────────────────────── Bezugsquellen ───────────────────────────
# Vosk: https://alphacephei.com/vosk (Apache 2.0), Bibliothek von GitHub.
VOSK_VERSION=0.3.45
case "$(uname -m)" in
    x86_64) VOSK_ARCH=x86_64 ;;
    aarch64|arm64) VOSK_ARCH=aarch64 ;;
    *) VOSK_ARCH="" ;;
esac
VOSK_LIB_URL="https://github.com/alphacep/vosk-api/releases/download/v$VOSK_VERSION/vosk-linux-$VOSK_ARCH-$VOSK_VERSION.zip"
if [ "$MODEL_LANG" = de ]; then
    if [ "$LARGE" = 1 ]; then VOSK_MODEL=vosk-model-de-0.21; else VOSK_MODEL=vosk-model-small-de-0.15; fi
else
    if [ "$LARGE" = 1 ]; then VOSK_MODEL=vosk-model-en-us-0.22; else VOSK_MODEL=vosk-model-small-en-us-0.15; fi
fi
VOSK_MODEL_URL="https://alphacephei.com/vosk/models/$VOSK_MODEL.zip"
# Whisper: https://github.com/ggml-org/whisper.cpp (MIT), Modelle von Hugging Face.
WHISPER_GIT="https://github.com/ggml-org/whisper.cpp"
if [ "$LARGE" = 1 ]; then WHISPER_MODEL=ggml-large-v3-turbo.bin; else WHISPER_MODEL=ggml-small.bin; fi
WHISPER_MODEL_URL="https://huggingface.co/ggerganov/whisper.cpp/resolve/main/$WHISPER_MODEL"

# ─────────────────────────── Entfernen ───────────────────────────

if [ "$UNINSTALL" = 1 ]; then
    say "$(t "Spracheingabe wird entfernt: $VOICE_DIR" "Removing voice input: $VOICE_DIR")"
    if [ ! -d "$VOICE_DIR" ]; then
        say "$(t "Nichts zu tun, der Ordner ist nicht da." "Nothing to do, the folder is not there.")"
        exit 0
    fi
    ask "$(t "Ordner mit allen Modellen löschen?" "Delete the folder with all models?")" || exit 0
    run rm -rf "$VOICE_DIR"
    say "$(t "Fertig." "Done.")"
    exit 0
fi

# ─────────────────────────── Auswahl ───────────────────────────

say "$(t "Spracheingabe für Janus einrichten" "Set up voice input for Janus")"
say "$(t "Sprache der Modelle: Deutsch" "Language of the models: English")$( [ "$MODEL_LANG" = de ] && [ "$UI_LANG" = en ] && echo " (German)"; [ "$MODEL_LANG" = en ] && [ "$UI_LANG" = de ] && echo " (Englisch)" || true)"
say "$(t "Ziel:" "Target:") $VOICE_DIR"

if [ -z "$WANT" ]; then
    if [ "$YES" = 1 ]; then
        WANT=both
    else
        echo
        say "$(t "Was soll installiert werden?" "What should be installed?")"
        say "  1) $(t "Vosk: schnell und klein, etwa 60 MB" "Vosk: fast and small, about 60 MB")"
        say "  2) $(t "Whisper: genauer, etwa 500 MB, wird hier gebaut (einige Minuten)" "Whisper: more accurate, about 500 MB, built here (a few minutes)")"
        say "  3) $(t "beides, umschaltbar mit Janus+Strg+V" "both, switchable with Janus+Ctrl+V")"
        answer=""
        read -r -p "$(t "Auswahl [3]:" "Choice [3]:") " answer || answer=""
        case "$answer" in 1) WANT=vosk ;; 2) WANT=whisper ;; *) WANT=both ;; esac
    fi
fi

# ─────────────────────────── Werkzeuge ───────────────────────────

need_packages=""
has_recorder=0
for r in parec pw-record arecord; do command -v "$r" >/dev/null 2>&1 && has_recorder=1; done
missing_tools=""
for tool in curl unzip; do command -v "$tool" >/dev/null 2>&1 || missing_tools="$missing_tools $tool"; done
if [ "$has_recorder" = 0 ] || [ -n "$missing_tools" ]; then
    need_packages="$(voice_packages "$PM")"
fi
if [ "$WANT" != vosk ]; then
    for tool in git cmake make g++; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            need_packages="$need_packages $(whisper_build_packages "$PM")"
            break
        fi
    done
fi
if [ -n "${need_packages// /}" ]; then
    step "$(t "Fehlende Pakete installieren" "Install missing packages")"
    say "  $need_packages"
    if [ "$PM" = none ]; then
        fail "$(t "Kein bekannter Paketmanager. Bitte von Hand installieren:" "No known package manager. Please install by hand:") $need_packages"
    fi
    if ask "$(t "Jetzt installieren (fragt nach dem Passwort)?" "Install now (asks for the password)?")"; then
        pm_refresh "$PM"
        pm_install "$PM" "$need_packages"
    else
        fail "$(t "Ohne diese Pakete geht es nicht weiter." "Cannot continue without these packages.")"
    fi
fi

download() {
    # download URL DATEI
    if [ "$DRY" = 1 ]; then
        echo "  $(t "würde herunterladen" "would download"): $1"
        return 0
    fi
    curl -fL --retry 3 --progress-bar -o "$2" "$1"
}

run mkdir -p "$VOICE_DIR"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# ─────────────────────────── Vosk ───────────────────────────

if [ "$WANT" = vosk ] || [ "$WANT" = both ]; then
    step "$(t "Vosk-Bibliothek" "Vosk library") $VOSK_VERSION"
    if [ -z "$VOSK_ARCH" ]; then
        fail "$(t "Vosk gibt es nicht für diesen Prozessor:" "Vosk is not available for this processor:") $(uname -m)"
    fi
    if [ -f "$VOICE_DIR/libvosk.so" ]; then
        say "$(t "Schon da." "Already there.")"
    else
        download "$VOSK_LIB_URL" "$TMP/vosk.zip"
        run unzip -q -o "$TMP/vosk.zip" -d "$TMP/vosk"
        if [ "$DRY" = 1 ]; then
            echo "  $(t "würde kopieren" "would copy"): libvosk.so → $VOICE_DIR"
        else
            lib="$(find "$TMP/vosk" -name libvosk.so | head -n 1)"
            [ -n "$lib" ] || fail "libvosk.so $(t "nicht in der Zip-Datei" "not in the zip file")"
            install -m 0644 "$lib" "$VOICE_DIR/libvosk.so"
        fi
    fi

    step "$(t "Vosk-Modell" "Vosk model") $VOSK_MODEL"
    if [ -d "$VOICE_DIR/$VOSK_MODEL" ]; then
        say "$(t "Schon da." "Already there.")"
    else
        download "$VOSK_MODEL_URL" "$TMP/model.zip"
        run unzip -q -o "$TMP/model.zip" -d "$VOICE_DIR"
    fi
fi

# ─────────────────────────── Whisper ───────────────────────────

if [ "$WANT" = whisper ] || [ "$WANT" = both ]; then
    step "$(t "Whisper bauen (whisper.cpp)" "Build Whisper (whisper.cpp)")"
    SRC="$VOICE_DIR/whisper.cpp"
    if [ -x "$SRC/build/bin/whisper-cli" ]; then
        say "$(t "Schon gebaut." "Already built.")"
    else
        if [ -d "$SRC/.git" ]; then
            run git -C "$SRC" pull --ff-only
        else
            run git clone --depth 1 "$WHISPER_GIT" "$SRC"
        fi
        say "$(t "Das dauert einige Minuten …" "This takes a few minutes …")"
        run cmake -S "$SRC" -B "$SRC/build" -DCMAKE_BUILD_TYPE=Release -DWHISPER_BUILD_TESTS=OFF
        run cmake --build "$SRC/build" --config Release -j "$(nproc 2>/dev/null || echo 2)" --target whisper-cli
        if [ "$DRY" = 0 ] && [ ! -x "$SRC/build/bin/whisper-cli" ]; then
            fail "$(t "whisper-cli wurde nicht gebaut." "whisper-cli was not built.")"
        fi
    fi

    step "$(t "Whisper-Modell" "Whisper model") $WHISPER_MODEL"
    if [ -f "$VOICE_DIR/$WHISPER_MODEL" ]; then
        say "$(t "Schon da." "Already there.")"
    else
        download "$WHISPER_MODEL_URL" "$TMP/$WHISPER_MODEL"
        run mv "$TMP/$WHISPER_MODEL" "$VOICE_DIR/$WHISPER_MODEL"
    fi
fi

# ─────────────────────────── Ergebnis ───────────────────────────

step "$(t "Prüfen" "Check")"
if command -v janus >/dev/null 2>&1 && [ "$DRY" = 0 ]; then
    janus --voice-status || true
fi
echo
say "$(t "Fertig. Janus muss nicht neu starten." "Done. Janus does not need a restart.")"
say "$(t "Janus plus V: Sprachbefehl, zum Beispiel „Wie spät ist es?“." "Janus plus V: voice command, for example \"What time is it?\".")"
say "$(t "Janus plus Umschalt plus V: diktieren. Janus plus Strg plus V: zwischen Vosk und Whisper wechseln." "Janus plus Shift plus V: dictate. Janus plus Control plus V: switch between Vosk and Whisper.")"
