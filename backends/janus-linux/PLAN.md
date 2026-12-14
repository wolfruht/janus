# Linux-Backend: Stand und nächste Schritte

## Was fertig ist

* `src/dbus/` – eigener D-Bus-Client in reinem Rust (Marshalling,
  Anmeldung mit `AUTH EXTERNAL`, Methodenaufrufe mit Zeitlimit, Signale,
  Abstract- und Pfad-Sockets). Keine externen Crates.
* `src/atspi.rs` – das AT-SPI-Backend:
  - Adresse des Accessibility-Busses über `org.a11y.Bus.GetAddress`
    (oder `AT_SPI_BUS_ADDRESS`), `ScreenReaderEnabled` einschalten
  - Ereignisse abonnieren (`AddMatch`, `Registry.RegisterEvent` mit
    Rückfall für ältere at-spi2-core-Versionen)
  - Anwendungen und Fenster einlesen, Umgebung des Fokus nachladen
  - Übersetzung: Fokus, Zustände, Name, Wert, Kinder, Text, Ansagen,
    beendete Programme (`NameOwnerChanged`)
  - Aktionen: `Action.DoAction(0)`, `Component.GrabFocus` über eine
    zweite Verbindung
* Webseiten für den Lesemodus: `Action::LoadSubtree` lädt die ganze Seite in
  einem eigenen Thread mit eigener Verbindung. Aufrufe werden gebündelt
  (`Connection::call_many`), damit auch große Seiten schnell geladen sind.
  Text mit eingebetteten Objekten (U+FFFC) und Überschriftenebenen
  (`GetAttributes`) werden mitgelesen; Textänderungen kommen als
  `NodeUpdated`, neu eingefügte Teile werden nachgeladen.
* `src/evdev.rs` – globale Tastatur: Tastaturen aus
  `/proc/bus/input/devices`, Abfangen mit `EVIOCGRAB`, Weiterreichen über
  `/dev/uinput`, Sicherheitsnetz (Freigabe bei Fehlern).
* `examples/mock_app.rs` – nachgebaute Registry und Anwendung zum Testen,
  `scripts/test-atspi.sh` startet alles mit einem eigenen `dbus-daemon`.

## Nächste Schritte

1. **Caret**: `Object.TextCaretMoved` auswerten, Zeichen/Wort/Zeile über
   `Text.GetStringAtOffset` vorlesen. Im Lesemodus den Caret der Seite
   mitführen, damit Tab dort weitermacht, wo man liest.
2. **Große Seiten**: das Cache-Interface (`org.a11y.atspi.Cache.GetItems`)
   nutzen, das liefert Rolle, Name und Zustände für alle Objekte auf einmal.
3. **Tastaturecho**: Zeichen aus den evdev-Tasten mit dem aktiven Layout
   (xkb) bestimmen.
4. **Tabellen**: `org.a11y.atspi.Table` für Zeilen- und Spaltenköpfe.
5. **Outposts**: pro Anwendung eine eigene Verbindung und ein eigener
   Thread, damit auch langsame Programme nichts verzögern.
6. **Ereignisse bündeln**: Fluten (z. B. beim Laden großer Listen)
   zusammenfassen, wie Odilia und Orca es tun.

Odilia (https://github.com/odilia-app/odilia) bleibt eine gute Vorlage für
die Punkte 1, 4 und 6. Vor dem Übernehmen von Code die Lizenz prüfen.

## Wine-Anwendungen

Wine exportiert seine Barrierefreiheit (noch) nicht nach AT-SPI. Dafür
braucht es die Brücke aus `backends/janus-windows/PLAN.md`
(Abschnitt "Unter Wine").
