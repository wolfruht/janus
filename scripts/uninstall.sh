#!/usr/bin/env bash
# Remove Janus again – whichever way it was installed: from the .run file or
# install.sh (/usr/local), or as a .deb/.rpm package (/usr).
# Janus wieder entfernen – egal, wie es installiert wurde.
#
# Usage / Aufruf (as a normal user, NOT with sudo / als normaler Benutzer):
#   ./scripts/uninstall.sh                  remove / entfernen
#   ./scripts/uninstall.sh -y, --yes        no questions / keine Rückfragen (--ja)
#   ./scripts/uninstall.sh -n, --dry-run    only show / nur zeigen (--trocken)
#   ./scripts/uninstall.sh -s, --settings   also delete the settings in ~/.config/janus
#                                           and voice input in ~/.local/share/janus/voice
#                                           Einstellungen und Spracheingabe auch löschen
#                                           (--einstellungen)
#   ./scripts/uninstall.sh -l, --language de|en
#
# The settings are kept unless you ask for it, so a reinstall picks them up again.
# Die Einstellungen bleiben, außer man verlangt es; eine neue Installation nimmt sie wieder.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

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

YES=0
DRY=0
SETTINGS=0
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
        -y|--yes|--ja) YES=1 ;;
        -n|--dry-run|--trocken) DRY=1 ;;
        -s|--settings|--einstellungen) SETTINGS=1 ;;
        -l|--language|--sprache) EXPECT_LANG=1 ;;
        -h|--help|--hilfe) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "$(t "Unbekannte Option: $arg (Hilfe mit --help)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
    esac
done

say() { echo "$*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }
run() { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $*"; else "$@"; fi; }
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
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

FOUND=0
[ "$DRY" = 0 ] && pkill -x janus 2>/dev/null && say "$(t "Laufendes Janus beendet." "Stopped the running Janus.")" || true

# ─────────────────────────── Paket (.deb / .rpm) ───────────────────────────

PKG=""
if command -v dpkg-query >/dev/null && dpkg-query -W -f='${Status}' janus 2>/dev/null | grep -q "install ok installed"; then
    PKG=deb
elif command -v rpm >/dev/null && rpm -q janus >/dev/null 2>&1; then
    PKG=rpm
fi
if [ -n "$PKG" ]; then
    FOUND=1
    say "$(t "Janus ist als Paket installiert." "Janus is installed as a package.")"
    if ask "$(t "Paket janus entfernen?" "Remove the package janus?")"; then
        if [ "$PKG" = deb ]; then
            run "$SUDO" apt-get remove -y janus
        elif command -v dnf >/dev/null; then
            run "$SUDO" dnf remove -y janus
        elif command -v zypper >/dev/null; then
            run "$SUDO" zypper --non-interactive remove janus
        else
            run "$SUDO" rpm -e janus
        fi
    fi
    # Nachinstallierte Wine-Brücke gehört keinem Paket.
    if [ -f /usr/lib/janus/janus-wine-bridge.exe ] && ! { [ "$PKG" = deb ] && dpkg -S /usr/lib/janus/janus-wine-bridge.exe >/dev/null 2>&1; }; then
        run "$SUDO" rm -f /usr/lib/janus/janus-wine-bridge.exe
        run "$SUDO" rmdir /usr/lib/janus 2>/dev/null || true
        say "$(t "Nachinstallierte Wine-Brücke entfernt." "Removed the separately installed Wine bridge.")"
    fi
fi

# ─────────────────────────── .run / install.sh (/usr/local) ───────────────────────────

if [ -x /usr/local/bin/janus ] || [ -d /usr/local/share/janus ]; then
    FOUND=1
    say "$(t "Janus ist in /usr/local installiert (.run-Datei oder install.sh)." \
             "Janus is installed in /usr/local (.run file or install.sh).")"
    INSTALL="$SCRIPT_DIR/install.sh"
    [ -f "$INSTALL" ] || INSTALL=/usr/local/share/janus/scripts/install.sh
    if [ ! -f "$INSTALL" ]; then
        fail "$(t "install.sh nicht gefunden." "install.sh not found.")"
    fi
    if ask "$(t "Janus aus /usr/local entfernen?" "Remove Janus from /usr/local?")"; then
        FLAGS=(--uninstall --language "$UI_LANG")
        [ "$DRY" = 1 ] && FLAGS+=(--dry-run)
        # install.sh liegt evtl. selbst in /usr/local/share/janus: vorher kopieren.
        TMP="$(mktemp -d)"
        cp -r "$(dirname "$INSTALL")" "$TMP/scripts"
        bash "$TMP/scripts/install.sh" "${FLAGS[@]}"
        rm -rf "$TMP"
    fi
fi

# ─────────────────────────── Einstellungen ───────────────────────────

CONF="${XDG_CONFIG_HOME:-$HOME/.config}/janus"
AUTOSTART="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/janus.desktop"
[ -f "$AUTOSTART" ] && run rm -f "$AUTOSTART"
# Autostart auf der Textkonsole (Block in ~/.profile) wieder entfernen.
if grep -qsF ">>> janus console autostart >>>" "$HOME/.profile" "$HOME/.bash_profile" "$HOME/.bash_login"; then
    if [ "$DRY" = 1 ]; then
        say "  $(t "würde den Konsolen-Autostart abschalten" "would switch off the console autostart")"
    else
        # Ohne console-autostart.sh (ist vielleicht schon weg): Block selbst löschen.
        for f in "$HOME/.profile" "$HOME/.bash_profile" "$HOME/.bash_login"; do
            grep -qsF ">>> janus console autostart >>>" "$f" || continue
            tmp="$(mktemp)"
            awk '$0 == "# >>> janus console autostart >>>" { skip = 1; next }
                 $0 == "# <<< janus console autostart <<<" { skip = 0; next }
                 !skip { print }' "$f" > "$tmp" && cat "$tmp" > "$f"
            rm -f "$tmp"
        done
        say "$(t "Konsolen-Autostart abgeschaltet." "Console autostart switched off.")"
    fi
fi
if [ -d "$CONF" ]; then
    if [ "$SETTINGS" = 1 ]; then
        run rm -rf "$CONF"
        say "$(t "Einstellungen gelöscht:" "Settings deleted:") $CONF"
    else
        say "$(t "Die Einstellungen bleiben in $CONF (löschen mit --settings)." \
                 "The settings stay in $CONF (delete them with --settings).")"
    fi
fi

# Spracheingabe (Vosk, Whisper, Modelle): groß, deshalb wie die Einstellungen
# nur mit --settings löschen.
VOICE="${XDG_DATA_HOME:-$HOME/.local/share}/janus/voice"
if [ -d "$VOICE" ]; then
    if [ "$SETTINGS" = 1 ]; then
        run rm -rf "$VOICE"
        say "$(t "Spracheingabe gelöscht:" "Voice input deleted:") $VOICE"
    else
        say "$(t "Vosk, Whisper und die Modelle bleiben in $VOICE (löschen mit --settings)." \
                 "Vosk, Whisper and the models stay in $VOICE (delete them with --settings).")"
    fi
fi

# Eigene Erweiterungen (installierte Programme); der Quellcode in
# ~/janus-extensions bleibt immer.
EXTS="${XDG_DATA_HOME:-$HOME/.local/share}/janus/extensions"
if [ -d "$EXTS" ]; then
    if [ "$SETTINGS" = 1 ]; then
        run rm -rf "$EXTS"
        say "$(t "Eigene Erweiterungen gelöscht:" "Own extensions deleted:") $EXTS"
    else
        say "$(t "Eigene Erweiterungen bleiben in $EXTS (löschen mit --settings)." \
                 "Own extensions stay in $EXTS (delete them with --settings).")"
    fi
fi

if [ "$FOUND" = 0 ]; then
    say "$(t "Janus ist nicht installiert." "Janus is not installed.")"
else
    say "$(t "Fertig." "Done.")"
fi
