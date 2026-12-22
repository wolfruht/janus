#!/bin/bash
# Janus im Anmeldebildschirm (LightDM, z. B. Linux Mint) ein- oder ausschalten.
#
# Aufruf (als normaler Benutzer, NICHT mit sudo; das Skript fragt selbst):
#   ./scripts/login-screen.sh einschalten
#   ./scripts/login-screen.sh ausschalten
#   ./scripts/login-screen.sh status
#   ... --trocken     nur zeigen, was passieren würde
#
# Wirkung erst beim nächsten Start des Anmeldebildschirms: abmelden oder
# neu starten.
#
# NOTFALL – falls der Anmeldebildschirm einmal nicht kommt:
#   Strg+Alt+F3 drücken, mit Benutzername und Passwort auf der Konsole
#   anmelden und eingeben:
#     sudo rm /etc/lightdm/lightdm.conf.d/90-janus.conf
#     sudo systemctl restart lightdm

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail
# Sprache wie Janus (settings.ini), sonst LANG. / Language like Janus, else LANG.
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

PREFIX=/usr/local
LIBDIR="$PREFIX/lib/janus"
CONF=/etc/lightdm/lightdm.conf.d/90-janus.conf
ETC=/etc/janus
ORIG_FILE="$ETC/greeter-wrapper.orig"
WRAPPER="$LIBDIR/janus-greeter-wrapper"

show_help() {
    if [ "$UI_LANG" = en ]; then
        cat <<'HELP'
Switch Janus on the login screen (LightDM, e.g. Linux Mint) on or off.

Usage (as a normal user, NOT with sudo; the script asks itself):
  ./scripts/login-screen.sh on
  ./scripts/login-screen.sh off
  ./scripts/login-screen.sh status
  ... --dry-run     only show what would happen

Takes effect the next time the login screen starts: log out or restart.

EMERGENCY – if the login screen does not come one day:
  press Ctrl+Alt+F3, log in on the console with user name and password
  and type:
    sudo rm /etc/lightdm/lightdm.conf.d/90-janus.conf
    sudo systemctl restart lightdm
HELP
    else
        sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
    fi
}

DRY=0
ACTION=""
for arg in "$@"; do
    case "$arg" in
        einschalten|on) ACTION=einschalten ;;
        ausschalten|off) ACTION=ausschalten ;;
        status) ACTION=status ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -h|--hilfe|--help) show_help; exit 0 ;;
        *) echo "$(t "Unbekannt: $arg (Hilfe mit --hilfe)" "Unknown: $arg (help with --help)")"; exit 2 ;;
    esac
done
[ -n "$ACTION" ] || { show_help; exit 2; }

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
say()  { echo "$*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }
run()  { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $*"; else "$@"; fi; }
root() { if [ "$(id -u)" = 0 ]; then run "$@"; else run sudo "$@"; fi; }
root_write() {
    if [ "$DRY" = 1 ]; then echo "  $(t "würde $1 schreiben mit" "would write $1 with"): $2"
    elif [ "$(id -u)" = 0 ]; then printf '%s\n' "$2" > "$1"
    else printf '%s\n' "$2" | sudo tee "$1" > /dev/null; fi
}

# Wirksame LightDM-Einstellung lesen, z. B. greeter-wrapper oder greeter-user.
lightdm_value() {
    local key="$1"
    if command -v lightdm > /dev/null; then
        sudo lightdm --show-config 2>&1 | sed -n "s/.*[[:space:]]$key=//p" | tail -n 1
    fi
}

if [ -n "${SUDO_USER:-}" ]; then
    fail "$(t "Bitte ohne sudo starten. Das Skript fragt selbst nach dem Passwort." "Please start without sudo. The script asks for the password itself.")"
fi

# ─────────────────────────── Status ───────────────────────────

if [ "$ACTION" = status ]; then
    if [ -f "$CONF" ]; then
        say "$(t "Janus im Anmeldebildschirm: eingeschaltet ($CONF)." "Janus on the login screen: on ($CONF).")"
    else
        say "$(t "Janus im Anmeldebildschirm: ausgeschaltet." "Janus on the login screen: off.")"
    fi
    [ -f "$ORIG_FILE" ] && say "$(t "Ursprünglicher greeter-wrapper:" "Original greeter-wrapper:") $(cat "$ORIG_FILE")"
    GUSER="$(lightdm_value greeter-user)"; GUSER="${GUSER:-lightdm}"
    GHOME="$(getent passwd "$GUSER" | cut -d: -f6)"
    if [ -n "$GHOME" ] && sudo test -f "$GHOME/janus-login.log"; then
        say "$(t "Letzte Meldungen von Janus im Anmeldebildschirm:" "Last messages of Janus on the login screen:")"
        sudo tail -n 15 "$GHOME/janus-login.log"
    fi
    exit 0
fi

# ─────────────────────────── Ausschalten ───────────────────────────

if [ "$ACTION" = ausschalten ]; then
    say "$(t "Janus im Anmeldebildschirm wird ausgeschaltet." "Switching Janus on the login screen off.")"
    root rm -f "$CONF"
    GUSER="$(lightdm_value greeter-user)"; GUSER="${GUSER:-lightdm}"
    if id -nG "$GUSER" 2>/dev/null | tr ' ' '\n' | grep -qx input; then
        root gpasswd -d "$GUSER" input > /dev/null || true
    fi
    say "$(t "Fertig. Ab dem nächsten Anmeldebildschirm spricht Janus dort nicht mehr." "Done. From the next login screen on Janus no longer speaks there.")"
    exit 0
fi

# ─────────────────────────── Einschalten ───────────────────────────

say "$(t "Janus im Anmeldebildschirm wird eingeschaltet." "Switching Janus on the login screen on.")"
[ "$DRY" = 1 ] && say "$(t "Trockenlauf: Es wird nichts verändert." "Dry run: nothing is changed.")"
if ! command -v lightdm > /dev/null; then
    [ "$DRY" = 1 ] && say "$(t "Achtung: LightDM nicht gefunden." "Warning: LightDM not found.")" \
        || fail "$(t "LightDM nicht gefunden. Das geht bisher nur mit LightDM (Linux Mint, Xubuntu …)." "LightDM not found. So far this only works with LightDM (Linux Mint, Xubuntu …).")"
fi
[ -x "$PREFIX/bin/janus" ] || [ "$DRY" = 1 ] || fail "$(t "Janus ist nicht installiert. Bitte zuerst ./scripts/install.sh." "Janus is not installed. Please run ./scripts/install.sh first.")"
[ "$DRY" = 1 ] || sudo -v || fail "$(t "sudo hat nicht geklappt." "sudo did not work.")"

# Den bisherigen greeter-wrapper merken und weiter benutzen (bei Ubuntu und
# Mint startet er den D-Bus des Anmeldebildschirms).
CURRENT="$(lightdm_value greeter-wrapper)"
if [ "$CURRENT" = "$WRAPPER" ]; then
    CURRENT="$(cat "$ORIG_FILE" 2>/dev/null || true)"
fi
say "$(t "Bisheriger greeter-wrapper:" "Previous greeter-wrapper:") ${CURRENT:-$(t keiner none)}"

root mkdir -p "$LIBDIR" "$ETC"
root install -m 755 "$PROJECT/system/janus-greeter-wrapper" "$WRAPPER"
root install -m 755 "$PROJECT/system/janus-greeter-inner" "$LIBDIR/janus-greeter-inner"
root_write "$ORIG_FILE" "$CURRENT"
root mkdir -p "$(dirname "$CONF")"
root_write "$CONF" "# Janus im Anmeldebildschirm (scripts/login-screen.sh)
[Seat:*]
greeter-wrapper=$WRAPPER"

# Der Anmeldebildschirm-Benutzer braucht die Tastatur (Gruppe input).
GUSER="$(lightdm_value greeter-user)"; GUSER="${GUSER:-lightdm}"
if ! id -nG "$GUSER" 2>/dev/null | tr ' ' '\n' | grep -qx input; then
    root usermod -aG input "$GUSER"
    say "$(t "Benutzer $GUSER in die Gruppe input aufgenommen (für die Janus-Taste)." "User $GUSER added to the group input (for the Janus key).")"
fi

# Orca im Anmeldebildschirm würde gleichzeitig sprechen.
if grep -qs '^screen-reader=true' /etc/lightdm/slick-greeter.conf; then
    say "$(t "Hinweis: In /etc/lightdm/slick-greeter.conf ist Orca eingeschaltet" "Note: Orca is switched on in /etc/lightdm/slick-greeter.conf")"
    say "$(t "(screen-reader=true). Dann sprechen beide; dort auf false setzen." "(screen-reader=true). Then both speak; set it to false there.")"
fi

# Prüfen, ob LightDM die Einstellung übernimmt.
if [ "$DRY" = 0 ]; then
    NOW="$(lightdm_value greeter-wrapper)"
    if [ "$NOW" = "$WRAPPER" ]; then
        say "$(t "LightDM übernimmt die Einstellung." "LightDM takes the setting.")"
    else
        say "$(t "Achtung: LightDM meldet als greeter-wrapper '$NOW'. Eine andere" "Warning: LightDM reports '$NOW' as greeter-wrapper. Another")"
        say "$(t "Einstellung (z. B. in /etc/lightdm/lightdm.conf) hat Vorrang." "setting (e.g. in /etc/lightdm/lightdm.conf) takes precedence.")"
    fi
fi

echo
say "$(t "Fertig. Janus spricht ab dem nächsten Anmeldebildschirm: einmal abmelden" "Done. Janus speaks from the next login screen on: log out once")"
say "$(t "oder neu starten. Die Janus-Taste und alle Befehle funktionieren dort wie gewohnt." "or restart. The Janus key and all commands work there as usual.")"
say "$(t "Ausschalten: ./scripts/login-screen.sh ausschalten" "Switch off: ./scripts/login-screen.sh off")"
echo
say "$(t "NOTFALL, falls der Anmeldebildschirm nicht kommt: Strg+Alt+F3, auf der" "EMERGENCY, if the login screen does not come: Ctrl+Alt+F3, log in on the")"
say "$(t "Konsole anmelden und eingeben:" "console and type:")"
say "  sudo rm $CONF"
say "  sudo systemctl restart lightdm"
