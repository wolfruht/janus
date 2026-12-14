#!/bin/sh
# Janus @VERSION@ – Installationsdatei für Linux (@ARCH@)
#
# Aufruf als normaler Benutzer (nicht mit sudo, der Installer fragt selbst):
#   sh janus-@VERSION@-linux-@ARCH@.run                     installieren
#   sh janus-@VERSION@-linux-@ARCH@.run -y, --ja            ohne Rückfragen
#   sh janus-@VERSION@-linux-@ARCH@.run -n, --trocken       nur zeigen, was passieren würde
#   sh janus-@VERSION@-linux-@ARCH@.run -s, --selbst-bauen  aus dem Quellcode bauen
#   sh janus-@VERSION@-linux-@ARCH@.run -x, --entpacken ORDNER   nur auspacken
#   sh janus-@VERSION@-linux-@ARCH@.run -i, --info          Inhalt und Prüfsumme zeigen
#   sh janus-@VERSION@-linux-@ARCH@.run -k, --behalten      ausgepackte Dateien behalten
#   sh janus-@VERSION@-linux-@ARCH@.run -l, --sprache de|en Sprache (sonst wird gefragt)
#
# Enthält fertige Programme (brauchen glibc @GLIBC@ oder neuer) und den
# Quellcode. Laufen die Programme hier nicht, baut der Installer Janus selbst.
# Systempakete kommen aus der Paketverwaltung dieses Systems.
#
# Ausgaben schlicht, ohne Farben (Screenreader, Braillezeile).

set -eu
SHA256="@SHA256@"
VERSION="@VERSION@"

# Sprache der Meldungen: aus -l bzw. --sprache, sonst aus LANG. Die Frage
# nach der Sprache stellt danach der Installer selbst.
case "${JANUS_SPRACHE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
prev=""
for a in "$@"; do
    case "$prev" in -l|--sprache|--language) case "$a" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac ;; esac
    case "$a" in --sprache=de*|--language=de*) UI_LANG=de ;; --sprache=*|--language=*) UI_LANG=en ;; esac
    prev="$a"
done
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

say() { echo "$*"; }
fail() { echo "$(t FEHLER ERROR): $*"; exit 1; }

SELF="$0"
LINE=$(awk '/^__JANUS_ARCHIV__$/ { print NR + 1; exit }' "$SELF")
[ -n "$LINE" ] || fail "$(t "Die Datei ist beschädigt (Archiv nicht gefunden)." "The file is damaged (archive not found).")"

payload() { tail -n +"$LINE" "$SELF"; }

check() {
    if command -v sha256sum > /dev/null 2>&1; then
        sum=$(payload | sha256sum | cut -d' ' -f1)
    elif command -v shasum > /dev/null 2>&1; then
        sum=$(payload | shasum -a 256 | cut -d' ' -f1)
    else
        say "$(t "Hinweis: Kein sha256sum vorhanden, Prüfsumme wird übersprungen." "Note: no sha256sum available, skipping the checksum.")"
        return 0
    fi
    [ "$sum" = "$SHA256" ] || fail "$(t "Prüfsumme stimmt nicht. Die Datei ist unvollständig oder beschädigt; bitte neu herunterladen." "Checksum mismatch. The file is incomplete or damaged; please download it again.")"
}

EXTRACT=""
KEEP=0
case "${1:-}" in
    -h|--hilfe|--help)
        if [ "$UI_LANG" = en ]; then
            say "Janus $VERSION – installer for Linux"
            say "  sh $(basename "$SELF")                      install"
            say "  ... -y, --yes            no questions"
            say "  ... -n, --dry-run        only show what would happen"
            say "  ... -s, --build          build from source"
            say "  ... -x, --extract DIR    only unpack"
            say "  ... -i, --info           show contents and checksum"
            say "  ... -k, --keep           keep the unpacked files"
            say "  ... -l, --language de|en language (otherwise you are asked)"
        else
            sed -n '2,17p' "$SELF" | sed 's/^# \{0,1\}//'
        fi
        exit 0 ;;
    -i|--info)
        say "Janus $VERSION, $(t "Prüfsumme (SHA-256) des Archivs" "archive checksum (SHA-256)"): $SHA256"
        check && say "$(t "Prüfsumme in Ordnung." "Checksum OK.")"
        payload | tar -tzf - | grep -E '^janus/(prebuilt/|scripts/install)' | sed 's/^/  /'
        exit 0 ;;
    -x|--entpacken|--extract)
        [ -n "${2:-}" ] || fail "$(t "Bitte einen Ordner angeben: --entpacken ORDNER" "Please give a folder: --extract DIR")"
        EXTRACT="$2" ;;
esac
for a in "$@"; do case "$a" in -k|--behalten|--keep) KEEP=1 ;; esac; done

say "$(t "Janus $VERSION wird ausgepackt …" "Unpacking Janus $VERSION …")"
check
command -v tar > /dev/null 2>&1 || fail "$(t "tar fehlt." "tar is missing.")"

if [ -n "$EXTRACT" ]; then
    mkdir -p "$EXTRACT"
    payload | tar -xzf - -C "$EXTRACT"
    say "$(t "Ausgepackt nach" "Unpacked to") $EXTRACT/janus"
    say "$(t "Installieren mit" "Install with"): $EXTRACT/janus/scripts/install.sh"
    exit 0
fi

# Nicht nach /tmp: dort sind Programme oft nicht ausführbar (noexec).
BASE="${XDG_CACHE_HOME:-$HOME/.cache}"
mkdir -p "$BASE"
DIR=$(mktemp -d "$BASE/janus-installer.XXXXXX")
cleanup() { [ "$KEEP" = 1 ] || rm -rf "$DIR"; }
trap cleanup EXIT INT TERM
payload | tar -xzf - -C "$DIR"

# Der Installer braucht bash (auf Alpine nicht immer vorhanden).
if ! command -v bash > /dev/null 2>&1; then
    SUDO=sudo
    command -v sudo > /dev/null 2>&1 || SUDO=doas
    if command -v apk > /dev/null 2>&1; then
        say "$(t "bash fehlt und wird installiert." "bash is missing and will be installed.")"
        $SUDO apk add bash || fail "$(t "Bitte bash installieren und erneut starten." "Please install bash and start again.")"
    elif command -v xbps-install > /dev/null 2>&1; then
        $SUDO xbps-install -y bash || fail "$(t "Bitte bash installieren und erneut starten." "Please install bash and start again.")"
    else
        fail "$(t "Bitte bash installieren und erneut starten." "Please install bash and start again.")"
    fi
fi

# Eigene Optionen nicht weitergeben.
set --  $(for a in "$@"; do case "$a" in -k|--behalten|--keep) ;; *) printf '%s ' "$a" ;; esac; done)
rc=0
bash "$DIR/janus/scripts/install.sh" "$@" || rc=$?
[ "$KEEP" = 1 ] && say "$(t "Ausgepackte Dateien bleiben in" "Unpacked files are kept in") $DIR/janus"
exit $rc
__JANUS_ARCHIV__
