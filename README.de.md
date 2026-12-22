# Janus

[English](README.md) · **Deutsch**

Ein Screenreader für **Linux und Windows** aus einem Guss, geschrieben in Rust.
Wie der römische Gott Janus schaut er in zwei Richtungen: auf Linux-Programme
über AT-SPI und auf Windows-Programme über UI Automation, auch unter Wine.

Die Idee verbindet zwei Projekte:

* **Verbatim** (Windows, Rust, NVDA-Neuschreibung): Kern als reine Funktion
  über einem Baum im Speicher, "Outposts" gegen hängende Programme.
* **Odilia** (Linux, Rust): fertige AT-SPI-Anbindung.

Dazu kommt **BRLTTY/BrlAPI** für Braillezeilen auf beiden Plattformen.

> **Stand: 1.0.0-rc.1.** Janus startet **ohne Optionen** und richtet sich
> selbst ein. Es laufen: das **Auslesen echter Linux-Programme über AT-SPI**,
> eine **globale Tastatur** mit Janus-Taste, der **Lese- und Fokusmodus für
> Webseiten**, **Klangthemen**, die **Spracheingabe** (Sprachbefehle und Diktieren mit
> Vosk oder Whisper, ohne Internet), die **Textkonsole ohne Desktop**, die
> **Fernsteuerung über SSH**, **Erweiterungen in Rust** (mit Assistent) und die
> **Wine-Brücke**, die Windows-Programme
> unter Wine automatisch lesbar macht (Standard-Steuerelemente). Das
> Windows-Backend für echtes Windows (UIA) ist ein Gerüst mit Plan.

## Aufbau

```
janus/
├── crates/
│   ├── janus-core/     Baum, Ereignisse, Reducer, Tasten, Lesemodus, Spracheingabe,
│   │                   Erweiterungen (Tasten, Rechte), JSON,
│   │                   Brückenprotokoll
│   ├── janus-speech/   Speech Dispatcher (SSIP) und Konsole
│   ├── janus-braille/  BrlAPI (BRLTTY) und Konsole
│   ├── janus-sound/    Klangthemen (WAV/OGG), Standard-Thema
│   ├── janus-settings/ Einstellungsfenster (GTK 3, zur Laufzeit geladen)
│   ├── janus-extension/ Hilfspaket für Erweiterungen
│   ├── janus-ext/      Erweiterungen anlegen, bauen, ausprobieren, installieren
│   ├── janus-demo/     Vorführungen: Mikrofon und Janus aufnehmen, virtuelles Mikrofon
│   └── janus/          das Programm (Aufnahme und Erkennung, Fernsteuerung,
│                       Erweiterungen starten),
│                       mit Simulation zum Ausprobieren
├── backends/
│   ├── janus-linux/    AT-SPI (eigener D-Bus-Client), evdev-Tastatur,
│   │                   Fenstererkennung (X11), Textkonsole (vcsa),
│   │                   Linux-Seite der Wine-Brücke
│   └── janus-windows/  UIA – Gerüst, siehe PLAN.md
├── bridge/
│   └── janus-wine-bridge/  Wine-Brücke: Windows-Programm, läuft in Wine
├── extensions/clock/   Beispiel-Erweiterung „Uhr“
├── extensions/demo/    Erweiterung „Vorführung“ (Tasten für janus-demo)
├── sounds/standard/    das mitgelieferte Klangthema
├── system/             Startskripte für den Anmeldebildschirm (LightDM)
└── scripts/            install.sh, update.sh, uninstall.sh, login-screen.sh,
                        install-voice.sh, install-wine-bridge.sh, build-bridge-packages.sh,
                        console-autostart.sh, publish.sh, stage-source.sh, Tests
```

Die vier Schnittstellen in `janus-core/src/platform.rs`:

| Trait                  | Linux                      | Windows                 |
|------------------------|----------------------------|-------------------------|
| `AccessibilityBackend` | AT-SPI                     | UI Automation           |
| `SpeechOutput`         | Speech Dispatcher          | OneCore / SAPI / eSpeak |
| `BrailleOutput`        | BrlAPI → BRLTTY            | BrlAPI → BRLTTY         |
| `InputSource`          | evdev                      | Keyboard-Hook           |

Der ganze Prototyp kommt **ohne ein einziges externes Crate** aus. Er baut
also auch ohne Internetverbindung.

---

## Herunterladen und mitmachen

Fertige Installationsdateien (`.run`, `.deb`, `.rpm`) und den Quellcode als Zip gibt es bei
jeder Version unter **Releases** im GitHub-Repository
<https://github.com/wolfruht/janus/releases>. GitHub baut beide
selbst, sobald eine Versionsmarke hochgeladen wird
(`.github/workflows/release.yml`); jeder Push wird außerdem
automatisch geprüft (`.github/workflows/check.yml`). Wie man mitmacht,
steht in `CONTRIBUTING.md`; Fehler meldet man über „Issues“.

### Eine Version veröffentlichen (für den Betreuer)

`scripts/publish.sh` veröffentlicht eine Version auf GitHub; es braucht nur
den Pfad zur Zip-Datei mit dem Quellcode:

```sh
./scripts/publish.sh ~/Downloads/janus.zip
```

Alles Weitere erledigt das Skript, soweit nötig:

1. fehlende Programme installieren (`git`, `gh`, `unzip`; fragt nach deinem
   Passwort),
2. bei GitHub anmelden: Es zeigt einen Code aus acht Zeichen, den du im
   Browser auf github.com/login/device eingibst und bestätigst,
3. Name und E-Mail für git einrichten – mit Enter nimmst du die geschützte
   Adresse von GitHub (…@users.noreply.github.com), damit keine echte
   Adresse öffentlich wird,
4. das Repository finden (aus der `Cargo.toml` der Zip-Datei, sonst das
   zuletzt benutzte, sonst `dein-name/janus`) und anlegen, falls es noch
   keins gibt,
5. bei GitHub nachsehen, welche Versionen es schon gibt: Eine schon
   veröffentlichte Version wird abgelehnt, bei einer älteren wird gefragt,
6. „Jetzt veröffentlichen?“ fragen, den Inhalt der Zip-Datei als neuen
   Commit „Janus <Version>“ hochladen und die Versionsmarke setzen,
7. warten, bis GitHub `.run`, `.deb`, `.rpm`, Zip und `SHA256SUMS` gebaut
   hat – jede Minute eine Meldung, am Ende die Adresse des Releases oder die
   letzten Zeilen des Fehlers.

Ob daraus eine **Vorabversion** oder eine **fertige Version** wird, steht in
der Versionsnummer: alles mit Bindestrich (`1.0.0-beta.21`, `1.0.0-rc.1`)
ist eine Vorabversion, `1.0.0` oder `1.2.3` eine fertige Version. Ältere
Versionen lassen sich der Reihe nach veröffentlichen (erst die Zip von Beta
11, dann 12, …).

Das Skript arbeitet in einer eigenen Kopie des Repositorys unter
`~/.local/share/janus/publish`; dein Projektordner bleibt unberührt.
Optionen: `-v 1.0.0` setzt vorher eine andere Version (`Cargo.toml`,
`Cargo.lock`, Dateinamen in den READMEs), `-r besitzer/name` ein anderes
Repository, `-n` Trockenlauf, `-y` keine Rückfragen, `-W` nicht warten,
`-l de|en` Sprache. Das Skript lässt sich von überall starten, auch als
`bash ~/Downloads/publish.sh …`.

## Optionen beim Start (kurz und lang)

Janus braucht normalerweise keine Optionen. Für Sonderfälle gibt es jede
Option kurz (ein Strich, ein Buchstabe) und lang:

| Kurz | Lang                         | Wirkung                                    |
|------|------------------------------|--------------------------------------------|
| -d   | --log [DATEI]          | Protokoll zur Fehlersuche (Debug)          |
| -b N | --braille N                  | simulierte Braillezeile mit N Zellen       |
| -s   | --sim                        | Simulation ohne Desktop                    |
| -D   | --demo                       | fester Ablauf in der Simulation            |
| -B   | --backend NAME               | atspi, console, uia oder sim               |
| -t   | --no-keyboard             | globale Tastatur nicht verwenden           |
| -n   | --no-grab             | Tastatur nur mitlesen                      |
| -f   | --no-window-tracking     | aktives Fenster nicht beobachten           |
| -a   | --no-alt-tab               | Alt+Tab dem Desktop überlassen             |
| -w   | --no-wine-bridge         | Wine-Programme nicht auslesen              |
| -k   | --sound-theme NAME            | Klangthema wählen                          |
| -r   | --role-sounds MODUS          | ersetzen, zusaetzlich, aus                 |
| -q   | --no-sounds              | ohne Töne                                  |
| -K   | --sound-themes                | Klangthemen auflisten                      |
|      | --sound-test (--klangtest)    | mit jedem Abspielprogramm einen Ton spielen |
|      | --player NAME                 | Abspielprogramm: automatisch, aplay, pw-play, paplay |
| -c   | --console                    | Sprache nur auf der Konsole                |
| -g   | --login-screen          | Betrieb im Anmeldebildschirm               |
| -p   | --while-pid PID                | beenden, wenn dieser Prozess endet         |
| -u   | --exercises                  | Übungen starten                            |
|      | --voice-status               | zeigen, was die Spracheingabe findet       |
| -E   | --no-extensions              | ohne Erweiterungen starten                 |
| -U   | --update                     | Janus aktualisieren (Downloads oder GitHub) |
| -x   | --send BEFEHL                | Befehl an das laufende Janus schicken (auch über SSH) |
| -R   | --remote                     | Fernsteuerung im Terminal                  |
| -V   | --version                    | Version                                    |
| -h   | --help                       | Hilfe                                      |

Kurzoptionen ohne Wert lassen sich zusammenfassen (`janus -dq` = Protokoll
und keine Töne), Werte lassen sich direkt anhängen (`janus -b40`). Die
langen Optionen sind englisch; die früheren deutschen (`--protokoll`,
`--konsole`, `--keine-tastatur` …) gehen weiter.
Auch die Skripte haben Kurzformen: `install.sh -y -n -s -u`,
`update.sh -n`, `build-run.sh -o`.

## Installationsdatei für alle Linux-Distributionen (.run)

Die einfachste Art: eine einzige Datei, die auf jeder Distribution läuft.

```sh
sh janus-1.0.0-rc.1-linux-x86_64.run
```

Als normaler Benutzer starten, nicht mit sudo; der Installer fragt selbst nach
dem Passwort (sudo oder doas). Die Datei

* fragt zuerst nach der Sprache (1 = Deutsch, 2 = English); alle Meldungen
  kommen dann in dieser Sprache, und Janus selbst spricht danach auch so
  (die Sprachzeile in `~/.config/janus/settings.ini` wird gesetzt, der Rest
  einer vorhandenen Datei bleibt). Fest vorgeben: `-l de` bzw. `-l en`,
* prüft ihre Prüfsumme (beschädigte Downloads fallen sofort auf),
* erkennt die Paketverwaltung und installiert die nötigen Pakete:
  apt (Debian, Ubuntu, Mint), dnf/yum (Fedora, RHEL, Alma, Rocky),
  zypper (openSUSE), pacman (Arch, Manjaro), apk (Alpine), xbps (Void),
  eopkg (Solus); fehlt ein Paket unter einem Namen, geht es trotzdem weiter,
* installiert die mitgelieferten fertigen Programme, wenn sie auf dem System
  laufen (sie brauchen glibc 2.39 oder neuer, z. B. Mint 22, Ubuntu 24.04,
  Fedora 40, aktuelles Arch),
* baut Janus sonst aus dem mitgelieferten Quellcode (ältere Systeme, Alpine
  mit musl, ARM-Rechner); Rust richtet sie dafür über rustup ein oder, wenn
  man das nicht möchte, aus den Paketen der Distribution,
* kommt auch ohne systemd und udev zurecht (Alpine, Void).

Weitere Optionen: `-y`/`--yes` (keine Rückfragen), `-n`/`--dry-run` (nur
zeigen), `-s`/`--build` (immer aus dem Quellcode), `-x`/`--extract
ORDNER`, `-i`/`--info` (Inhalt und Prüfsumme), `-k`/`--keep`,
`-l`/`--language de|en`, `-h`. Die deutschen Namen (`--ja`, `--trocken` …)
gehen auch. Die Paketverwaltung lässt sich
mit `JANUS_PAKETVERWALTUNG=pacman sh janus-….run` vorgeben.

Entfernen: `/usr/local/share/janus/scripts/uninstall.sh` (siehe
„Entfernen“ weiter unten).
Eine neue Fassung installiert man einfach mit der neuen .run-Datei. Ist Janus
schon installiert, fragt der Installer nach der Sprache „Janus von 1.0.0-beta.21
auf 1.0.0-rc.1 aktualisieren?“. Bei derselben oder einer älteren Fassung
warnt er und fragt mit „nein“ als Vorgabe.

Die .run-Datei selbst bauen (im Projektordner):

```sh
./scripts/build-run.sh
```

Sie landet in `dist/`. Sind rustup und mingw installiert, ist die Wine-Brücke
gleich dabei; sonst baut der Installer sie auf dem Zielrechner, wenn dort
rustup und mingw vorhanden sind.

## Pakete: .deb und .rpm

Neben der .run-Datei gibt es Janus als Paket. Die Pakete installieren nach
`/usr` (die .run-Datei und `install.sh` nach `/usr/local`):

```bash
sudo apt install ./janus_1.0.0~rc.1_amd64.deb      # Debian, Ubuntu, Mint
sudo dnf install ./janus-1.0.0~rc.1-1.x86_64.rpm   # Fedora, RHEL, Alma, Rocky
sudo zypper install ./janus-1.0.0~rc.1-1.x86_64.rpm  # openSUSE
```

Die Paketverwaltung holt Speech Dispatcher, AT-SPI und GTK 3 von selbst und
empfiehlt espeak-ng, BRLTTY und Wine. Wer mit `sudo` installiert, kommt
gleich in die Gruppen `input` (globale Tastatur) und `brlapi` (Braille);
danach einmal ab- und wieder anmelden. Die Regel für `/dev/uinput` und das
Laden des Moduls bringt das Paket mit. Entfernen: `sudo apt remove janus`
bzw. `sudo dnf remove janus`. Die Versionsnummer schreibt sich dort
`1.0.0~rc.1`; die Tilde sorgt dafür, dass eine Vorabversion vor 1.0.0 einsortiert
wird.

Selbst bauen:

```bash
./scripts/build-packages.sh        # .deb und .rpm nach dist/
./scripts/build-packages.sh -d     # nur .deb
./scripts/build-packages.sh -r     # nur .rpm
./scripts/build-packages.sh -o     # schon gebaute Programme nehmen
./scripts/build-packages.sh -w     # Wine-Brücke gar nicht erst bauen
./scripts/build-packages.sh -m     # abbrechen, wenn die Wine-Brücke fehlt
```

Die Wine-Brücke kommt mit ins Paket, wenn sie sich bauen lässt; sonst wird
das Paket ohne sie gebaut, und Janus bietet beim ersten Windows-Programm
an, sie nachzuinstallieren (siehe unten). Zum Mitbauen einmal einrichten:

```bash
sudo apt install mingw-w64            # Fedora: sudo dnf install mingw64-gcc
rustup target add x86_64-pc-windows-gnu
```

Mit `-m` bricht das Skript ab, wenn das fehlt (so baut es der
GitHub-Release-Ablauf).

Für .deb braucht es `dpkg-deb` (auf Debian, Ubuntu und Mint immer da), für
.rpm `rpmbuild` (Mint/Ubuntu: `sudo apt install rpm`, Fedora:
`sudo dnf install rpm-build`). Beim Veröffentlichen auf GitHub baut der
Release-Ablauf .run, .deb und .rpm automatisch mit Wine-Brücke.

Bitte nur eine Art von Installation benutzen: Liegt noch eine aus der
.run-Datei in `/usr/local`, hat sie Vorrang; das Paket weist darauf hin.

## Schnell installieren (Linux Mint / Ubuntu / Debian)

Ein Skript erledigt alles: Pakete, Rust, Bauen, Klangthema und die Rechte
für die globale Tastatur. Als normaler Benutzer starten, nicht mit sudo:

```sh
cd janus
./scripts/install.sh
```

Optionen: `--yes` (keine
Rückfragen), `--dry-run` (nur zeigen, was passieren würde),
`--uninstall` (alles wieder entfernen, wie `uninstall.sh`). Das Skript legt auch einen
Eintrag im Startmenü an (Barrierefreiheit, Janus Screenreader) und fragt,
ob Janus bei jeder Anmeldung starten soll. Danach einmal ab- und wieder
anmelden, dann einfach:

```sh
janus
```

Ohne Optionen wählt Janus selbst: AT-SPI für Linux-Programme, globale
Tastatur, Klangthema "standard", Speech Dispatcher und die Erkennung von
Wine-Programmen. Optionen braucht man nur, wenn man etwas anders haben will
(`janus --help`).

### Janus im Anmeldebildschirm

Janus kann schon im Anmeldebildschirm sprechen (LightDM, wie bei Linux Mint),
sodass du dich ohne Orca anmelden kannst:

```sh
./scripts/login-screen.sh on        # deutsch geht auch: einschalten
```

Danach einmal abmelden oder neu starten. Janus spricht dann im
Anmeldebildschirm, die Janus-Taste und alle Befehle funktionieren dort wie
gewohnt, Passwortfelder sagen nur "Stern" und die Anzahl der Zeichen. Nach
dem Anmelden beendet sich dieser Janus von selbst und gibt die Tastatur frei.

So funktioniert es: LightDM startet den Anmeldebildschirm über ein kleines
Startskript (`greeter-wrapper`). Janus hängt sich dort ein und startet
Janus im Hintergrund. Gab es schon ein solches Startskript (bei Mint startet
es den D-Bus des Anmeldebildschirms), wird es weiter benutzt. Das Startskript
startet den Anmeldebildschirm **immer**, auch wenn mit Janus etwas nicht
stimmt. Der Benutzer des Anmeldebildschirms (`lightdm`) kommt dafür in die
Gruppe `input`.

```sh
./scripts/login-screen.sh status        # an oder aus, letzte Meldungen
./scripts/login-screen.sh off       # oder: ausschalten
```

**Notfall**, falls der Anmeldebildschirm einmal nicht kommt: Strg+Alt+F3,
auf der Konsole anmelden und eingeben:

```sh
sudo rm /etc/lightdm/lightdm.conf.d/90-janus.conf
sudo systemctl restart lightdm
```

Ist im Anmeldebildschirm zusätzlich Orca eingeschaltet
(`screen-reader=true` in `/etc/lightdm/slick-greeter.conf`), sprechen beide;
das Skript weist darauf hin. Bei GDM (GNOME) geht das bisher nicht.

### Aktualisieren

**Der einfachste Weg:** im Startmenü **Janus aktualisieren** (oder im
Terminal `janus --update`). Der Updater

1. sieht nach, wie Janus installiert ist (.deb, .rpm oder .run) und welche
   Fassung läuft,
2. sucht eine neuere Datei derselben Art im Ordner **Downloads** – also
   einfach die neue `janus_…_amd64.deb` herunterladen – und in den Releases
   des **GitHub-Repositorys** `wolfruht/janus` (Betas eingeschlossen; ein
   anderes lässt sich im Register Allgemein eintragen),
3. fragt „Janus von 1.0.0-beta.21 auf 1.0.0-rc.1 aktualisieren?“,
4. lädt bei GitHub herunter und prüft die Prüfsumme (`SHA256SUMS` im
   Release; stimmt sie nicht, wird nichts installiert),
5. installiert mit `apt` (bzw. `dnf`, `zypper` oder dem .run-Installer) –
   die Paketverwaltung fragt nach deinem Passwort –
6. und startet Janus auf Wunsch neu. Einstellungen und Erweiterungen bleiben.

`janus --update --check` schaut nur nach, `--yes` fragt nichts. Beim Start
sieht Janus nach ein paar Sekunden selbst nach und sagt zum Beispiel
„Janus 1.0.0-rc.2 liegt im Ordner Downloads. Aktualisieren: Startmenü,
Janus aktualisieren.“ Abschalten im Register Allgemein („Beim Start nach
neuen _Versionen sehen“) oder in `settings.ini`:

```ini
[Aktualisierung]
repository = wolfruht/janus
beim_start_pruefen = ja
```

`repository = keins` heißt: nur in Downloads suchen, nie ins Internet.
Ein leerer Wert bedeutet das offizielle Repository `wolfruht/janus`.
Fürs Internet braucht der Updater `curl`.

**Aus dem Projektordner** (wer Janus aus dem Quellcode gebaut hat):

```sh
./scripts/update.sh ~/Downloads/janus.zip
```

Das Skript übernimmt die neue Fassung aus der Zip-Datei (der alte Ordner
bleibt als `janus.vorher` erhalten), baut Janus und die Wine-Brücke neu und
ersetzt die installierten Dateien. Pakete, Rust und die Rechte für die
Tastatur bleiben unangetastet. Läuft Janus gerade, wird es kurz beendet und
danach wieder gestartet. Ohne Zip-Datei baut das Skript einfach den
vorhandenen Ordner neu (oder holt bei einem Git-Repository vorher die
neueste Fassung). `--trocken` zeigt, was passieren würde; `janus --version`
zeigt die installierte Fassung.

Wie der Installer fragt das Skript zuerst nach der Sprache (Vorgabe: die in
Janus eingestellte) und dann „Janus von … auf … aktualisieren?“. Ist es
dieselbe oder eine ältere Fassung, warnt es und fragt mit „nein“ als Vorgabe;
so landet nicht aus Versehen dieselbe Fassung noch einmal auf dem Rechner.
`-y` bzw. `--yes` fragt nichts, `-l de` / `-l en` legt die Sprache fest.

### Entfernen

```sh
./scripts/uninstall.sh                         # aus dem Projektordner
/usr/local/share/janus/scripts/uninstall.sh    # nach der .run-Datei
/usr/share/janus/scripts/uninstall.sh          # nach dem Paket
```

Das Skript erkennt selbst, wie Janus installiert ist: als Paket (.deb/.rpm,
dann über die Paketverwaltung), aus der .run-Datei bzw. `install.sh`
(`/usr/local`) oder beides. Es entfernt auch eine nachinstallierte
Wine-Brücke und den automatischen Start. Die Einstellungen in
`~/.config/janus` bleiben, damit eine neue Installation sie wieder findet;
`--settings` löscht sie mit. Weitere Schalter: `-y`/`--yes`,
`-n`/`--dry-run`, `-l de|en`.

### Englische Dateinamen (ab 1.0.0-beta.7)

Alle Dateinamen sind englisch, weil Englisch die Ausgangssprache ist:
`install.sh` (früher `installieren.sh`), `update.sh` (`aktualisieren.sh`),
`uninstall.sh` (neu), `build-run.sh` (`run-datei-bauen.sh`),
`build-packages.sh` (`pakete-bauen.sh`), `login-screen.sh`
(`anmeldebildschirm.sh`), `install-wine-bridge.sh`, das Einstellungsprogramm
`janus-settings` (`janus-einstellungen`), die Menüeinträge
`janus-settings.desktop`, `janus-exercises.desktop` und
`janus-wine-bridge.desktop`, der Ordner der Klangthemen `sound-themes`
(`klangthemen`) und die Töne (`role-button.wav` statt `rolle-schalter.wav`).
`update.sh` und die .run-Datei räumen die alten Namen beim Aktualisieren weg.
Was weiter geht: die deutschen langen Optionen, deutsche Tonnamen in
eigenen Klangthemen, der Ordner `klangthemen` und die alte Datei
`einstellungen.ini`.

Wer lieber Schritt für Schritt vorgeht, findet alles im nächsten Abschnitt.

## Kompilieren unter Linux Mint / Ubuntu / Debian

### 1. Rust installieren (falls noch nicht da)

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Janus braucht Rust 1.75 oder neuer. Prüfen mit `rustc --version`.

### 2. Systempakete

```sh
sudo apt install build-essential speech-dispatcher at-spi2-core
```

`at-spi2-core` ist auf Linux Mint normalerweise schon installiert, weil Orca
es auch braucht.

Für eine Braillezeile muss `brltty` installiert sein (auf Mint meist schon
da) und du musst in der Gruppe `brlapi` sein. Das Installationsskript erledigt
beides.

### 3. Bauen

Im Ordner `janus`:

```sh
cargo build --release
```

Das fertige Programm liegt danach unter `target/release/janus`.

Braille braucht keine Bauoption und keine C-Bibliothek: Janus spricht das
BrlAPI-Protokoll von BRLTTY selbst, in reinem Rust. Nur BRLTTY muss
installiert sein, weil es die Treiber für die Braillezeilen mitbringt.

### 4. Testen

```sh
cargo test --workspace
```

Es sollten alle Tests mit "ok" durchlaufen.

### 5. Ausprobieren

Festen Ablauf abspielen (spricht über Speech Dispatcher, falls er läuft):

```sh
cargo run --release -- --demo
```

Nur Text auf der Konsole, mit simulierter 40er-Braillezeile:

```sh
cargo run --release -- --demo --console
```

Interaktiv selbst steuern:

```sh
cargo run --release -- --sim
```

Dann Befehle eintippen und mit Enter bestätigen, zum Beispiel `tab`,
`leer`, `alttab`, `f`, `n`, `e`, `a`. Mit `h` kommt die Hilfe, mit `q`
beendet man. Die Simulation enthält eine Windows-Anwendung unter Wine
(Dialog "Speichern unter"), eine GTK-Anwendung (Dateiliste) und eine
Webseite in Firefox.

Echte Tasten spielst du mit `#` davor nach, genau so, als kämen sie von der
Tastatur: `#down`, `#h`, `#shift+h`, `#k`, `#enter`, `#esc`,
`#janus+space`. `janus` steht für die Feststelltaste. So lässt sich auch der
Lesemodus in der Konsole ausprobieren: zweimal `alttab` bis Firefox, dann
`#down`, `#k`, `#2` …

Weitere Optionen: `janus --help`.

### Speech Dispatcher läuft nicht?

Janus sucht den Socket unter
`$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`. Starten mit:

```sh
speech-dispatcher -d
```

Findet Janus ihn nicht, schreibt es den Text auf die Konsole.

### Echte Linux-Programme vorlesen

```sh
cargo run --release
```

(Installiert einfach `janus`. Ohne Optionen ist das der normale Betrieb.)

Janus verbindet sich mit dem Accessibility-Bus, schaltet die
Barrierefreiheit der Programme ein (wie Orca) und meldet
"Janus bereit, N Anwendungen gefunden". Wechselst du danach mit Alt+Tab in
ein anderes Programm, sagt Janus Anwendung, Fenster und das fokussierte
Element an. Meldet ein Programm beim Fensterwechsel nur „Fenster aktiviert“
und keinen Fokus, sucht Janus das fokussierte Element im Fenster selbst.
Unter MATE (Fenstermanager Marco) liest Janus beim Tabben mit gedrückter
Alt-Taste den Namen des gewählten Fensters vor und zeigt ihn auf der Zeile.

Wichtig für den Test:

* **Orca vorher ausschalten** (Super+Alt+S), sonst sprechen beide.
* Mit `--no-keyboard` tippst du die Janus-Befehle (`f`, `t`, `#down` …) im
  Terminal ein, in dem Janus läuft; sonst funktionieren sie in jedem
  Programm (siehe „Globale Tastatur“).
* `--console` zeigt alles als Text, falls du die Ausgabe mitlesen willst.

Getestet ist das Backend mit einem echten `dbus-daemon` und einer
nachgebauten AT-SPI-Anwendung:

```sh
./scripts/test-atspi.sh
```

Das braucht keinen Desktop und zeigt Fokus, Objektnavigation, Aktivieren
eines Kontrollfelds und den Lesemodus auf einer kleinen Webseite (Laden,
Pfeiltasten, K, B, Umschalt+H, Link öffnen).

**Was das Linux-Backend kann:** Anwendungen und Fenster einlesen,
Fokuswechsel mit Umgebung (Vorfahren, Geschwister, Kinder werden
nachgeladen), Zustände (aktiviert, erweitert, nicht verfügbar …),
Namensänderungen, Werte von Eingabefeldern, Reglern und
Fortschrittsanzeigen, Terminal-Ausgabe, Ansagen der Anwendungen (z. B.
Benachrichtigungen), neue und beendete Programme, Aktivieren
(`DoAction`) und Fokus setzen (`GrabFocus`).

Außerdem: **Textcursor** (Zeichen, Wort oder Zeile beim Bewegen, z. B. in
LibreOffice und Eingabefeldern), **Tastaturecho** (getippte und gelöschte
Zeichen), **Listen, Bäume und Tabellen** (Pfeiltasten in Caja, PCManFM:
das "aktive Kind" bzw. der ausgewählte Eintrag wird angesagt, Zellen mit
ihrem Text) und **Registerkarten**.

**Was noch fehlt:** Tabellen-Navigation nach Zeilen und Spalten mit
Spaltenköpfen, Menüs in Wine-Programmen, Alles-Lesen.

### Braillezeile

Braille ist immer dabei: Janus verbindet sich selbst mit BRLTTY (eigene
BrlAPI-Umsetzung in Rust, ohne libbrlapi).
Beim Start steht dann „Braille: BRLTTY“. Steht dort „keine“, fehlt das Paket
`brltty`. Kommt nichts auf der Zeile an, bist du vermutlich noch nicht in der
Gruppe `brlapi` (prüfen mit `id`; nach dem Hinzufügen einmal ab- und anmelden).
Janus meldet sich bei BRLTTY für die ganze grafische Sitzung an (wie Orca),
nicht nur für das Terminal, aus dem es gestartet wurde.

**Tasten der Braillezeile:**

| Taste (wie in BRLTTY benannt)  | Wirkung in Janus                                     |
|--------------------------------|------------------------------------------------------|
| Zeile hoch / runter            | Lesemodus: Zeile für Zeile; sonst Objekt für Objekt  |
| Fenster links / rechts (ganz oder halb) | Zeile weiterblättern                        |
| Anfang / Ende (TOP, BOT)       | Lesemodus: Anfang bzw. Ende des Dokuments            |
| Cursor (HOME), Zurück (RETURN) | Navigator zurück zum Fokus                           |
| Routing-Taste                  | Textfeld: Cursor an diese Stelle; Lesemodus: Element dort aktivieren; sonst aktivieren |
| Braille-Tastatur (Punkte)      | Text wird ins Programm eingegeben                    |
| Eingabe, Rücktaste, Tab, Escape, Pfeile, Pos1, Ende, Bild auf/ab, Einfügen, Entf, F1–F12 | gehen ans Programm, auch mit Umschalt, Strg, Alt, Super |

Alle anderen Tasten der Zeile (z. B. das Einstellungsmenü von BRLTTY)
behält BRLTTY selbst; Janus meldet bei BRLTTY nur die Tasten an, mit denen
es etwas anfängt. Sondertasten von der Zeile brauchen die globale Tastatur
von Janus (sie gehen über die virtuelle Tastatur). Getippter Text geht über
AT-SPI und folgt der eingestellten Tastaturbelegung (unter X11). Strg oder
Alt zusammen mit einem Buchstaben von der Braille-Tastatur gibt vorerst nur
den Buchstaben ein.

Technisch: Ein eigener Thread wartet blockierend auf die Verbindung zu
BRLTTY und reicht jedes Paket sofort an die Hauptschleife weiter; nichts
wird im Takt abgefragt, nichts verworfen. Tasten, die schon während des
Verbindungsaufbaus kommen, werden danach gemeldet. Das Schreiben auf die
Zeile hat eine Zeitgrenze von zwei Sekunden, damit ein hängendes BRLTTY
nie die Sprache aufhält.

In Eingabefeldern, Textdokumenten und im Terminal zeigt die Zeile die
aktuelle Textzeile mit Cursor (Eingabefelder mit ihrer Beschriftung davor,
z. B. „Dateiname: brief.txt“). Der Ausschnitt springt mit, wenn der Cursor
über den Rand läuft. Passwortfelder zeigen nur Sternchen.

In Dateilisten und anderen Tabellen sagt Janus beim Auswählen die ganze
Zeile einmal an, den Namen zuerst (z. B. „brief.txt, Text, 2 KiB, gestern“),
auch wenn das Programm jede Spalte einzeln meldet. USB-Braillezeilen startet Ubuntu/Mint selbst: Sobald die Zeile
angesteckt ist, startet udev eine eigene BRLTTY-Instanz. Ein zusätzlich
eingeschalteter `brltty.service` führt zu zwei BRLTTY, die sich um die Zeile
streiten, sich beenden und ständig neu starten. Ältere Janus-Fassungen haben
ihn eingeschaltet; ausschalten mit:

```sh
sudo systemctl disable --now brltty.service
```

und die Zeile einmal ab- und wieder anstecken (oder neu starten). Nur bei
einer seriellen Zeile braucht man den Dienst. Janus verbindet sich von
selbst wieder, wenn BRLTTY neu startet oder die Zeile kurz weg ist.

Prüfen, was läuft: `systemctl list-units 'brltty*'` und
`journalctl -b -u 'brltty*' -n 40`.

### Orca startet mit?

Janus schaltet die Barrierefreiheit der Programme ein (`IsEnabled`), aber
nicht mehr den Desktop-Schalter "Screenreader eingeschaltet" – über den
startet Cinnamon Orca. Hat eine ältere Janus-Fassung ihn schon gesetzt, einmal
zurücksetzen (Janus weist beim Start darauf hin):

```sh
gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled false
gsettings set org.cinnamon.desktop.a11y.applications screen-reader-enabled false
```

### Chromium, Chrome, Edge und Electron-Programme

Seit 1.0.0-beta.14 liest Janus Chromium-basierte Programme **ohne**
`--force-renderer-accessibility`: Chromium, Google Chrome, Microsoft Edge,
Brave, Vivaldi, Opera und Electron-Programme wie VS Code, Discord oder
Signal. Chromium baut den Barrierefreiheitsbaum der Webinhalte erst, wenn
ein Screenreader danach fragt; Janus fragt einmal je Programm, sobald er es
sieht (mit denselben Aufrufen wie Orca). Beim ersten Mal dauert es dadurch
einen kleinen Moment.

Nur wenn ein Chromium-Programm trotzdem keine Webinhalte zeigt (etwa mit
`--disable-renderer-accessibility` im Startbefehl), es einmal mit
`--force-renderer-accessibility` starten und uns sagen, welches Programm es
war.

### Fehlersuche: Protokoll

Wenn ein Programm nicht richtig gelesen wird:

```sh
janus --log
```

Janus schreibt dann alles, was die Programme melden, und alles, was es
daraufhin sagt, nach `~/janus-log.txt`. Tastendrücke werden nicht
mitgeschrieben; Texte auf dem Bildschirm aber schon, also nichts Vertrauliches
öffnen, solange das Protokoll läuft.

Tests ohne Desktop: `./scripts/test-atspi.sh` (Fokus, Lesemodus),
`./scripts/test-list-text.sh` (Textcursor, Echo, Dateiliste, Register).

### Globale Tastatur

Die globale Tastatur ist von selbst an (abschalten mit `--no-keyboard`).
Janus liest die Tastatur direkt (über evdev, geht unter X11 und
Wayland), fängt seine eigenen Befehle ab und reicht alles andere über eine
virtuelle Tastatur an die Programme weiter.

**Einmalig einrichten** (danach einmal ab- und wieder anmelden):

```sh
sudo usermod -aG input $USER
echo 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' \
  | sudo tee /etc/udev/rules.d/99-janus-uinput.rules
echo uinput | sudo tee /etc/modules-load.d/janus-uinput.conf
sudo udevadm control --reload-rules
```

**Tastaturen kommen und gehen:** Abgesteckte, schlafende oder nach dem
Ruhezustand neu angemeldete Tastaturen (auch Bluetooth und virtuelle
Tastaturen anderer Programme) nimmt Janus von selbst wieder auf; neue
Tastaturen findet er innerhalb von zwei Sekunden. „Tastatur getrennt“ sagt
er nur, wenn mehrere Sekunden lang gar keine Tastatur mehr da ist, und
„Tastatur wieder da“, sobald eine zurückkommt.

**Sicherheitsnetz:** Janus fängt die Tastatur nur ab, wenn die virtuelle
Tastatur funktioniert. Schlägt das Weiterreichen fehl, gibt Janus die
Tastatur sofort frei. Endet Janus, gibt der Kernel sie automatisch frei.
Zum Beenden: **Janus+Q** oder Strg+C im Terminal. Wer erst nur mitlesen
will: `--no-grab` (dann kommen Janus-Befehle allerdings
auch beim Programm an).

**Janus-Taste** ist die **Feststelltaste** oder **Einfügen**. Zweimal schnell
drücken schaltet wie gewohnt die Großschreibung bzw. Einfügen um.

| Taste                    | Wirkung                                   |
|--------------------------|-------------------------------------------|
| Janus + Tab              | Fokus vorlesen                            |
| Janus + T                | Fenstertitel                              |
| Janus + Pfeil hoch       | aktuelle Zeile (Lesemodus) bzw. Fokus     |
| Janus + Pfeil rechts/links | nächstes / voriges Objekt               |
| Janus + Umschalt + Pfeil runter | mit dem Objekt interagieren        |
| Janus + Umschalt + Pfeil hoch | Interaktion beenden (sonst Elternobjekt) |
| Janus + Pfeil runter     | erstes Kindobjekt                         |
| Janus + Rücktaste        | Navigator zum Fokus                       |
| Janus + Eingabe          | Navigatorobjekt aktivieren                |
| Janus + Leertaste        | Lesemodus → Fokusmodus; aus dem Fokusmodus Bereich für Bereich bis zum ganzen Dokument und Fenster, dann Fokusmodus |
| Janus + Umschalt + Leertaste | zurück zum nächstkleineren Bereich |
| Janus + Strg + Leertaste | Lesemodus sofort fürs ganze Dokument bzw. Fenster, alles vorlesen |
| Janus + B                | Lesemodus beim Öffnen an/aus (wird gespeichert); B wie „Beim Öffnen“ / „Browse“ |
| Janus + F1               | kontextbezogene Hilfe: was kann ich hier tun? |
| Janus + P                | Position: wo liegt das Element im Fenster? („oben links“) |
| Janus + K                | Tastaturhilfe an/aus: Tasten nur beschreiben |
| Janus + E                | Einführung mit Übungen |
| Janus + V                | Sprachbefehl (V wie „Voice“, englisch für Stimme), nochmal: Zuhören beenden |
| Janus + Umschalt + V     | in das Eingabefeld diktieren |
| Janus + Strg + V         | Spracherkennung wechseln (Vosk / Whisper) |
| Janus + F12              | Uhrzeit, mit Umschalt das Datum |
| Janus + F5               | Puffer des Lesemodus neu aufbauen         |
| Janus + Bild auf/ab      | Braillezeile blättern                     |
| Janus + H                | Hilfe                                     |
| Janus + Q                | Janus beenden                             |
| Strg                     | Sprache anhalten                          |

Die Tasten sind in beiden Sprachen dieselben; die Sprache ändert nur, was
Janus sagt. Die Buchstaben folgen dem englischen Wort (T = Title, H = Help,
K = Keyboard help, E = Exercises, P = Position, B = Browse mode on open,
Q = Quit; J wie bei JAWS), und jede Kombination hat genau eine Bedeutung.
Das prüfen automatische Tests, ebenso die Tastenkürzel im
Einstellungsfenster (je Sprache und Register ohne Doppelbelegung).

### Windows-Programme in Wine (Wine-Brücke)

Janus liest auch Windows-Programme, die unter Wine laufen – ohne dass du
etwas einstellen musst:

1. Janus beobachtet, welches Fenster vorne ist (über X11). Ein Wine-Programm
   erkennt es an der Fensterklasse (`notepad.exe`), am Prozess
   (`wine64-preloader`) oder an der Kommandozeile (`….exe`), also auch bei
   Proton.
2. Kommt ein Wine-Programm nach vorne, startet Janus in dessen
   Wine-Umgebung (`WINEPREFIX`) das kleine Windows-Programm
   `janus-wine-bridge.exe` – einmal pro Umgebung.
3. Die Brücke liest dort die Fenster und Steuerelemente aus und schickt sie
   über eine lokale Verbindung an Janus. Ab dann geht alles wie bei
   Linux-Programmen: Fokus, Objektnavigation, Janus+Eingabe zum Aktivieren,
   Rollentöne, Braille.

**Was die Brücke lesen kann:** die Standard-Steuerelemente von Windows, die
Wine selbst zeichnet – Schalter, Kontrollfelder, Auswahlschalter,
Eingabefelder (mit Beschriftung davor als Name, Passwörter geschützt),
Ausklapplisten, Listen mit ihren Einträgen, Schieberegler,
Fortschrittsanzeigen, Beschriftungen, Gruppen, Fenster und Dialoge. Das
deckt viele klassische Windows-Programme und Dialoge ab.

**Was noch nicht geht:** Menüs, Listenansichten mit Spalten (SysListView32),
Baumansichten, Registerkarten-Texte und Programme mit eigenen
Steuerelementen (Delphi, Qt, Electron, Spiele). Dafür kommt als Nächstes
MSAA/UI Automation in die Brücke.

**Sicherheit:** Die Verbindung läuft nur über `127.0.0.1` und ist mit einem
zufälligen Schlüssel geschützt, den nur Janus und die von ihm gestartete
Brücke kennen (`$XDG_RUNTIME_DIR/janus/bridge`, nur für dich lesbar).

**Bauen:** Das Installationsskript baut die Brücke mit (`mingw-w64` und das
Rust-Ziel `x86_64-pc-windows-gnu`) und legt sie nach
`/usr/local/lib/janus/`. Von Hand:

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge
```

Janus findet die Brücke dann auch direkt im `target`-Ordner. Von Hand
starten geht ebenfalls: `wine janus-wine-bridge.exe` (Janus muss laufen).
Protokoll der Brücke: `$XDG_RUNTIME_DIR/janus/bridge-*.log`.

**Ohne Wine ausprobieren:**

```sh
xvfb-run -a ./scripts/test-wine-bridge.sh
```

Das startet einen virtuellen X-Server, ein nachgebautes Wine-Fenster und
eine Brücke mit nachgebauten Windows-Steuerelementen (Dialog "Speichern
unter"). Janus läuft dabei ohne Optionen, liest den Dialog vor, schaltet ein
Kontrollfeld über die Brücke um und folgt dem Fokus in eine Liste.

Ist keine Brücke verbunden, sagt Janus beim Wechsel "notepad,
Windows-Programm, …" und bei Janus+Tab, dass der Inhalt noch nicht lesbar
ist. Startet man die **Windows-Fassung** von Janus selbst unter Wine, merkt
sie das (über `wine_get_version`) und rät, Janus unter Linux zu starten.

### Wine-Brücke nachinstallieren und einstellen

Seit 1.0.0-beta.21 hat die Wine-Brücke ein **eigenes Paket**: Jedes
GitHub-Release enthält `janus-wine-bridge_<Version>_amd64.deb`,
`janus-wine-bridge-<Version>-1.x86_64.rpm` und die blanke
`janus-wine-bridge-<Version>.exe`. Das Paket legt nur
`/usr/lib/janus/janus-wine-bridge.exe` ab und braucht das Paket `janus`:

```bash
sudo apt install ./janus-wine-bridge_1.0.0~rc.1_amd64.deb   # Debian, Ubuntu, Mint
sudo dnf install ./janus-wine-bridge-1.0.0~rc.1-1.x86_64.rpm # Fedora
```

(GitHub macht aus der Tilde in den Dateinamen einen Punkt.) Die Pakete selbst
bauen: `./scripts/build-bridge-packages.sh` (braucht mingw und das
Rust-Ziel `x86_64-pc-windows-gnu`; `-e datei.exe` nimmt eine fertige Brücke;
`build-packages.sh -m` baut sie zusammen mit Janus).

**Suchen muss man dafür nichts:** Öffnest du das erste Windows-Programm ohne
Brücke, sagt Janus „Windows-Programm erkannt. Die Wine-Brücke fehlt noch …“
und öffnet eine kurze Frage:

* **Jetzt installieren** (Alt+J, auch Eingabetaste): Ein Terminal öffnet
  sich und holt die fertige Brücke passend zu deiner Janus-Version – aus dem
  Download-Ordner (`janus-wine-bridge…`.deb/.rpm/.exe) oder aus dem
  GitHub-Release, mit Prüfsumme. Nur wenn es keine gibt, baut es die Brücke
  aus dem Quellcode (holt dafür mingw und rustup, dauert einige Minuten).
  Dabei fragt es nach deinem Passwort. Danach wechselst du einfach wieder
  ins Windows-Programm, Janus startet die Brücke von selbst.
* **Später** (Alt+S): Janus fragt beim nächsten Start von Janus wieder.
* **Nicht mehr fragen** (Alt+W): abschalten; wieder einschalten im Register
  **Wine** mit „Installation anbieten, wenn die Brück_e fehlt“.

Den Quellcode der Brücke bringt das Paket mit (`/usr/share/janus/source`,
nur Kern und Brücke, etwa 450 KB); gebaut wird in
`~/.cache/janus/bridge-source`. Von Hand geht es genauso, als normaler
Benutzer:

```bash
/usr/share/janus/scripts/install-wine-bridge.sh
```

Ohne Angabe holt das Skript (deutsch und englisch) zuerst die fertige
Brücke wie oben beschrieben; `-b`/`--bauen` baut gleich. Es nimmt auch
einen Projektordner, die `janus.zip` mit dem Quellcode, eine fertige
`janus-wine-bridge.exe` oder das Paket als `.deb`/`.rpm`. Fehlen zum Bauen
rustup oder mingw, bietet es an, sie zu installieren; es nimmt den
mitgelieferten Quellcode und fragt nur, wenn es gar keinen findet. Die Brücke kommt neben die
vorhandene Janus-Installation (`/usr/lib/janus` beim Paket,
`/usr/local/lib/janus` bei der .run-Datei). Janus muss danach nicht neu
starten: Beim nächsten Windows-Programm in Wine findet er sie von selbst.
Weitere Schalter: `-y` (keine Rückfragen), `-n` (Trockenlauf), `-u`
(entfernen), `-l de|en` (Sprache).

Im Startmenü steht dafür **Janus Wine-Brücke** (englisch „Janus Wine
bridge“). Er öffnet das Einstellungsfenster gleich auf dem Register **Wine**
(sonst Janus+J, dann Alt+W):

* Windows-Programme in Wine lesen (an/aus, gilt nach einem Neustart von Janus)
* ob die Brücke installiert ist und wo, und ob Wine da ist
* Wine-Programm (leer = das Wine des Programms, zum Beispiel bei Proton)
* eigene Brücken-Datei (leer = die installierte)
* Protokoll der Brücke schreiben (zur Fehlersuche)
* Installation anbieten, wenn die Brücke fehlt (die Frage oben)
* Knopf **Wine-Brücke installieren oder neu bauen …**: öffnet ein Terminal
  mit dem Skript oben, weil es nach dem Passwort fragt.

In der Datei:

```ini
[Wine]
programm =
bruecken_datei =
protokoll = ja
installation_anbieten = ja
```

### Einstellungen (Janus+J)

Janus+J öffnet das Einstellungsfenster (wie bei JAWS) (auch im Startmenü unter
Barrierefreiheit: „Janus Einstellungen“). Es ist ein normales GTK-Fenster,
Janus liest es also selbst vor. Register:

| Register   | Einstellungen                                                    |
|------------|------------------------------------------------------------------|
| Sprache    | Modul, Sprache, Stimme, Tempo, Tonhöhe, Lautstärke, Satzzeichen  |
| Braille    | Zeile verwenden, Textcursor zeigen, Beschriftung vor Feldern     |
| Tastatur   | Janus-Taste, eigenes Alt+Tab, Tastaturecho (Zeichen/Wörter)      |
| Klang      | Klangthema, Rollentöne, Abspielprogramm (aplay, pw-play, paplay) |
| Allgemein  | Fenstertitel ansagen, Lesemodus beim Öffnen, Fokus folgt dem Lesecursor, nach neuen Versionen sehen, GitHub-Repository, Jetzt aktualisieren, Sprache von Janus |
| Wine       | Wine-Brücke an/aus, Wine-Programm, eigene Brücken-Datei, Protokoll, Installation anbieten, Installieren |
| Sehen      | Fokusrahmen, Rahmenfarbe und -breite, Großschrift-Fenster, Schriftgröße, Farben |
| Spracheingabe | Erkennung (Vosk/Whisper), Sprache, Modell-Dateien, bei Stille aufhören, Höchstdauer, Knopf zum Installieren |

Knöpfe: **Testen** spricht einen Satz mit den eingestellten Werten,
**Übernehmen** speichert, **OK** speichert und schließt, **Abbrechen** oder
Escape schließt ohne zu speichern. Jede Beschriftung hat ein Tastenkürzel
(Alt + unterstrichener Buchstabe); die Kürzel sind je Register eindeutig,
auch gegenüber den Registerreitern und Knöpfen.

Alle Felder sind mit **Tab** im Fokusmodus erreichbar (Strg+Bild ab/auf
wechselt das Register) und im **Lesemodus** mit den Pfeilen; jede Zeile
liest Janus mit ihrer Beschriftung vor („Tempo, Eingabefeld, 0“). Das prüft
`janus-settings --self-test` bei jedem Durchlauf der automatischen
Tests: Beschriftung für den Screenreader, Tab-Reihenfolge Register für
Register, Speichern und Lesen. Janus holt die Beschriftung dafür wie Orca
über die AT-SPI-Beziehung „beschriftet von“; das hilft auch in allen anderen
GTK-Programmen, deren Eingabefelder und Ausklapplisten keinen eigenen Namen haben.

Alles steht in der Datei `~/.config/janus/settings.ini`, die man auch
von Hand bearbeiten kann (jede Zeile ist kommentiert). Eine ältere
`einstellungen.ini` liest Janus weiter und ersetzt sie beim ersten Speichern. Janus übernimmt jede
Änderung sofort und sagt „Einstellungen übernommen“. Nur ein anderes
Klangthema und die Wine-Brücke gelten erst nach einem Neustart von Janus.
Optionen auf der Kommandozeile (z. B. `--role-sounds aus`) gehen der Datei vor.

Das Fenster lädt GTK 3 zur Laufzeit (auf jedem Mint/Ubuntu vorhanden) und
braucht keine zusätzlichen Pakete.

### Für Sehbehinderte: Fokusrahmen und Großschrift

Im Register **Sehen** des Einstellungsfensters (oder unter `[Sehen]` in der
Datei) gibt es zwei Hilfen für Menschen, die noch etwas sehen:

* **Fokusrahmen:** ein kräftiger, farbiger Rahmen um das Element mit dem
  Fokus, im Lesemodus um das aktuelle Element und bei der Objektnavigation
  um das Navigatorobjekt. Farbe (orange, gelb, rot, grün, blau, pink, weiß
  oder `#rrggbb`) und Breite (2 bis 20 Pixel) sind einstellbar. Der Rahmen
  besteht aus vier schmalen Fenstern, die am Fenstermanager vorbeigehen: Sie
  nehmen keinen Fokus und stehen weder in der Taskleiste noch beim
  Fensterwechsel. Er geht unter X11 (MATE, Cinnamon, Xfce …), noch nicht
  unter Wayland und noch nicht in Wine-Programmen.
* **Großschrift-Fenster:** zeigt alles, was Janus spricht, in großer, fetter
  Schrift (12 bis 120 Punkt) mit starkem Kontrast: Gelb auf Schwarz, Weiß
  auf Schwarz oder Schwarz auf Weiß. Es zeigt die letzten drei Ansagen,
  bleibt über anderen Fenstern, nimmt nie den Fokus und steht nicht in der
  Taskleiste.

```ini
[Sehen]
fokusrahmen = ja
rahmenfarbe = gelb
rahmenbreite = 8
grossschrift = ja
schriftgroesse = 48
farben = gelb-auf-schwarz
```

Beides ist zuerst aus, weil blinde Nutzer es nicht brauchen.

### Für Neulinge: Einführung, Tastaturhilfe, kontextbezogene Hilfe

Drei Hilfen machen den Einstieg leichter:

* **Janus + E – Einführung mit Übungen** (wie bei VoiceOver): Janus erklärt
  die Janus-Taste und führt Schritt für Schritt durch die wichtigsten Tasten.
  Jeder Schritt ist eine Übung: „Drück Janus plus T, dann hörst du den
  Fenstertitel.“ Janus wartet auf die richtige Kombination, führt sie aus,
  lobt („Richtig.“) und sagt den nächsten Schritt. Bei einer anderen
  Kombination sagt Janus, was sie getan hätte, und wiederholt die Aufgabe.
  Normale Tasten gehen weiter ans Programm. **Escape** beendet die
  Einführung, Janus + E beginnt von vorn. Die Übungen: Titel (Janus+T),
  Fokus (Janus+Tab), nächstes Objekt (Janus+Pfeil rechts), Position
  (Janus+P), Lesemodus
  (Janus+Leertaste), ganzes Fenster vorlesen (Janus+Strg+Leertaste),
  Tastaturhilfe ein und aus (Janus+K), kontextbezogene Hilfe (Janus+F1);
  zum Schluss nennt Janus noch Janus+H, Janus+J, Janus+B und Janus+Q.
  Die Übungen stehen auch als eigener Eintrag **Janus Übungen** (englisch
  „Janus Exercises“) im Startmenü unter Barrierefreiheit; dahinter steckt
  `janus --exercises` (kurz `-u`, englisch `--exercises`). Läuft Janus schon,
  starten die Übungen in diesem Janus; sonst startet Janus und beginnt gleich
  mit den Übungen. Die Nachricht dafür läuft über einen Ordner, den nur der
  eigene Benutzer lesen kann, und kennt nur diesen einen Befehl.

  **Übungsfenster für Trainer und Lehrer:** Während der Übungen zeigt ein
  Fenster **„Janus – Übungen“** groß und kontrastreich, was gerade
  passiert: „Übung 3 von 9“, einen Fortschrittsbalken, die gesuchten Tasten
  („Tasten: Janus + Pfeil rechts“), die Anleitung, wie Janus sie vorliest,
  und die Antwort auf den letzten Versuch – grün bei richtig, rot bei „Nicht
  ganz, das war: …“. Es bleibt im Vordergrund, **nimmt aber nie den
  Fokus**, damit der Lernende im Programm weiterarbeitet. Escape schließt es
  zusammen mit den Übungen; nach der letzten Übung bleibt es zwei Minuten
  stehen. Es zeigt nur die Übungen, nie, was getippt wird.
* **Janus + K – Tastaturhilfe:** Solange sie an ist, sagt Janus zu jeder
  Taste, was sie tun würde, und führt nichts aus: „Janus plus T:
  Fenstertitel vorlesen“, im Lesemodus „H: nächste Überschrift“, sonst
  „Tab: geht an das Programm“. Zusatztasten allein werden nur genannt und
  nicht weitergegeben, so öffnet Alt auch keine Menüleiste. Janus + K
  schaltet sie wieder aus.
* **Janus + F1 – kontextbezogene Hilfe:** sagt, was du gerade tun kannst,
  je nach Modus: im Lesemodus die Lesetasten und was Janus + Leertaste als
  Nächstes tut, im Fokusmodus, wie du zurückkommst, dazu einen Tipp zum
  Element mit dem Fokus („Liste: Pfeile wählen aus, Eingabe öffnet“). In der
  Einführung wiederholt sie die aktuelle Aufgabe.

Ideen für später: Begrüßung beim allerersten Start mit Angebot der
Einführung; eine kurze Anleitung mit den zehn wichtigsten Tasten als Text
und als Audio.

### Bereichsweiser Lesemodus

**Janus + Leertaste** wirkt überall gleich – in Programmen, in Thunderbird,
in E-Mails und auf Webseiten:

* Im **Lesemodus eines ganzen Dokuments** (etwa einer Webseite) schaltet es
  wie gewohnt in den **Fokusmodus**.
* Aus dem **Fokusmodus** (oder wo es noch keinen Lesemodus gibt) baut es den
  Lesemodus nur für den **kleinsten Bereich** um den Fokus auf: zum Beispiel
  nur die Symbolleiste, die Liste, die Tabelle, das Menü oder den Dialog, in
  dem du gerade bist. Janus sagt ihn an („Bereich: Format, Symbolleiste“).
* **Noch einmal Janus + Leertaste** nimmt den nächstgrößeren Bereich – über
  das **ganze Dokument** (etwa die ganze E-Mail) bis zum **ganzen Fenster**.
  Der nächste Druck danach schaltet zurück in den Fokusmodus
  („Fokusmodus“), und alles beginnt wieder von vorn.
* **Janus + Umschalt + Leertaste** geht zurück zum nächstkleineren Bereich;
  beim kleinsten hörst du „Kleinster Bereich“.
* Pfeil auf/ab, Strg+Pos1/Ende und die Schnellnavigation (B, E, K …)
  bleiben im Bereich; am Rand hörst du „Anfang des Bereichs“ bzw.
  „Ende des Bereichs“.
* Der Bereich bleibt, solange der Fokus darin ist.
* Wer nicht durchschalten will: **Janus + Strg + Leertaste** nimmt sofort
  das ganze Dokument bzw. Fenster; **Escape** im Fokusmodus führt zurück in
  den Lesemodus des ganzen Dokuments.

Unbenannte Kästen, die Programme nur fürs Layout benutzen, zählen nicht als
Bereich.

### Sprache: Deutsch und Englisch

Janus spricht Deutsch oder Englisch: Ansagen, Rollen, Zustände, Hilfe,
Einstellungsfenster und Einstellungsdatei. Standard ist „wie das System“
(Deutsch, wenn `LANG` mit `de` beginnt, sonst Englisch). Umstellen im
Register Allgemein oder in der Datei:

```ini
[Allgemein]
oberflaeche = englisch     ; automatisch, deutsch, englisch
```

Auf Englisch heißt dieselbe Zeile `[General]` / `interface_language = english`.
Die Datei versteht beide Schreibweisen und wird in der Sprache der Oberfläche
gespeichert. Ist bei der Sprachausgabe keine Sprache fest eingestellt, spricht
die Stimme in der Sprache der Oberfläche. Auch `janus --help`, die Skripte
und die Pakete sind zweisprachig; einzelne Fehlermeldungen im Terminal sind
noch deutsch.

### Alt+Tab: eigener Fensterumschalter

Janus übernimmt Alt+Tab selbst, damit der Fensterwechsel überall gleich
klingt – egal welcher Desktop läuft:

| Taste (Alt gehalten)       | Wirkung                                    |
|----------------------------|--------------------------------------------|
| Tab / Umschalt+Tab         | nächstes / voriges Fenster ansagen         |
| Pfeiltasten                | ebenfalls vor und zurück                   |
| Alt loslassen oder Eingabe | gewähltes Fenster nach vorne holen         |
| Escape                     | abbrechen, nichts ändert sich              |

Das erste angesagte Fenster ist das zuletzt benutzte, wie gewohnt. Der Titel
steht auch auf der Braillezeile. Wine-Programme sind mit in der Liste.

Wo das geht:

* **X11**, mit jedem Fenstermanager (MATE/Marco, Cinnamon, Xfce, KDE,
  GNOME unter X11, Openbox, i3 …). Janus liest die Fensterliste so, wie es
  Taskleisten tun.
* **Wayland** mit wlroots-Compositoren und allen, die das Protokoll
  `wlr-foreign-toplevel-management` anbieten (Sway, Hyprland, labwc,
  Wayfire, river …).
* **GNOME und KDE unter Wayland** erlauben keinem fremden Programm, Fenster
  aufzulisten und nach vorne zu holen. Dort bleibt Alt+Tab beim Desktop;
  Janus sagt beim Start „Alt+Tab: Umschalter des Desktops“. Nach dem Wechsel
  sagt Janus wie überall das Fenster und den Fokus an.

Unabhängig davon sagt Janus nach jedem Fensterwechsel (auch per Maus oder
Tastenkürzel des Desktops) den Fenstertitel an, wenn das Programm selbst
keinen Fokus meldet.

Abschalten, falls du den Umschalter des Desktops willst: `janus --no-alt-tab`.
Janus braucht dafür die globale Tastatur; mit `--no-grab` oder
`--no-keyboard` bleibt Alt+Tab ebenfalls beim Desktop.

### Interagieren (wie bei VoiceOver)

Mit der Objektnavigation (Janus + Pfeil links/rechts) gelten Gruppen wie
Symbolleisten, Listen oder Registerleisten als **ein** Element, z. B.
"Format, Symbolleiste, 3 Elemente". Mit **Janus + Umschalt + Pfeil runter**
gehst du hinein ("Interagieren mit Format, Symbolleiste, Fett, Schalter");
die Pfeile bewegen sich dann nur noch innerhalb der Symbolleiste.
**Janus + Umschalt + Pfeil hoch** bringt dich wieder heraus ("Interaktion
beendet"). Gruppen lassen sich verschachteln. Wandert der Fokus aus einer
Gruppe heraus, endet die Interaktion von selbst.

### Lesemodus von Hand

Erkennt Janus ein Fenster nicht als Dokument (Dialoge, Hilfefenster,
manche Programme) oder hat der Lesemodus nicht geklappt:

* **Janus + Strg + Leertaste** baut den Lesemodus sofort für das ganze
  Dokument bzw. Fenster auf (Janus + Leertaste geht Bereich für Bereich vor).
* **Janus + F5** baut den Puffer neu auf und liest dabei alles frisch vom
  Programm, z. B. wenn sich eine Seite geändert hat.

Mit Janus + Strg + Leertaste liest Janus nach der Übersicht (Überschriften,
Links, Formularfelder) gleich alles von oben vor; der Cursor steht danach am
Anfang. **Strg** hält das Vorlesen an. (Der Cursor wandert beim Vorlesen
noch nicht mit; das kommt mit einem richtigen „Alles lesen“.)

Der erzwungene Lesemodus bleibt, solange der Fokus im Fenster bleibt; mit
Janus + Leertaste schaltest du wie gewohnt in den Fokusmodus.

**Lesemodus beim Öffnen:** Im Einstellungsfenster (Register Allgemein) bzw.
mit `lesemodus_beim_oeffnen = ja` unter `[Allgemein]` startet jedes Programm
gleich im Lesemodus fürs ganze Fenster (Standard: an). Pfeil links/rechts
liest zeichenweise, Pfeil hoch/runter geht von Element zu Element, so
erreichst du auch Elemente, an die die Tab-Taste nicht kommt. Menüs und
Eingabefelder schalten von selbst in den Fokusmodus. Abschalten mit
`lesemodus_beim_oeffnen = nein` oder schneller mit **Janus + B**
(„Lesemodus beim Öffnen aus“ bzw. „an“); das wird gleich in
der Einstellungsdatei gespeichert.

**Der Systemfokus folgt dem Lesecursor** (wie bei NVDA, Standard: an). Steht
der Lesecursor auf einem Element, das den Fokus haben kann – einer Datei im
Dateimanager (PCManFM, Caja), einer Tabellenzelle, einem Listeneintrag,
einem Schalter, einem Link –, setzt Janus den echten Fokus still mit dorthin,
ohne doppelte Ansage und ohne den Lesemodus zu verlassen. Dann wirken Entf,
das Kontextmenü, Strg+C oder F2 auf genau die Datei, auf der du stehst, und
die Eingabetaste öffnet sie. Eingabefelder, Menüs und Terminals bekommen den
Fokus so nicht, sonst wärst du ungewollt im Fokusmodus. Nimmt ein Programm
den Fokus für einen Eintrag nicht an, wählt Janus ihn stattdessen über seine
Liste aus. Abschalten im Einstellungsfenster (Register Allgemein, „Im
Lesemodus folgt der S_ystemfokus dem Lesecursor“) oder mit
`fokus_folgt_lesecursor = nein` unter `[Allgemein]`.

Lesemodus, Bereiche und Vorlesen gelten genauso für Windows-Programme in Wine:
Die Wine-Brücke liefert ihren Baum an denselben Kern.

### Wo bin ich? (Janus + P)

Im Lesemodus geht es mit den Pfeilen nur nach oben und unten; wo ein Element
auf dem Bildschirm liegt, hört man dabei nicht. **Janus + P** („Position“, auf Deutsch wie auf Englisch) sagt
es für das aktuelle Element (im Lesemodus) bzw. den Fokus oder das
Navigatorobjekt: „oben links im Fenster“, „oben Mitte“, „Mitte rechts“, „in
der Mitte“, „unten rechts“ … Das Fenster ist dafür in neun Felder geteilt,
je ein Drittel oben, Mitte, unten und links, Mitte, rechts; entscheidend ist
die Mitte des Elements. Bei Wine-Programmen ist die Lage noch nicht bekannt.

### Spracheingabe (Janus + V)

Janus hört nur zu, wenn du es willst, und erkennt **ohne Internet auf deinem
Rechner**: Nichts geht ins Netz, und weder der Ton noch der erkannte Text
werden gespeichert oder ins Protokoll geschrieben.

| Tasten | Was passiert |
| --- | --- |
| Janus+V | **Sprachbefehl** sprechen; nochmal drücken beendet das Zuhören sofort |
| Janus+Umschalt+V | Text in das Eingabefeld mit dem Fokus **diktieren** |
| Janus+Strg+V | Spracherkennung zwischen **Vosk** und **Whisper** wechseln |
| Janus+F12 | Uhrzeit ansagen, mit Umschalt das Datum (geht auch als Sprachbefehl) |

Ein steigender Doppelton heißt „ich höre zu“, ein fallender „ich erkenne“.
Janus hört nach 1,5 Sekunden Sprechpause von selbst auf (abschaltbar), spätestens
nach 30 Sekunden. In Kennwortfelder wird nie diktiert.

**Sprachbefehle** (deutsch und englisch, ganze Wörter; die längste passende
Wendung gewinnt): „Wie spät ist es?“, „Datum“, „Titel“, „Fokus“, „Wo bin
ich?“, „Lesemodus“, „Alles vorlesen“, „Lesemodus beim Öffnen“, „Hilfe“,
„Tastaturhilfe“, „Was kann ich hier tun?“, „Einstellungen“, „Übungen“,
„Aktualisieren“, „Nächstes Objekt“, „Voriges Objekt“, „Klicken“, „Stopp“,
„Erkennung wechseln“, „Diktieren“, „Janus beenden“. Was Janus nicht
versteht, sagt es an.

**Diktieren:** Satzzeichen sprichst du als Wort: „Komma“, „Punkt“,
„Fragezeichen“, „Ausrufezeichen“, „Doppelpunkt“, „Strichpunkt“, „neue
Zeile“, „neuer Absatz“. Nach einem Satzende beginnt das nächste Wort groß.
Janus liest vor, was es geschrieben hat.

**Zwei Erkennungen, umschaltbar:**

* **Vosk** – schnell und klein (etwa 60 MB), gut für Befehle. Schreibt
  klein und ohne eigene Satzzeichen.
* **Whisper** (whisper.cpp) – genauer, schreibt Groß- und Kleinschreibung
  und Satzzeichen selbst, braucht mehr Rechenleistung (etwa 500 MB) und
  einen Moment länger.

**Einrichten aus Janus heraus:** einfach **Janus+V** drücken. Ist noch keine
Erkennung eingerichtet, sagt Janus das und öffnet das Fenster
**„Spracheingabe einrichten“**. Es fragt: **Whisper einrichten** (Alt+W),
**Vosk einrichten** (Alt+V), **Beides** (Alt+B) oder **Abbrechen** (Alt+C);
das Kästchen **Größere, genauere Modelle** (Alt+L) nimmt die großen
Modelle. Janus stellt die gewählte Erkennung gleich ein und öffnet ein
Terminal, das alles herunterlädt (und nach deinem Passwort fragt, falls
Pakete fehlen). Danach einfach wieder Janus+V – Janus muss nicht neu
starten. Dasselbe Fenster öffnet sich aus den Einstellungen (Janus+J,
Register *Spracheingabe*, Knopf *Spracheingabe einrichten*, Alt+I), über den
Startmenü-Eintrag **„Janus Spracheingabe einrichten“** oder mit
`janus-settings --setup-voice`. Von Hand im Terminal:

```bash
/usr/share/janus/scripts/install-voice.sh          # fragt: Vosk, Whisper oder beides
/usr/share/janus/scripts/install-voice.sh --both --large   # größere, genauere Modelle
```

(Mit der .run-Datei: `/usr/local/share/janus/scripts/install-voice.sh`.)
Alles landet in `~/.local/share/janus/voice`; die Sprache der Modelle folgt
Janus (Deutsch oder Englisch). `janus --voice-status` zeigt, was Janus
findet. Aufgenommen wird mit `parec`, `pw-record` oder `arecord`, je
nachdem, was da ist.

Eigene Dateien gehen auch (settings.ini, Abschnitt `[Spracheingabe]`):
`vosk_modell` (Ordner), `vosk_bibliothek` (libvosk.so, z. B. aus
`pip install vosk`), `whisper_programm`, `whisper_modell`, `aufnahme`,
`sprache`, `bei_stille_aufhoeren`, `hoechstdauer`.

### Textkonsole (ohne Desktop)

Janus funktioniert auch dort, wo es keinen grafischen Desktop gibt: auf den
Textkonsolen (Strg+Alt+F3 bis F6), auf einem Server oder wenn der Desktop
nicht startet. Wie die Screenreader Fenrir und Speakup liest es die
sichtbare Konsole aus `/dev/vcsa` und `/dev/vcsu`. Sprache (Speech
Dispatcher), Braille (BRLTTY), die Janus-Taste, Sprachbefehle und die
Fernsteuerung gehen wie am Desktop.

Janus merkt von selbst, dass kein Desktop da ist (kein `DISPLAY`, kein
`WAYLAND_DISPLAY`), und nimmt dann die Konsole. Von Hand:

```bash
janus --backend console &       # nach der Anmeldung auf der Konsole
```

Was Janus auf der Konsole tut:

* Beim Wechsel der Konsole sagt es „Konsole 3“ und die Zeile mit dem Cursor
  (zum Beispiel die Eingabeaufforderung).
* Getippte Zeichen werden angesagt, gelöschte auch; mehrere Zeichen auf
  einmal (Tab-Ergänzung) liest es am Stück.
* **Neue Ausgabe** liest es von selbst: nach dem Rollen nur die neuen Zeilen,
  bei langer Ausgabe höchstens die letzten fünf (Strg hält die Sprache an).
* Pfeiltasten: ein Schritt nach links oder rechts liest das Zeichen, ein
  größerer Sprung das Wort, hoch und runter die ganze Zeile.
* Die Braillezeile zeigt die Zeile mit dem Cursor.
* **Bildschirm lesen:** Janus+Leertaste schaltet in den Lesemodus für den
  Bildschirm (Pfeile lesen Zeile für Zeile und Zeichen für Zeichen,
  Janus+Leertaste nochmal zurück zum Tippen); **Janus+Strg+Leertaste liest
  den ganzen Bildschirm vor**.
* Janus+T sagt, auf welcher Konsole du bist, Janus+F12 die Uhrzeit.

**Nach der Anmeldung auf der Konsole von selbst starten:**

```bash
/usr/share/janus/scripts/console-autostart.sh ein     # aus schaltet es wieder ab
```

Das schreibt einen kleinen, markierten Block in `~/.profile`. Janus startet
dann nach der Anmeldung auf einer echten Konsole (tty1 bis tty63), nicht im
Desktop und nicht über SSH, und beendet sich beim Abmelden, damit danach
niemand mehr die Tastatur festhält. (Mit der .run-Datei liegt das Skript in
`/usr/local/share/janus/scripts/`.) `uninstall.sh` nimmt den Block wieder
heraus.

**Rechte:** Die Konsole gehört root. Die Installation legt eine udev-Regel
an (`70-janus-console.rules`, `TAG+="uaccess"`): Wer in der aktiven Sitzung
am Rechner sitzt, darf die sichtbare Konsole lesen. Das ist ohnehin das,
was auf dem Bildschirm steht. Janus liest immer nur die gerade sichtbare
Konsole und schreibt nie hinein. Nach der Installation einmal neu anmelden.

**Noch nicht:** die Anmeldeaufforderung selbst („login:“) vor der Anmeldung
(dafür BRLTTY), Diktieren in die Konsole (Janus sagt das an), und Programme,
die ständig den ganzen Bildschirm neu zeichnen (etwa `htop`), werden bei
jeder Änderung gelesen; Strg hält die Sprache an.

### Erweiterungen (eigene Befehle in Rust)

Erweiterungen geben Janus neue Befehle mit eigenen Tasten, zum Beispiel
„Wetter ansagen“ oder „Akku ansagen“. Jede Erweiterung ist ein kleines
eigenes Rust-Programm; Janus startet es selbst und spricht mit ihm über
einfache Textzeilen. Stürzt eine Erweiterung ab, läuft Janus weiter.

**Eine Erweiterung anlegen – ohne Rust zu können:** Im Startmenü
**Janus Erweiterung erstellen** (oder im Terminal `janus-ext new`). Der
Assistent fragt Schritt für Schritt:

1. Name, zum Beispiel „Wetterbericht“, und was sie in einem Satz tut.
2. Für jeden Befehl, was er tun soll:
   * einen festen Text sagen,
   * sagen, was ein Terminal-Befehl ausgibt (zum Beispiel `date`,
     `acpi -b` für den Akku, `uptime -p`, `curl -s wttr.in/Berlin?format=3`),
   * die Uhrzeit mit Sekunden oder die Kalenderwoche sagen,
   * nichts – du programmierst es selbst in Rust.
3. Beschreibung für die Tastaturhilfe und die Taste. Vorgeschlagen wird eine
   freie Taste (Janus+F11, Janus+Umschalt+F11 …); Tasten von Janus und
   anderen Erweiterungen lehnt der Assistent ab und sagt, wem sie gehören.

Danach legt er das Projekt in `~/janus-extensions/NAME` an, baut es,
installiert es, fragt nach den Rechten und lädt es in das laufende Janus –
die Taste geht sofort. Janus+H nennt die Befehle aller Erweiterungen,
Janus+K (Tastaturhilfe) sagt bei ihren Tasten „Erweiterung Wetterbericht“.

**Weiterarbeiten (wie mit dem Script Manager von NVDA):**

```bash
janus-ext edit wetterbericht    # src/main.rs im Editor öffnen, danach bauen und neu laden
janus-ext build wetterbericht   # bauen, installieren, Janus lädt neu
janus-ext try wetterbericht     # ohne Janus ausprobieren: zeigt, was sie sagen würde
janus-ext list                  # alle Erweiterungen, an/aus, Tasten
janus-ext enable clock          # einschalten (fragt nach den Rechten)
janus-ext disable clock         # ausschalten
janus-ext remove wetterbericht  # entfernen (der Quellcode bleibt)
janus-ext pack wetterbericht    # als Datei wetterbericht-1.0.0.janus-extension weitergeben
janus-ext install DATEI         # so eine Datei (oder einen Ordner) installieren
```

Deutsche Wörter gehen auch (`neu`, `bauen`, `testen`, `bearbeiten`,
`liste`, `einschalten`, `ausschalten`, `entfernen`, `packen`). Zum Bauen
braucht es Rust (`cargo`); den Quellcode des Hilfspakets bringt Janus mit
(`/usr/share/janus/source`), es wird nichts aus dem Internet geladen.

**Beispiel „Uhr“:** liegt fertig bei (`extensions/clock`, im Paket unter
`/usr/share/janus/extensions/clock`) und ist zuerst aus. Einschalten mit
`janus-ext enable clock`: Janus+F11 sagt die Uhrzeit mit Sekunden,
Janus+Umschalt+F11 die Kalenderwoche und den Tag im Jahr.

**Erweiterung „Vorführung“:** liegt ebenfalls fertig bei (`extensions/demo`)
und ist zuerst aus: `janus-ext enable demo`. Janus+F9 nimmt Mikrofon und
Janus auf, Janus+Umschalt+F9 schaltet das virtuelle Mikrofon für Konferenzen
(siehe „Vorführungen: Aufnahme und virtuelles Mikrofon“).

**Selbst programmieren:** Eine Erweiterung besteht aus `extension.ini`
(Name, Tasten, Rechte) und einem Rust-Programm mit dem Hilfspaket
`janus-extension`:

```ini
[extension]
id = wetterbericht
version = 1.0.0
api = 1
run = wetterbericht

[name]
de = Wetterbericht
en = Weather report

[permissions]
events =            # focus, foreground – nur wenn nötig

[keys]
wetter = janus+ctrl+f11

[commands]
wetter.de = Wetter ansagen
wetter.en = Announce the weather
```

```rust
use janus_extension::{Context, Extension};

struct Wetter;

impl Extension for Wetter {
    fn command(&mut self, cx: &mut Context, name: &str) {
        if name == "wetter" {
            let text = cx.run_command("curl -s 'wttr.in/Berlin?format=3'");
            cx.speak_now(&text);
        }
    }
}

fn main() {
    janus_extension::run(Wetter);
}
```

`Context` kann: `speak` (nach dem, was Janus gerade sagt), `speak_now`
(sofort), `braille`, `sound` (ein Ton aus dem Klangthema), `log` (ins
Protokoll), `tr("deutsch", "englisch")`, `ui_language`, `local_time`
(mit `iso_week`), `run_command`, `dir`. Freiwillig gibt es `start`,
`focus`, `foreground`, `language_changed` und `shutdown`. Wichtig: nie
`println!` benutzen – die Standardausgabe ist der Draht zu Janus.

**Rechte und Sicherheit:**

* Ohne besondere Rechte darf eine Erweiterung sprechen, Braille zeigen,
  Töne spielen und ihre eigenen Tasten haben.
* `events = focus` (welches Element den Fokus hat) oder `foreground`
  (welches Fenster vorne ist) bekommt sie nur, wenn du es beim Einschalten
  erlaubst. Aus Kennwortfeldern kommen nie Inhalt oder Länge.
* Getippte Tasten sieht keine Erweiterung, nur ihre eigenen Befehle. Tasten
  kommen aus `extension.ini`; Tasten von Janus haben immer Vorrang.
* Mehr als 50 Nachrichten pro Sekunde oder Zeilen über 64 KiB verwirft
  Janus. Stürzt eine Erweiterung ab, startet Janus sie nach 1, 5 und 30
  Sekunden neu; nach dem dritten Absturz in 10 Minuten bleibt sie aus.
* Eine Erweiterung ist ein Programm mit deinen Rechten: nur aus
  vertrauenswürdiger Quelle einschalten. `janus -E` (`--no-extensions`)
  startet Janus ohne Erweiterungen.

Eigene Erweiterungen liegen in `~/.local/share/janus/extensions`, an/aus
und Rechte in `~/.config/janus/extensions.ini` (dort geht auch eine eigene
Taste: `key.wetter = janus+u`). Das Protokoll (JSON-Zeilen, API 1) steht im
Konzept zu Erweiterungen und Übersetzungen.

### Vorführungen: Aufnahme und virtuelles Mikrofon

Bei einer Vorführung, für eine Anleitung oder in einer Videokonferenz sollen
andere oft **dich und Janus zusammen** hören. Das erledigt das
Zusatzprogramm **janus-demo** (kommt mit Janus), auf zwei Arten, die auch
gleichzeitig laufen können:

* **Aufnahme in eine Datei:** Mikrofon und alles, was die Soundkarte ausgibt
  (Sprachausgabe, Töne von Janus), landen zusammen in einer WAV-Datei,
  normalerweise im Ordner `Musik/Janus-Aufnahmen`.
* **Virtuelles Mikrofon für Konferenzen:** Zoom, Jitsi, Teams, Discord oder
  der Browser sehen ein neues Mikrofon **„Janus-Vorfuehrung“**. Dort als
  Mikrofon wählen, und die anderen hören dich und Janus.

Nichts davon geht auf deine Lautsprecher, es gibt also kein Echo. Am
einfachsten geht es mit der Erweiterung **„Vorführung“** (anfangs aus;
einmal einschalten mit `janus-ext enable demo`, danach Janus neu starten):

| Tasten                  | Funktion                                          |
| ----------------------- | ------------------------------------------------- |
| Janus + F9              | Aufnahme beginnen oder beenden (Mikrofon und Janus) |
| Janus + Umschalt + F9   | virtuelles Mikrofon „Janus-Vorfuehrung“ an oder aus |
| Janus + Strg + F9       | was gerade läuft                                  |

Janus sagt das Ergebnis an, zum Beispiel „Aufnahme läuft (Mikrofon und
Janus): janus-2026-12-15-203812.wav“. Alles geht auch im Terminal:

```sh
janus-demo aufnehmen                    # Aufnahme beginnen (mit Mikrofon)
janus-demo aufnehmen --ohne-mikrofon    # nur Janus, ohne Mikrofon
janus-demo aufnehmen ~/vorfuehrung.flac # eigener Dateiname, auch FLAC
janus-demo aufnahme-beenden             # Aufnahme beenden
janus-demo mikrofon-an                  # virtuelles Mikrofon an
janus-demo mikrofon-aus                 # virtuelles Mikrofon aus
janus-demo status                       # was gerade läuft
janus-demo stopp                        # alles beenden
```

Die englischen Befehle gehen auch (`record`, `stop-recording`, `mic-on`,
`mic-off`, `stop`). Gebraucht werden PipeWire oder PulseAudio und die
Programme `pactl` und `parec` aus `pulseaudio-utils` (`sudo apt install
pulseaudio-utils`). Gut zu wissen:

* Der Ton der Soundkarte enthält **alles**, was gerade läuft – auch Musik
  oder ein Video, das nebenher spielt.
* Die Aufnahme enthält alles, was Janus vorliest. Die Datei kann nur du
  lesen (Rechte 0600); Passwörter spricht Janus ohnehin nur als „Stern“.
* Für das virtuelle Mikrofon ist ein Kopfhörer am besten, damit das
  Mikrofon die Lautsprecher nicht noch einmal mit aufnimmt.

### Fernsteuerung aus dem Terminal, auch über SSH

Ein laufendes Janus lässt sich aus jedem Terminal desselben Benutzers
steuern, auch von einem anderen Rechner über SSH. Was Janus sagt, steht dann
auch in diesem Terminal, so liest es der Screenreader auf dem anderen
Rechner vor.

```bash
ssh wolfram@berlin-pc
janus --send titel            # ein Befehl; die Antwort steht gleich da
janus --send uhrzeit
janus --send sag Hallo aus Augsburg
janus --send "fokus; weiter"  # mehrere Befehle, getrennt mit ;
janus --remote                # Sitzung: ein Befehl pro Zeile, q beendet
```

Befehle sind Wörter auf Deutsch oder Englisch: `titel`, `fokus`, `zeile`,
`weiter`, `zurück`, `eltern`, `kind`, `klicken`, `stopp`, `uhrzeit`,
`datum`, `wo`, `lesemodus`, `alles vorlesen`, `bereich`, `aktualisieren`,
`tasten`, `tastaturhilfe`, `kontexthilfe`, `einstellungen`, `übungen`,
`lesemodus beim öffnen`, `sprachbefehl`, `diktieren`, `erkennung`,
`braille weiter`, `braille zurück`, `janus beenden`, `sag TEXT`. Echte
Tasten gehen mit `#`, genau wie auf der Tastatur gedrückt: `#tab`,
`#enter`, `#alt+f4`, `#strg+l`, `#janus+t`, `#janus+leertaste`, `#runter`,
`#f5`. `hilfe` zeigt alles.

Steuern kann nur derselbe Benutzer: Die Befehle gehen über den Ordner
`$XDG_RUNTIME_DIR/janus` (Rechte 0700); über SSH ohne diese Variable nimmt
Janus wie am Desktop `/run/user/UID`. Was Janus sagt, wird dort nur
geschrieben, solange eine Fernsteuerung verbunden ist, und die Datei
verschwindet mit ihr. Kennwortfelder sagen wie immer nur „Stern“. Tasten
schreibt Janus auch bei der Fernsteuerung nicht ins Protokoll.

### Aktivieren mit der Eingabetaste

Im Lesemodus aktivieren **Eingabe** und **Leertaste** jedes Element, ganz
ohne Maus: Janus nimmt die passende Aktion des Elements („aktivieren“,
„klicken“, „drücken“, „öffnen“ …). Hat ein Element keine (Listeneinträge im
Dateimanager, Tabellenzellen, manche Register), gibt Janus ihm den Fokus und
drückt dafür die Eingabetaste, so wie man es selbst täte. Eingabefelder und
Ausklapplisten schalten in den Fokusmodus. Bei Wine-Programmen klicken
Schalter über eine Fensternachricht, Listeneinträge werden ausgewählt und
mit der Eingabetaste geöffnet. Mausbewegungen oder simulierte Klicks setzt
Janus nie ein.

### Lese- und Fokusmodus (Webseiten)

Landet der Fokus in einer Webseite (Firefox, Chromium, Thunderbird …), lädt
Janus die ganze Seite in einen virtuellen Puffer und sagt an, wie viele
Überschriften, Links und Formularfelder sie hat. Dann bist du im
**Lesemodus**:

| Taste                 | Wirkung                                        |
|-----------------------|------------------------------------------------|
| Pfeil runter / hoch   | nächste / vorige Zeile                         |
| Pfeil rechts / links  | Zeichen                                        |
| Pos1 / Ende           | Zeile lesen                                    |
| Strg + Pos1 / Ende    | Anfang / Ende der Seite                        |
| Bild auf / ab         | 25 Zeilen                                      |
| H, 1 bis 6            | Überschrift, Überschrift der Ebene             |
| K                     | Link                                           |
| F, B, E               | Formularfeld, Schalter, Eingabefeld            |
| X, R, C               | Kontrollfeld, Auswahlschalter, Ausklappliste   |
| L, I                  | Liste, Listeneintrag                           |
| T, G                  | Tabelle, Grafik                                |
| Umschalt + Buchstabe  | rückwärts                                      |
| Eingabe / Leertaste   | Link öffnen, Schalter drücken, ins Feld gehen  |
| Tab                   | geht an die Seite, Janus folgt dem Fokus       |

In Eingabefeldern schaltet Janus von selbst in den **Fokusmodus** (Klang
"focus-mode"): Alle Tasten gehen dann an die Seite. **Escape** führt zurück
in den Lesemodus der ganzen Seite; **Janus + Leertaste** liest von dort aus
Bereich für Bereich (siehe „Bereichsweiser Lesemodus“).

### Klangthemen

Janus spielt Töne für **Rollen** (Schalter, Kontrollfeld, Link, Überschrift
…), für **Zustände** (aktiviert, erweitert …) und für **Ereignisse**
(Fokusmodus, Lesemodus, Seite geladen, Ende …). Mitgeliefert wird das Thema
**standard** im Ordner `sounds/standard`.

```sh
janus --sound-themes                       # gefundene Themen und fehlende Töne
janus --sound-theme meinthema              # Thema nach Name oder Ordner
janus --role-sounds ersetzen              # Ton statt Rollenname
janus --role-sounds zusaetzlich           # Ton und Rollenname (Standard)
janus --no-sounds                     # ganz ohne Töne
```

Bei **ersetzen** sagt Janus zum Beispiel nur noch "Suchen" mit dem
Schalter-Ton statt "Suchen, Schalter" – so wie Audiothemen bei NVDA.

**Eigenes Thema anlegen:** einen Ordner unter
`~/.local/share/janus/sound-themes/` anlegen, z. B. `meinthema`, und Dateien
hineinlegen, die wie die Töne heißen: `role-button.ogg`,
`role-link.wav`, `focus-mode.ogg` … (die früheren deutschen Namen wie
`rolle-schalter.ogg` gehen weiter) Erlaubt sind **OGG, OGA, WAV und
FLAC**. Fehlt ein Ton, spricht Janus einfach das Wort. Eine `theme.ini` ist
freiwillig:

```ini
name = Mein Thema
description = Weiche Töne
roles = instead        # oder: ersetzen
volume = 70
# andere Dateinamen zuordnen
role-button = klick.ogg
```

Alle Tonnamen stehen in `crates/janus-core/src/sounds.rs` (`ALL_KEYS`),
`janus --sound-themes` zeigt, welche einem Thema noch fehlen. Das
Standard-Thema lässt sich neu erzeugen oder als Vorlage kopieren:

```sh
cargo run -p janus-sound --example standard-theme -- ~/.local/share/janus/sound-themes/meinthema
```

**Abspielprogramm.** Die Töne spielt eines von drei Programmen ab: `aplay`
(ALSA, nur WAV), `pw-play` (PipeWire) oder `paplay` (PulseAudio). Die Pakete
bringen sie mit (`alsa-utils`, `pipewire-bin`, `pulseaudio-utils`; von Hand:
`sudo apt install alsa-utils pipewire-bin pulseaudio-utils`). Welches Janus
nimmt, stellst du im Einstellungsfenster ein, Register **Klang**, Feld
**Abspielprogramm** (Alt+M), oder in der Datei:

```ini
[Klang]
abspielprogramm = automatisch   ; automatisch, aplay, pw-play, paplay
```

**Automatisch** nimmt aplay, sonst pw-play, sonst paplay. Geht das gewählte
Programm nicht (fehlt, kein Zugriff auf die Soundkarte …), nimmt Janus von
selbst das nächste, spielt den Ton damit noch einmal und bleibt dabei. Bei
aplay rechnet Janus die Lautstärke des Themas selbst in den Ton ein. Der
Knopf **Testen** im Einstellungsfenster spielt den Startton mit dem
gewählten Programm.

**Du hörst nichts?** `janus --sound-test` (oder `janus --klangtest`) spielt
den Startton nacheinander mit jedem Programm und sagt, welche gehen und
welches Janus nimmt:

```
Jedes Abspielprogramm spielt jetzt den Startton. Hör hin:
  aplay: abgespielt
  pw-play: abgespielt
  paplay: nicht installiert
Eingestellt: automatisch
Janus nimmt: aplay
```

Findet Janus gar kein Programm, sagt er es beim Start an („Töne sind stumm:
kein Abspielprogramm installiert“). Ein anderes Programm geht über die
Umgebungsvariable `JANUS_PLAYER`.

---

## Kompilieren für Windows

### Direkt unter Windows

1. Rust von https://rustup.rs installieren (MSVC-Variante, dazu die
   "Build Tools for Visual Studio" mit C++).
2. Im Ordner `janus`: `cargo build --release`
3. Ergebnis: `target\release\janus.exe`

### Cross-Build von Linux aus

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Ergebnis: `target/x86_64-pc-windows-gnu/release/janus.exe`

Unter Windows nutzt Janus im Moment die Konsole als Sprachausgabe. OneCore,
SAPI und das UIA-Backend kommen als Nächstes (siehe
`backends/janus-windows/PLAN.md`).

---

## Wie es funktioniert

Alles läuft in einer Schleife:

1. Backends (Plattform, Tastatur, Braillezeile) schicken `Input`-Nachrichten
   in einen Kanal, jedes in seinem eigenen Thread.
2. Die Hauptschleife gibt jede Nachricht an `reduce(&mut State, Input)`.
3. `reduce` aktualisiert den Baum und gibt eine Liste von `Effect`s zurück:
   sprechen, Braille schreiben, Ton abspielen, Aktion ausführen.
4. Die Hauptschleife führt die Effekte aus.

`reduce` ruft nie selbst eine Plattform auf. Deshalb lässt sich die ganze
Screenreader-Logik in normalen Rust-Tests prüfen, siehe
`crates/janus-core/src/reducer.rs`.

## Nächste Schritte

1. Textkonsole: die Anmeldeaufforderung schon vor der Anmeldung lesen
   (Systemdienst), Diktieren in die Konsole, ruhiger bei Vollbild-Programmen.
2. Spracheingabe: mehr Befehle und Korrekturen beim Diktieren („Das löschen“).
3. Tabellen-Navigation (Strg+Alt+Pfeile) und Alles-Lesen (Janus+Pfeil runter
   im Lesemodus).
4. Töne direkt im Programm abspielen (ohne pw-play), mit Stereo-Position
   je nach Lage des Elements auf dem Bildschirm.
5. UIA-Backend nach `backends/janus-windows/PLAN.md` (aus Verbatim),
   dann den Keyboard-Hook für Windows.
6. Wine-Brücke erweitern: Menüs, Listenansichten, Baumansichten und MSAA/UI
   Automation für Programme mit eigenen Steuerelementen.
7. Erweiterungen in Rust und Übersetzungen in weitere Sprachen nach dem
   Konzept (Ordner, Dateien und Code englisch; was man sieht und hört,
   übersetzbar).

## Versionen

Janus ist in der **Phase der Freigabekandidaten** (seit 1.0.0-rc.1,
höchstens bis rc.9, danach 1.0.0). Die Versionsnummern folgen dem üblichen
Schema (Semantic Versioning):

* `1.0.0-beta.1` … `1.0.0-beta.21` – Betaversionen auf dem Weg zu 1.0:
  alles Wichtige ist da, wird aber noch im Alltag erprobt.
* `1.0.0-rc.1` … `1.0.0-rc.9` – Freigabekandidaten: auf der Zielgeraden zu
  1.0, vor allem Fehlerbehebungen und Feinschliff.
* `1.0.0` – erste stabile Fassung.

`janus -V` zeigt die installierte Version; die .run-Datei trägt sie im Namen.
Vor der Beta hießen die Fassungen 0.1 bis 0.10.

## Lizenz

GPL-3.0-or-later, siehe `LICENSE`. Damit darf Code aus Verbatim (GPL-3.0)
übernommen werden. Vor dem Übernehmen von Odilia-Code dessen Lizenz prüfen.
