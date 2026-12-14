#!/usr/bin/env bash
# Janus nach der Anmeldung auf der Textkonsole (Strg+Alt+F3 usw., Rechner
# ohne Desktop) von selbst starten – oder das wieder abschalten.
# Start Janus by itself after logging in on the text console – or stop that.
#
# Aufruf / usage (als normaler Benutzer, ohne sudo / as a normal user):
#   ./scripts/console-autostart.sh on       einschalten (auch: ein, einschalten)
#   ./scripts/console-autostart.sh off      ausschalten (auch: aus, ausschalten)
#   ./scripts/console-autostart.sh status
#   ... -n, --dry-run, --trocken            nur zeigen / dry run
#
# Es schreibt einen kleinen, markierten Block in ~/.profile (und in
# ~/.bash_profile, falls es die gibt). Janus startet nur auf einer echten
# Konsole (/dev/tty1 bis tty63), nicht im Desktop und nicht über SSH, und
# beendet sich, wenn du dich abmeldest. Die Anmeldeaufforderung selbst
# ("login:") liest Janus damit noch nicht vor – davor hilft BRLTTY.

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

case "${JANUS_SPRACHE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

DRY=0
ACTION=""
for arg in "$@"; do
    case "$arg" in
        on|ein|einschalten) ACTION=on ;;
        off|aus|ausschalten) ACTION=off ;;
        status) ACTION=status ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -l=*|--language=*|--sprache=*) case "${arg#*=}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac ;;
        -h|--hilfe|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "$(t "Unbekannt: $arg (Hilfe mit --hilfe)" "Unknown: $arg (help with --help)")"; exit 2 ;;
    esac
done
[ -n "$ACTION" ] || { sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

BEGIN_MARK="# >>> janus console autostart >>>"
END_MARK="# <<< janus console autostart <<<"
# Läuft in der Anmelde-Shell. --while-pid $$: Janus endet mit der Shell,
# also beim Abmelden – danach hält niemand mehr die Tastatur fest.
read -r -d '' BLOCK <<'EOF' || true
# >>> janus console autostart >>>
# Janus-Screenreader auf der Textkonsole (scripts/console-autostart.sh off schaltet es ab)
case "$(tty 2>/dev/null)" in
    /dev/tty[0-9]*)
        if [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] && command -v janus >/dev/null 2>&1 \
            && ! pgrep -u "$(id -u)" -x janus >/dev/null 2>&1; then
            (setsid janus --backend console --while-pid $$ </dev/null >/dev/null 2>&1 &)
        fi
        ;;
esac
# <<< janus console autostart <<<
EOF

files=("$HOME/.profile")
[ -f "$HOME/.bash_profile" ] && files+=("$HOME/.bash_profile")
[ -f "$HOME/.bash_login" ] && files+=("$HOME/.bash_login")

has_block() { [ -f "$1" ] && grep -qF "$BEGIN_MARK" "$1"; }

remove_block() {
    local f="$1"
    has_block "$f" || return 0
    if [ "$DRY" = 1 ]; then
        echo "  $(t "würde den Janus-Block entfernen aus" "would remove the Janus block from") $f"
        return 0
    fi
    local tmp
    tmp="$(mktemp)"
    awk -v b="$BEGIN_MARK" -v e="$END_MARK" '
        $0 == b { skip = 1; next }
        $0 == e { skip = 0; next }
        !skip { print }' "$f" > "$tmp"
    cat "$tmp" > "$f"
    rm -f "$tmp"
}

case "$ACTION" in
    status)
        for f in "${files[@]}"; do
            if has_block "$f"; then
                echo "$(t "Eingeschaltet in" "Switched on in") $f"
                exit 0
            fi
        done
        echo "$(t "Ausgeschaltet." "Switched off.")"
        ;;
    on)
        command -v janus >/dev/null 2>&1 \
            || echo "$(t "Hinweis: janus ist noch nicht installiert (oder nicht im PATH)." "Note: janus is not installed yet (or not in PATH).")"
        for f in "${files[@]}"; do
            remove_block "$f"
            if [ "$DRY" = 1 ]; then
                echo "  $(t "würde anhängen an" "would append to") $f:"
                printf '%s\n' "$BLOCK" | sed 's/^/    /'
            else
                printf '\n%s\n' "$BLOCK" >> "$f"
            fi
        done
        echo "$(t "Eingeschaltet. Ab der nächsten Anmeldung auf der Textkonsole startet Janus von selbst." \
                  "Switched on. From the next login on the text console Janus starts by itself.")"
        ;;
    off)
        for f in "${files[@]}"; do remove_block "$f"; done
        echo "$(t "Ausgeschaltet." "Switched off.")"
        ;;
esac
