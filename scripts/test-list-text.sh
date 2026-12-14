#!/bin/bash
# Prüft Textcursor, Tastaturecho, Dateiliste (aktives Kind), Zellen mit Text
# und Registerkarten über einen echten dbus-daemon mit der Test-Anwendung.
# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -e
cd "$(dirname "$0")/.."
cargo build -q --workspace && cargo build -q --workspace --examples
OUT=$(dbus-daemon --session --fork --print-address=1 --print-pid=1)
ADDR=$(echo "$OUT" | sed -n 1p); PID=$(echo "$OUT" | sed -n 2p)
export DBUS_SESSION_BUS_ADDRESS=$ADDR AT_SPI_BUS_ADDRESS=$ADDR JANUS_MOCK_EXTRA=1
./target/debug/examples/mock_app > /dev/null &
MOCK=$!
trap 'kill $MOCK $PID 2>/dev/null' EXIT
sleep 0.3
# '#right' steht für einen Tastendruck (sonst hält Janus die Zeile für schon angesagt).
( sleep 2.9; echo '#right'; sleep 3.5; echo q ) \
  | ./target/debug/janus --backend atspi --no-keyboard --no-window-tracking --no-wine-bridge --console --braille 0 2>&1 \
  | grep -E '^\[(Sprache|Klang)'
