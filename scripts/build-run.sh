#!/bin/bash
# Baut eine selbst entpackende Installationsdatei für alle Linux-Distributionen:
#   dist/janus-<version>-linux-<architektur>.run
#
# Die .run-Datei enthält die fertig gebauten Programme UND den Quellcode.
# Auf dem Zielrechner:
#   * laufen die fertigen Programme, werden sie direkt installiert;
#   * sonst (ältere glibc, Alpine/musl, anderer Prozessor) baut der Installer
#     Janus dort aus dem Quellcode.
# Die nötigen Systempakete installiert er mit der Paketverwaltung des
# jeweiligen Systems (apt, dnf, yum, zypper, pacman, apk, xbps, eopkg).
#
# Aufruf im Projektordner:
#   ./scripts/build-run.sh               bauen und packen
#   ./scripts/build-run.sh -o, --ohne-bauen  vorhandene Programme packen
#
# Ausgaben schlicht, ohne Farben (Screenreader, Braillezeile).

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -euo pipefail

PROJECT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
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

BUILD=1
for arg in "$@"; do
    case "$arg" in
        -o|--ohne-bauen|--no-build) BUILD=0 ;;
        -h|--hilfe|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "$(t "Unbekannte Option:" "Unknown option:") $arg"; exit 2 ;;
    esac
done

say() { echo "$*"; }
fail() { echo "$(t FEHLER ERROR): $*"; exit 1; }

cd "$PROJECT"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
ARCH="$(uname -m)"
OUT="$PROJECT/dist/janus-$VERSION-linux-$ARCH.run"
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

if [ "$BUILD" = 1 ]; then
    say "$(t "Janus $VERSION bauen …" "Building Janus $VERSION …")"
    cargo build --release -p janus -p janus-settings -p janus-ext -p janus-clock -p janus-demo -p janus-demo-extension
    if command -v rustup > /dev/null && command -v x86_64-w64-mingw32-gcc > /dev/null; then
        say "$(t "Wine-Brücke bauen …" "Building the Wine bridge …")"
        rustup target add x86_64-pc-windows-gnu > /dev/null 2>&1 || true
        cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge \
            || say "Wine-Brücke ließ sich nicht bauen; der Installer baut sie bei Bedarf selbst."
    else
        say "$(t "Ohne rustup und mingw keine Wine-Brücke; der Installer baut sie bei Bedarf selbst." "Without rustup and mingw no Wine bridge; the installer builds it itself when needed.")"
    fi
fi
for b in janus janus-settings janus-ext janus-demo clock demo; do
    [ -x "target/release/$b" ] || fail "target/release/$b fehlt (ohne --ohne-bauen aufrufen)."
done

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
say "$(t "Quellcode und Programme zusammenstellen …" "Putting source code and programs together …")"
mkdir -p "$STAGE/janus"
tar -C "$PROJECT" --exclude=./target --exclude=./dist --exclude=./.git \
    --exclude='./*.run' -cf - . | tar -C "$STAGE/janus" -xf -
mkdir -p "$STAGE/janus/prebuilt"
install -m 755 target/release/janus target/release/janus-settings target/release/janus-ext \
    target/release/janus-demo target/release/clock target/release/demo "$STAGE/janus/prebuilt/"
if command -v strip > /dev/null; then
    strip "$STAGE/janus/prebuilt/janus" "$STAGE/janus/prebuilt/janus-settings" \
        "$STAGE/janus/prebuilt/janus-ext" "$STAGE/janus/prebuilt/clock" \
        "$STAGE/janus/prebuilt/janus-demo" "$STAGE/janus/prebuilt/demo" || true
fi
EXE="target/x86_64-pc-windows-gnu/release/janus-wine-bridge.exe"
if [ -f "$EXE" ]; then
    install -m 644 "$EXE" "$STAGE/janus/prebuilt/"
    say "$(t "Wine-Brücke ist dabei." "The Wine bridge is included.")"
fi
GLIBC="$(objdump -T target/release/janus 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1 | cut -d_ -f2 || true)"
cat > "$STAGE/janus/prebuilt/INFO" <<EOF
Janus $VERSION, gebaut am $(date +%Y-%m-%d) für $ARCH
Braucht glibc ${GLIBC:-unbekannt} oder neuer; sonst baut der Installer aus dem Quellcode.
EOF

tar -C "$STAGE" -czf "$STAGE/payload.tar.gz" janus
SHA="$(sha256sum "$STAGE/payload.tar.gz" | cut -d' ' -f1)"

mkdir -p "$PROJECT/dist"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@ARCH@/$ARCH/g" -e "s/@SHA256@/$SHA/g" \
    -e "s/@GLIBC@/${GLIBC:-?}/g" "$PROJECT/scripts/run-header.sh" > "$OUT"
cat "$STAGE/payload.tar.gz" >> "$OUT"
chmod 755 "$OUT"
say ""
say "$(t "Fertig:" "Done:") $OUT ($(du -h "$OUT" | cut -f1))"
say "$(t "Installieren auf einem beliebigen Linux:" "Install on any Linux:")  sh $(basename "$OUT")"
