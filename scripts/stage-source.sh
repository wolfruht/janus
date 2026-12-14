#!/usr/bin/env bash
# Legt den Quellcode an, den Janus mitbringt (/usr/share/janus/source):
# Kern, Hilfspaket für Erweiterungen, Wine-Brücke und die Beispiel-Erweiterung.
# Damit baut install-wine-bridge.sh die Brücke und janus-ext neue
# Erweiterungen, ohne dass jemand die janus.zip suchen muss.
# Puts the source code Janus brings along into a folder.
#
#   scripts/stage-source.sh PROJEKTORDNER ZIELORDNER

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi
set -euo pipefail
PROJECT="${1:?Projektordner / project folder}"
DEST="${2:?Zielordner / target folder}"
rm -rf "$DEST"
mkdir -p "$DEST/crates" "$DEST/bridge" "$DEST/extensions"
for part in crates/janus-core crates/janus-extension bridge/janus-wine-bridge extensions/clock; do
    [ -d "$PROJECT/$part" ] || continue
    cp -r "$PROJECT/$part" "$DEST/$part"
    rm -rf "$DEST/$part/target"
done
cp "$PROJECT/Cargo.lock" "$DEST/Cargo.lock" 2>/dev/null || true
# Arbeitsbereich nur mit diesen Teilen, sonst gleiche Angaben.
awk '
    /^\[workspace\]/ {
        print
        print "resolver = \"2\""
        print "members = [\"crates/janus-core\", \"crates/janus-extension\", \"bridge/janus-wine-bridge\", \"extensions/clock\"]"
        skip = 1
        next
    }
    skip && /^\[/ { skip = 0 }
    !skip { print }
' "$PROJECT/Cargo.toml" > "$DEST/Cargo.toml"
