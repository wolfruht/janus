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

PREFIX=/usr/local
LIBDIR="$PREFIX/lib/janus"
CONF=/etc/lightdm/lightdm.conf.d/90-janus.conf
ETC=/etc/janus
ORIG_FILE="$ETC/greeter-wrapper.orig"
WRAPPER="$LIBDIR/janus-greeter-wrapper"

DRY=0
ACTION=""
for arg in "$@"; do
    case "$arg" in
        einschalten|on) ACTION=einschalten ;;
        ausschalten|off) ACTION=ausschalten ;;
        status) ACTION=status ;;
        -n|--trocken|--dry-run) DRY=1 ;;
        -h|--hilfe|--help) sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Unbekannt: $arg (Hilfe mit --hilfe)"; exit 2 ;;
    esac
done
[ -n "$ACTION" ] || { sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
say()  { echo "$*"; }
fail() { echo; echo "FEHLER: $*"; exit 1; }
run()  { if [ "$DRY" = 1 ]; then echo "  würde ausführen: $*"; else "$@"; fi; }
root() { if [ "$(id -u)" = 0 ]; then run "$@"; else run sudo "$@"; fi; }
root_write() {
    if [ "$DRY" = 1 ]; then echo "  würde $1 schreiben mit: $2"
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
    fail "Bitte ohne sudo starten. Das Skript fragt selbst nach dem Passwort."
fi

# ─────────────────────────── Status ───────────────────────────

if [ "$ACTION" = status ]; then
    if [ -f "$CONF" ]; then
        say "Janus im Anmeldebildschirm: eingeschaltet ($CONF)."
    else
        say "Janus im Anmeldebildschirm: ausgeschaltet."
    fi
    [ -f "$ORIG_FILE" ] && say "Ursprünglicher greeter-wrapper: $(cat "$ORIG_FILE")"
    GUSER="$(lightdm_value greeter-user)"; GUSER="${GUSER:-lightdm}"
    GHOME="$(getent passwd "$GUSER" | cut -d: -f6)"
    if [ -n "$GHOME" ] && sudo test -f "$GHOME/janus-login.log"; then
        say "Letzte Meldungen von Janus im Anmeldebildschirm:"
        sudo tail -n 15 "$GHOME/janus-login.log"
    fi
    exit 0
fi

# ─────────────────────────── Ausschalten ───────────────────────────

if [ "$ACTION" = ausschalten ]; then
    say "Janus im Anmeldebildschirm wird ausgeschaltet."
    root rm -f "$CONF"
    GUSER="$(lightdm_value greeter-user)"; GUSER="${GUSER:-lightdm}"
    if id -nG "$GUSER" 2>/dev/null | tr ' ' '\n' | grep -qx input; then
        root gpasswd -d "$GUSER" input > /dev/null || true
    fi
    say "Fertig. Ab dem nächsten Anmeldebildschirm spricht Janus dort nicht mehr."
    exit 0
fi

# ─────────────────────────── Einschalten ───────────────────────────

say "Janus im Anmeldebildschirm wird eingeschaltet."
[ "$DRY" = 1 ] && say "Trockenlauf: Es wird nichts verändert."
if ! command -v lightdm > /dev/null; then
    [ "$DRY" = 1 ] && say "Achtung: LightDM nicht gefunden." \
        || fail "LightDM nicht gefunden. Das geht bisher nur mit LightDM (Linux Mint, Xubuntu …)."
fi
[ -x "$PREFIX/bin/janus" ] || [ "$DRY" = 1 ] || fail "Janus ist nicht installiert. Bitte zuerst ./scripts/install.sh."
[ "$DRY" = 1 ] || sudo -v || fail "sudo hat nicht geklappt."

# Den bisherigen greeter-wrapper merken und weiter benutzen (bei Ubuntu und
# Mint startet er den D-Bus des Anmeldebildschirms).
CURRENT="$(lightdm_value greeter-wrapper)"
if [ "$CURRENT" = "$WRAPPER" ]; then
    CURRENT="$(cat "$ORIG_FILE" 2>/dev/null || true)"
fi
say "Bisheriger greeter-wrapper: ${CURRENT:-keiner}"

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
    say "Benutzer $GUSER in die Gruppe input aufgenommen (für die Janus-Taste)."
fi

# Orca im Anmeldebildschirm würde gleichzeitig sprechen.
if grep -qs '^screen-reader=true' /etc/lightdm/slick-greeter.conf; then
    say "Hinweis: In /etc/lightdm/slick-greeter.conf ist Orca eingeschaltet"
    say "(screen-reader=true). Dann sprechen beide; dort auf false setzen."
fi

# Prüfen, ob LightDM die Einstellung übernimmt.
if [ "$DRY" = 0 ]; then
    NOW="$(lightdm_value greeter-wrapper)"
    if [ "$NOW" = "$WRAPPER" ]; then
        say "LightDM übernimmt die Einstellung."
    else
        say "Achtung: LightDM meldet als greeter-wrapper '$NOW'. Eine andere"
        say "Einstellung (z. B. in /etc/lightdm/lightdm.conf) hat Vorrang."
    fi
fi

echo
say "Fertig. Janus spricht ab dem nächsten Anmeldebildschirm: einmal abmelden"
say "oder neu starten. Die Janus-Taste und alle Befehle funktionieren dort wie gewohnt."
say "Ausschalten: ./scripts/login-screen.sh ausschalten"
echo
say "NOTFALL, falls der Anmeldebildschirm nicht kommt: Strg+Alt+F3, auf der"
say "Konsole anmelden und eingeben:"
say "  sudo rm $CONF"
say "  sudo systemctl restart lightdm"
