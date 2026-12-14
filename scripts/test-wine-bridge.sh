#!/bin/bash
# Prüft die Wine-Brücke ohne Wine: virtueller X-Server, eigener D-Bus,
# nachgebaute AT-SPI-Anwendung, nachgebautes Wine-Fenster und eine Brücke mit
# nachgebauten Windows-Steuerelementen. Janus läuft dabei ohne Optionen.
# Aufruf: xvfb-run -a ./scripts/test-wine-bridge.sh
# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -e
cd "$(dirname "$0")/.."
cargo build -q --workspace && cargo build -q --workspace --examples
OUT=$(dbus-daemon --session --fork --print-address=1 --print-pid=1)
ADDR=$(echo "$OUT" | sed -n 1p); PID=$(echo "$OUT" | sed -n 2p)
export DBUS_SESSION_BUS_ADDRESS=$ADDR AT_SPI_BUS_ADDRESS=$ADDR JANUS_MOCK_KURZ=1
export XDG_RUNTIME_DIR=$(mktemp -d)
./target/debug/examples/mock_app > /dev/null &
MOCK=$!
trap 'kill $MOCK $PID 2>/dev/null; rm -rf "$XDG_RUNTIME_DIR"' EXIT
sleep 0.3
(
  sleep 2.5
  # Ein Wine-Fenster kommt nach vorne …
  ./target/debug/examples/fensterwechsel > /dev/null 2>&1
  # … und die Brücke meldet sich (sonst startet Janus sie selbst in Wine).
  ./target/debug/examples/nachgebaut >&2 &
  sleep 0.8; echo f        # Fokus: Feld Dateiname
  sleep 1.2; echo a        # Kontrollfeld hat Fokus: aktivieren
  sleep 0.5; echo t        # Fenstertitel
  sleep 0.5; echo n        # nächstes Objekt
  sleep 1.5; echo f        # Fokus jetzt in der Liste
  sleep 0.5; echo q
) | ./target/debug/janus --console --no-keyboard 2>&1 | grep -vE "^\[Braille"
