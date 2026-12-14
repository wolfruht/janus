#!/bin/bash
# Prüft das AT-SPI-Backend ohne Desktop: startet einen eigenen dbus-daemon,
# eine nachgebaute AT-SPI-Anwendung und Janus mit ein paar Befehlen.
# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -e
cd "$(dirname "$0")/.."
cargo build --workspace && cargo build --workspace --examples
OUT=$(dbus-daemon --session --fork --print-address=1 --print-pid=1)
ADDR=$(echo "$OUT" | sed -n 1p); PID=$(echo "$OUT" | sed -n 2p)
export DBUS_SESSION_BUS_ADDRESS=$ADDR AT_SPI_BUS_ADDRESS=$ADDR
./target/debug/examples/mock_app &
MOCK=$!
trap 'kill $MOCK $PID 2>/dev/null' EXIT
sleep 0.3
# f = Fokus lesen, t = Titel, v = voriges Objekt, e = Eltern, z = zum Fokus, a = aktivieren.
# Ab 5 s ist der Fokus auf der Webseite: Lesemodus mit echten Tasten (#…).
( sleep 2.5; for k in f t v e z a; do echo $k; sleep 0.3; done; sleep 2.2
  for k in '#down' '#k' '#enter' '#b' '#space' '#shift+h' '#janus+space'; do echo "$k"; sleep 0.4; done
  echo q ) \
  | ./target/debug/janus --backend atspi --no-keyboard --no-window-tracking --console --braille 30
