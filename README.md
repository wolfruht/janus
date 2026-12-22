# Janus

**English** · [Deutsch](README.de.md)

A screen reader for **Linux and Windows** in one piece, written in Rust.
Like the Roman god Janus it looks in two directions: at Linux programs
through AT-SPI and at Windows programs through UI Automation, also in Wine.

The idea combines two projects:

* **Verbatim** (Windows, Rust, a rewrite of NVDA): a core that is a pure
  function over a tree in memory, "outposts" against hanging programs.
* **Odilia** (Linux, Rust): a working AT-SPI connection.

On top of that comes **BRLTTY/BrlAPI** for braille displays on both platforms.

> **Status: 1.0.0-rc.1.** Janus starts **without options** and sets itself
> up. Working: **reading real Linux programs through AT-SPI**, a **global
> keyboard** with a Janus key, **browse and focus mode for web pages**,
> **sound themes**, **voice input** (voice commands and dictation with Vosk
> or Whisper, offline), the **text console without a desktop**, **remote
> control over SSH**, **extensions in Rust** (with an assistant) and the
> **Wine bridge**, which makes Windows programs in
> Wine readable automatically (standard controls). The Windows backend for
> real Windows (UIA) is a skeleton with a plan.

## Layout

```
janus/
├── crates/
│   ├── janus-core/     tree, events, reducer, keys, browse mode, voice input,
│   │                   extensions (keys, permissions), JSON,
│   │                   bridge protocol
│   ├── janus-speech/   Speech Dispatcher (SSIP) and console
│   ├── janus-braille/  BrlAPI (BRLTTY) and console
│   ├── janus-sound/    sound themes (WAV/OGG), standard theme
│   ├── janus-settings/ settings window (GTK 3, loaded at run time)
│   ├── janus-extension/ helper crate for extensions
│   ├── janus-ext/      create, build, try and install extensions
│   ├── janus-demo/     demonstrations: record microphone and Janus, virtual microphone
│   └── janus/          the program (recording and recognition, remote
│                       control, starting extensions), with a
│                       simulation to try things out
├── backends/
│   ├── janus-linux/    AT-SPI (own D-Bus client), evdev keyboard,
│   │                   window tracking (X11), text console (vcsa),
│   │                   Linux side of the Wine bridge
│   └── janus-windows/  UIA – skeleton, see PLAN.md
├── bridge/
│   └── janus-wine-bridge/  Wine bridge: a Windows program that runs in Wine
├── extensions/clock/   example extension "Clock"
├── extensions/demo/    extension "Demonstration" (keys for janus-demo)
├── sounds/standard/    the bundled sound theme
├── system/             start scripts for the login screen (LightDM)
└── scripts/            install.sh, update.sh, uninstall.sh, login-screen.sh,
                        install-voice.sh, install-wine-bridge.sh, build-bridge-packages.sh,
                        console-autostart.sh, publish.sh, stage-source.sh, tests
```

The four interfaces in `janus-core/src/platform.rs`:

| Trait                  | Linux                      | Windows                 |
|------------------------|----------------------------|-------------------------|
| `AccessibilityBackend` | AT-SPI                     | UI Automation           |
| `SpeechOutput`         | Speech Dispatcher          | OneCore / SAPI / eSpeak |
| `BrailleOutput`        | BrlAPI → BRLTTY            | BrlAPI → BRLTTY         |
| `InputSource`          | evdev                      | keyboard hook           |

The whole program needs **not a single external crate**, so it also builds
without an internet connection.

---

## Download and contribute

Ready installation files (`.run`, `.deb`, `.rpm`) and the source code as a
zip are attached to every version under **Releases** in the GitHub
repository <https://github.com/wolfruht/janus/releases>. GitHub builds them itself as soon as a version tag is pushed
(`.github/workflows/release.yml`); every push is also checked
automatically (`.github/workflows/check.yml`). How to contribute is in
`CONTRIBUTING.md`; report bugs through "Issues".

### Publishing a version (for the maintainer)

`scripts/publish.sh` publishes a version on GitHub; all it needs is the path
to the zip file with the source code:

```sh
./scripts/publish.sh ~/Downloads/janus.zip
```

The script then does everything that is needed:

1. installs missing programs (`git`, `gh`, `unzip`; asks for your password),
2. logs you in to GitHub if needed: it shows a code of eight characters,
   you type it in the browser at github.com/login/device and confirm,
3. sets up name and e-mail for git if needed – press Enter to use GitHub's
   protected address (…@users.noreply.github.com), so no real address
   becomes public,
4. finds the repository (from `Cargo.toml` of the zip file, otherwise the
   one used last, otherwise `your-name/janus`) and creates it if it does not
   exist yet,
5. asks GitHub which versions are already there: a version that is already
   published is refused, an older one triggers a question,
6. asks "Publish now?", uploads the contents of the zip file as a new commit
   "Janus <version>" and the version tag,
7. waits until GitHub has built `.run`, `.deb`, `.rpm`, zip and `SHA256SUMS`,
   reports every minute and at the end says the address of the release or
   shows the last lines of the error.

Whether it becomes a **pre-release** or a **final version** is decided by
the version number: anything with a hyphen (`1.0.0-beta.21`, `1.0.0-rc.1`)
is a pre-release, `1.0.0` or `1.2.3` is a final version. Older versions can
be published one after another (first the zip of beta 11, then 12, …).

The script works in its own copy of the repository under
`~/.local/share/janus/publish`; your project folder is not touched. Options:
`-v 1.0.0` sets another version first (`Cargo.toml`, `Cargo.lock`, file
names in the READMEs), `-r owner/name` another repository, `-n` dry run,
`-y` no questions, `-W` do not wait, `-l de|en` language. The script itself
can be started from anywhere, also as `bash ~/Downloads/publish.sh …`.

## Start options (short and long)

Janus normally needs no options. For special cases every option exists
short (one dash, one letter) and long:

| Short | Long                       | Effect                                     |
|-------|----------------------------|--------------------------------------------|
| -d    | --log [FILE]               | log for troubleshooting (debug)            |
| -b N  | --braille N                | simulated braille display with N cells     |
| -s    | --sim                      | simulation without a desktop               |
| -D    | --demo                     | fixed sequence in the simulation           |
| -B    | --backend NAME             | atspi, console, uia or sim                 |
| -t    | --no-keyboard              | do not use the global keyboard             |
| -n    | --no-grab                  | only listen to the keyboard                |
| -f    | --no-window-tracking       | do not watch the active window             |
| -a    | --no-alt-tab               | leave Alt+Tab to the desktop               |
| -w    | --no-wine-bridge           | do not read Wine programs                  |
| -k    | --sound-theme NAME         | choose a sound theme                       |
| -r    | --role-sounds MODE         | instead, additional, off                   |
| -q    | --no-sounds                | without sounds                             |
| -K    | --sound-themes             | list the sound themes                      |
|       | --sound-test               | play a sound with every player             |
|       | --player NAME              | player: automatic, aplay, pw-play, paplay  |
| -c    | --console                  | speech only on the console                 |
| -g    | --login-screen             | run on the login screen                    |
| -p    | --while-pid PID            | quit when this process ends                |
| -u    | --exercises                | start the exercises                        |
|       | --voice-status             | show what voice input finds                |
| -E    | --no-extensions            | start without extensions                   |
| -U    | --update                   | update Janus (Downloads or GitHub)         |
| -x    | --send COMMAND             | send a command to the running Janus (also over SSH) |
| -R    | --remote                   | remote control session in the terminal     |
| -V    | --version                  | version                                    |
| -h    | --help                     | help                                       |

Short options without a value can be combined (`janus -dq` = log and no
sounds), values can be attached directly (`janus -b40`). The earlier German
long options (`--protokoll`, `--konsole`, `--keine-tastatur` …) still work.
The scripts have short forms too: `install.sh -y -n -s -u`, `update.sh -n`,
`build-run.sh -o`.

## Installation file for all Linux distributions (.run)

The easiest way: a single file that runs on every distribution.

```sh
sh janus-1.0.0-rc.1-linux-x86_64.run
```

Run it as a normal user, not with sudo; the installer asks for the password
itself (sudo or doas). The file

* first asks for the language (1 = Deutsch, 2 = English); all messages then
  come in that language, and Janus itself speaks it afterwards (the language
  line in `~/.config/janus/settings.ini` is set, the rest of an existing file
  is kept). To fix it in advance: `-l de` or `-l en`,
* checks its checksum (damaged downloads are noticed at once),
* detects the package manager and installs the packages it needs:
  apt (Debian, Ubuntu, Mint), dnf/yum (Fedora, RHEL, Alma, Rocky),
  zypper (openSUSE), pacman (Arch, Manjaro), apk (Alpine), xbps (Void),
  eopkg (Solus); if a package is missing under one name, it carries on,
* installs the bundled ready programs if they run on the system (they need
  glibc 2.39 or newer, e.g. Mint 22, Ubuntu 24.04, Fedora 40, current Arch),
* otherwise builds Janus from the bundled source code (older systems, Alpine
  with musl, ARM computers); it sets up Rust through rustup for that or, if
  you prefer, from the distribution's packages,
* also works without systemd and udev (Alpine, Void).

More options: `-y`/`--yes` (no questions), `-n`/`--dry-run` (only show),
`-s`/`--build` (always build from source), `-x`/`--extract FOLDER`,
`-i`/`--info` (contents and checksum), `-k`/`--keep`, `-l`/`--language
de|en`, `-h`. The German names (`--ja`, `--trocken` …) work too. The package
manager can be forced with `JANUS_PAKETVERWALTUNG=pacman sh janus-….run`.

To remove: `/usr/local/share/janus/scripts/uninstall.sh` (see "Uninstall"
below). A new version is installed simply with the new .run file. If Janus
is already installed, the installer asks after the language "Update Janus
from 1.0.0-beta.21 to 1.0.0-rc.1?". For the same or an older version it
warns and asks with "no" as the default.

Building the .run file yourself (in the project folder):

```sh
./scripts/build-run.sh
```

It ends up in `dist/`. If rustup and mingw are installed, the Wine bridge is
included; otherwise the installer builds it on the target computer if rustup
and mingw are there.

## Packages: .deb and .rpm

Besides the .run file, Janus comes as a package. The packages install to
`/usr` (the .run file and `install.sh` to `/usr/local`):

```bash
sudo apt install ./janus_1.0.0~rc.1_amd64.deb        # Debian, Ubuntu, Mint
sudo dnf install ./janus-1.0.0~rc.1-1.x86_64.rpm     # Fedora, RHEL, Alma, Rocky
sudo zypper install ./janus-1.0.0~rc.1-1.x86_64.rpm  # openSUSE
```

The package manager fetches Speech Dispatcher, AT-SPI and GTK 3 by itself and
recommends espeak-ng, BRLTTY and Wine. Whoever installs with `sudo` is added
to the groups `input` (global keyboard) and `brlapi` (braille) right away;
log out and back in once afterwards. The package brings the rule for
`/dev/uinput` and loading the module. To remove: `sudo apt remove janus` or
`sudo dnf remove janus`, or `uninstall.sh`. The version is written
`1.0.0~rc.1` there; the tilde makes a pre-release sort before 1.0.0.

Building them yourself:

```bash
./scripts/build-packages.sh        # .deb and .rpm into dist/
./scripts/build-packages.sh -d     # only .deb
./scripts/build-packages.sh -r     # only .rpm
./scripts/build-packages.sh -o     # use programs that are already built
./scripts/build-packages.sh -w     # do not even try to build the Wine bridge
./scripts/build-packages.sh -m     # stop if the Wine bridge is missing
```

The Wine bridge goes into the package if it can be built; otherwise the
package is built without it, and Janus offers to add it with the first
Windows program (see below). To build it along, set this up once:

```bash
sudo apt install mingw-w64            # Fedora: sudo dnf install mingw64-gcc
rustup target add x86_64-pc-windows-gnu
```

With `-m` the script stops if that is missing (this is how the GitHub
release workflow builds).

A .deb needs `dpkg-deb` (always there on Debian, Ubuntu and Mint), a .rpm
needs `rpmbuild` (Mint/Ubuntu: `sudo apt install rpm`, Fedora:
`sudo dnf install rpm-build`). When publishing on GitHub, the release
workflow builds .run, .deb and .rpm automatically with the Wine bridge.

Please use only one kind of installation: if one from the .run file is still
in `/usr/local`, it takes precedence; the package points that out.

## Quick install (Linux Mint / Ubuntu / Debian)

One script does everything: packages, Rust, building, the sound theme and the
permissions for the global keyboard. Run it as a normal user, not with sudo:

```sh
cd janus
./scripts/install.sh
```

Options: `--yes` (no questions), `--dry-run` (only show what would happen),
`--uninstall` (remove everything again, like `uninstall.sh`). The script also
creates entries in the start menu (Accessibility: Janus Screenreader, Janus
Settings, Janus Exercises, Janus Wine bridge) and asks whether Janus should
start at every login. Log out and back in once, then simply:

```sh
janus
```

Without options Janus chooses by itself: AT-SPI for Linux programs, the
global keyboard, the sound theme "standard", Speech Dispatcher and the
detection of Wine programs. You only need options if you want something
different (`janus --help`).

### Janus on the login screen

Janus can already speak on the login screen (LightDM, as on Linux Mint), so
you can log in without Orca:

```sh
./scripts/login-screen.sh on        # German works too: einschalten
```

Log out or restart once afterwards. Janus then speaks on the login screen,
the Janus key and all commands work there as usual, password fields only say
"star" and the number of characters. After logging in, this Janus quits by
itself and releases the keyboard.

How it works: LightDM starts the login screen through a small start script
(`greeter-wrapper`). Janus hooks in there and starts Janus in the background.
If there already was such a start script (on Mint it starts the login
screen's D-Bus), it keeps being used. The start script **always** starts the
login screen, even if something is wrong with Janus. The login screen's user
(`lightdm`) is added to the group `input` for this.

```sh
./scripts/login-screen.sh status    # on or off, last messages
./scripts/login-screen.sh off       # or: ausschalten
```

**Emergency**, if the login screen ever does not appear: Ctrl+Alt+F3, log in
on the console and type:

```sh
sudo rm /etc/lightdm/lightdm.conf.d/90-janus.conf
sudo systemctl restart lightdm
```

If Orca is switched on in the login screen as well
(`screen-reader=true` in `/etc/lightdm/slick-greeter.conf`), both speak; the
script points that out. GDM (GNOME) is not supported yet.

### Updating

**The easiest way:** in the start menu **Janus update** (or `janus --update`
in a terminal). The updater

1. checks how Janus is installed (.deb, .rpm or .run) and which version runs,
2. looks for a newer file of the same kind in the **Downloads** folder – so
   just download the new `janus_…_amd64.deb` – and in the releases of the
   **GitHub repository** `wolfruht/janus` (betas included; another one can
   be set on the tab General),
3. asks "Update Janus from 1.0.0-beta.21 to 1.0.0-rc.1?",
4. downloads from GitHub and checks the checksum (`SHA256SUMS` in the
   release; if it does not match, nothing is installed),
5. installs with `apt` (or `dnf`, `zypper` or the .run installer) – the
   package manager asks for your password –
6. and restarts Janus if you like. Settings and extensions stay.

`janus --update --check` only looks, `--yes` asks nothing. At start Janus
checks by itself after a few seconds and says for example "Janus
1.0.0-rc.2 is in the Downloads folder. To update: start menu, Janus
update." Switch it off on the tab General ("C_heck for updates at start") or
in `settings.ini`:

```ini
[Update]
repository = wolfruht/janus
check_on_start = yes
```

`repository = none` means: only look in Downloads, never go to the
internet. An empty value means the official repository `wolfruht/janus`.
For the internet the updater needs `curl`.

**From the project folder** (if you built Janus from source):

```sh
./scripts/update.sh ~/Downloads/janus.zip
```

The script takes the new version from the zip file (the old folder is kept as
`janus.vorher`), rebuilds Janus and the Wine bridge and replaces the
installed files. Packages, Rust and the keyboard permissions stay untouched.
If Janus is running, it is stopped briefly and started again afterwards.
Without a zip file the script simply rebuilds the existing folder (or, for a
git repository, fetches the newest version first). `--dry-run` shows what
would happen; `janus --version` shows the installed version.

Like the installer, the script first asks for the language (default: the one
set in Janus) and then "Update Janus from … to …?". For the same or an older
version it warns and asks with "no" as the default, so the same version does
not end up on the computer again by accident. `-y`/`--yes` asks nothing,
`-l de` / `-l en` sets the language.

### Uninstall

```sh
./scripts/uninstall.sh                         # from the project folder
/usr/local/share/janus/scripts/uninstall.sh    # after the .run file
/usr/share/janus/scripts/uninstall.sh          # after the package
```

The script finds out by itself how Janus is installed: as a package
(.deb/.rpm, then through the package manager), from the .run file or
`install.sh` (`/usr/local`), or both. It also removes a separately installed
Wine bridge and the automatic start. The settings in `~/.config/janus` stay,
so a new installation finds them again; `--settings` deletes them too. More
switches: `-y`/`--yes`, `-n`/`--dry-run`, `-l de|en`.

### English file names (since 1.0.0-beta.7)

All file names are English, because English is the source language:
`install.sh` (formerly `installieren.sh`), `update.sh` (`aktualisieren.sh`),
`uninstall.sh` (new), `build-run.sh` (`run-datei-bauen.sh`),
`build-packages.sh` (`pakete-bauen.sh`), `login-screen.sh`
(`anmeldebildschirm.sh`), `install-wine-bridge.sh`, the settings program
`janus-settings` (`janus-einstellungen`), the menu entries
`janus-settings.desktop`, `janus-exercises.desktop` and
`janus-wine-bridge.desktop`, the sound theme folder `sound-themes`
(`klangthemen`) and the sounds (`role-button.wav` instead of
`rolle-schalter.wav`). `update.sh` and the .run file clean away the old names
when updating. What keeps working: the German long options, German sound
names in your own sound themes, the folder `klangthemen` and the old file
`einstellungen.ini`.

If you prefer to go step by step, everything is in the next section.

## Building on Linux Mint / Ubuntu / Debian

### 1. Install Rust (if not there yet)

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Janus needs Rust 1.75 or newer. Check with `rustc --version`.

### 2. System packages

```sh
sudo apt install build-essential speech-dispatcher at-spi2-core
```

`at-spi2-core` is normally already installed on Linux Mint, because Orca
needs it too.

For a braille display, `brltty` must be installed (mostly already there on
Mint) and you must be in the group `brlapi`. The installation script does
both.

### 3. Build

In the folder `janus`:

```sh
cargo build --release
```

The finished program is then in `target/release/janus`.

Braille needs no build option and no C library: Janus speaks BRLTTY's BrlAPI
protocol itself, in pure Rust. Only BRLTTY has to be installed, because it
brings the drivers for the braille displays.

### 4. Test

```sh
cargo test --workspace
```

All tests should pass with "ok".

### 5. Try it out

Play a fixed sequence (speaks through Speech Dispatcher if it is running):

```sh
cargo run --release -- --demo
```

Only text on the console, with a simulated 40-cell braille display:

```sh
cargo run --release -- --demo --console
```

Control it yourself interactively:

```sh
cargo run --release -- --sim
```

Then type commands and confirm with Enter, for example `tab`, `leer`,
`alttab`, `f`, `n`, `e`, `a`. `h` shows the help, `q` quits. The simulation
contains a Windows application in Wine (dialog "Save as"), a GTK application
(file list) and a web page in Firefox.

You replay real keys with `#` in front, exactly as if they came from the
keyboard: `#down`, `#h`, `#shift+h`, `#k`, `#enter`, `#esc`, `#janus+space`.
`janus` stands for Caps Lock. This way you can also try browse mode in the
console: `alttab` twice to Firefox, then `#down`, `#k`, `#2` …

More options: `janus --help`.

### Speech Dispatcher not running?

Janus looks for the socket at
`$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`. Start it with:

```sh
speech-dispatcher -d
```

If Janus does not find it, it writes the text to the console.

### Reading real Linux programs

```sh
cargo run --release
```

(Installed simply `janus`. Without options this is normal operation.)

Janus connects to the accessibility bus, switches on the programs'
accessibility (like Orca) and reports "Janus ready, N applications found".
When you then switch to another program with Alt+Tab, Janus announces the
application, the window and the focused element. If a program only reports
"window activated" and no focus when switching windows, Janus looks for the
focused element in the window itself. On MATE (window manager Marco) Janus
reads the name of the chosen window while tabbing with Alt held and shows it
on the display.

Important for testing:

* **Turn off Orca first** (Super+Alt+S), otherwise both speak.
* With `--no-keyboard` you type the Janus commands (`f`, `t`, `#down` …) in
  the terminal Janus runs in; otherwise they work in every program (see
  "Global keyboard").
* `--console` shows everything as text, if you want to follow the output.

The backend is tested with a real `dbus-daemon` and a simulated AT-SPI
application:

```sh
./scripts/test-atspi.sh
```

That needs no desktop and shows focus, object navigation, activating a check
box and browse mode on a small web page (loading, arrow keys, K, B, Shift+H,
opening a link).

**What the Linux backend can do:** read applications and windows, focus
changes with their surroundings (ancestors, siblings and children are loaded
on demand), states (checked, expanded, unavailable …), name changes, values
of edit fields, sliders and progress bars, terminal output, announcements of
the applications (e.g. notifications), new and finished programs, activating
(`DoAction`) and setting the focus (`GrabFocus`). Labels of fields that have
no name of their own come through the AT-SPI relation "labelled by", as with
Orca.

Also: **text cursor** (character, word or line when moving, e.g. in
LibreOffice and edit fields), **typing echo** (typed and deleted characters),
**lists, trees and tables** (arrow keys in Caja, PCManFM: the "active child"
or the selected entry is announced, cells with their text) and **tabs**.

**What is still missing:** table navigation by rows and columns with column
headers, menus in Wine programs, say all.

### Braille display

Braille is always included: Janus connects to BRLTTY by itself (its own BrlAPI
implementation in Rust, without libbrlapi). At start it says "Braille:
BRLTTY". If it says "none", the package `brltty` is missing. If nothing
arrives on the display, you are probably not in the group `brlapi` yet (check
with `id`; log out and back in once after adding). Janus registers with
BRLTTY for the whole graphical session (like Orca), not only for the terminal
it was started from.

**Braille display keys:**

| Key (as named in BRLTTY)       | Effect in Janus                                      |
|--------------------------------|------------------------------------------------------|
| line up / down                 | browse mode: line by line; otherwise object by object |
| window left / right (full or half) | scroll the line                                  |
| top / bottom (TOP, BOT)        | browse mode: start or end of the document            |
| cursor (HOME), back (RETURN)   | navigator back to the focus                          |
| routing key                    | text field: cursor to this place; browse mode: activate the element there; otherwise activate |
| braille keyboard (dots)        | text is typed into the program                       |
| Enter, Backspace, Tab, Escape, arrows, Home, End, Page up/down, Insert, Delete, F1–F12 | go to the program, also with Shift, Ctrl, Alt, Super |

BRLTTY keeps all other keys of the display (e.g. BRLTTY's settings menu);
Janus only registers the keys it does something with. Special keys from the
display need Janus's global keyboard (they go through the virtual keyboard).
Typed text goes through AT-SPI and follows the configured keyboard layout
(on X11). Ctrl or Alt together with a letter from the braille keyboard only
types the letter for now.

Technically: a thread of its own waits blocking on the connection to BRLTTY
and passes every packet to the main loop at once; nothing is polled, nothing
is dropped. Keys that already arrive while connecting are reported
afterwards. Writing to the display has a time limit of two seconds, so a
hanging BRLTTY never holds up speech.

In edit fields, text documents and the terminal the display shows the
current text line with the cursor (edit fields with their label in front,
e.g. "File name: letter.txt"). The section follows when the cursor runs over
the edge. Password fields only show asterisks.

In file lists and other tables, Janus announces the whole row once when
selecting it, the name first (e.g. "letter.txt, Text, 2 KiB, yesterday"),
even if the program reports every column separately.

Ubuntu/Mint start USB braille displays by themselves: as soon as the display
is plugged in, udev starts a BRLTTY instance of its own. An additionally
enabled `brltty.service` leads to two BRLTTY instances fighting over the
display, quitting and restarting all the time. Older Janus versions enabled
it; disable it with:

```sh
sudo systemctl disable --now brltty.service
```

and unplug the display once and plug it in again (or restart). Only a serial
display needs the service. Janus reconnects by itself when BRLTTY restarts or
the display is gone for a moment.

Check what is running: `systemctl list-units 'brltty*'` and
`journalctl -b -u 'brltty*' -n 40`.

### Orca starts along?

Janus switches on the programs' accessibility (`IsEnabled`), but no longer
the desktop switch "screen reader enabled" – Cinnamon starts Orca through it.
If an older Janus version already set it, reset it once (Janus points this
out at start):

```sh
gsettings set org.gnome.desktop.a11y.applications screen-reader-enabled false
gsettings set org.cinnamon.desktop.a11y.applications screen-reader-enabled false
```

### Chromium, Chrome, Edge and Electron programs

Since 1.0.0-beta.14 Janus reads Chromium-based programs **without**
`--force-renderer-accessibility`: Chromium, Google Chrome, Microsoft Edge,
Brave, Vivaldi, Opera and Electron programs such as VS Code, Discord or
Signal. Chromium only builds the accessibility tree of web contents when a
screen reader asks for it; Janus asks once per program as soon as it sees
it (the same calls Orca makes). The first time a program is noticed this
takes a moment.

Only if a Chromium program still shows no web contents (for example with
`--disable-renderer-accessibility` in its start command), start it once with
`--force-renderer-accessibility` and tell us which program it was.

### Troubleshooting: log

If a program is not read correctly:

```sh
janus --log
```

Janus then writes everything the programs report, and everything it says in
response, to `~/janus-log.txt`. Key presses are not logged; text on the
screen is, so do not open anything confidential while the log is running.

Tests without a desktop: `./scripts/test-atspi.sh` (focus, browse mode),
`./scripts/test-list-text.sh` (text cursor, echo, file list, tabs).

### Global keyboard

The global keyboard is on by itself (turn it off with `--no-keyboard`).
Janus reads the keyboard directly (through evdev, works on X11 and Wayland),
catches its own commands and passes everything else to the programs through
a virtual keyboard.

**Set up once** (log out and back in once afterwards):

```sh
sudo usermod -aG input $USER
echo 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' \
  | sudo tee /etc/udev/rules.d/99-janus-uinput.rules
echo uinput | sudo tee /etc/modules-load.d/janus-uinput.conf
sudo udevadm control --reload-rules
```

**Keyboards come and go:** keyboards that are unplugged, asleep or newly
registered after suspend (also Bluetooth and virtual keyboards of other
programs) are picked up again by themselves; new keyboards are found within
two seconds. Janus only says "Keyboard disconnected" when there has been no
keyboard at all for several seconds, and "Keyboard back" as soon as one
returns.

**Safety net:** Janus only grabs the keyboard if the virtual keyboard works.
If passing keys on fails, Janus releases the keyboard at once. When Janus
ends, the kernel releases it automatically. To quit: **Janus+Q** or Ctrl+C in
the terminal. If you only want to listen at first: `--no-grab` (Janus
commands then also reach the program).

The **Janus key** is **Caps Lock** or **Insert**. Pressing it twice quickly
toggles caps lock or insert as usual.

| Key                      | Effect                                    |
|--------------------------|-------------------------------------------|
| Janus + Tab              | read the focus                            |
| Janus + T                | window title                              |
| Janus + Up arrow         | current line (browse mode) or focus       |
| Janus + Right/Left arrow | next / previous object                    |
| Janus + Shift + Down arrow | interact with the object                |
| Janus + Shift + Up arrow | stop interacting (otherwise parent object) |
| Janus + Down arrow       | first child object                        |
| Janus + Backspace        | navigator to the focus                    |
| Janus + Enter            | activate the navigator object             |
| Janus + Space            | browse mode → focus mode; from focus mode region by region up to the whole document and window, then focus mode |
| Janus + Shift + Space    | back to the next smaller region |
| Janus + Ctrl + Space     | browse mode at once for the whole document or window, read it all |
| Janus + B                | browse mode on open on/off (saved); B for "browse mode on open" |
| Janus + F1               | context help: what can I do here?         |
| Janus + P                | position: where is the element in the window? ("top left") |
| Janus + K                | keyboard help on/off: only describe keys  |
| Janus + E                | exercises (introduction)                  |
| Janus + V                | voice command (V = Voice), again: stop listening |
| Janus + Shift + V        | dictate into the edit field               |
| Janus + Ctrl + V         | switch speech recognition (Vosk / Whisper) |
| Janus + F12              | time; with Shift the date                 |
| Janus + F5               | rebuild the browse mode buffer            |
| Janus + Page up/down     | scroll the braille display                |
| Janus + H                | help                                      |
| Janus + J                | settings (as in JAWS)                     |
| Janus + Q                | quit Janus                                |
| Ctrl                     | stop speech                               |

The keys are the same in both languages; the language only changes what
Janus says. The letters follow the English word (T = Title, H = Help,
K = Keyboard help, E = Exercises, P = Position, B = Browse mode on open,
Q = Quit; J as in JAWS), and every combination has exactly one meaning.
Automatic tests check this, and also the shortcuts in the settings window
(per language and tab, without double assignments).

### Windows programs in Wine (Wine bridge)

Janus also reads Windows programs running in Wine – without you having to set
anything up:

1. Janus watches which window is in front (through X11). It recognises a
   Wine program by the window class (`notepad.exe`), the process
   (`wine64-preloader`) or the command line (`….exe`), so also with Proton.
2. When a Wine program comes to the front, Janus starts the small Windows
   program `janus-wine-bridge.exe` in its Wine environment (`WINEPREFIX`) –
   once per environment.
3. The bridge reads the windows and controls there and sends them to Janus
   through a local connection. From then on everything works as with Linux
   programs: focus, object navigation, Janus+Enter to activate, role sounds,
   braille.

**What the bridge can read:** the standard Windows controls that Wine draws
itself – buttons, check boxes, radio buttons, edit fields (with the label in
front as the name, passwords protected), combo boxes, lists with their
entries, sliders, progress bars, labels, groups, windows and dialogs. That
covers many classic Windows programs and dialogs.

**What does not work yet:** menus, list views with columns (SysListView32),
tree views, tab texts and programs with their own controls (Delphi, Qt,
Electron, games). MSAA/UI Automation comes into the bridge next for that.

**Security:** the connection only runs over `127.0.0.1` and is protected by
a random key that only Janus and the bridge it started know
(`$XDG_RUNTIME_DIR/janus/bridge`, readable only by you).

**Building:** the installation script builds the bridge along (`mingw-w64`
and the Rust target `x86_64-pc-windows-gnu`) and puts it into
`/usr/local/lib/janus/`. By hand:

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge
```

Janus then also finds the bridge directly in the `target` folder. Starting it
by hand works too: `wine janus-wine-bridge.exe` (Janus must be running). Log
of the bridge: `$XDG_RUNTIME_DIR/janus/bridge-*.log`.

**Try it without Wine:**

```sh
xvfb-run -a ./scripts/test-wine-bridge.sh
```

This starts a virtual X server, a simulated Wine window and a bridge with
simulated Windows controls (dialog "Save as"). Janus runs without options,
reads the dialog, toggles a check box through the bridge and follows the
focus into a list.

If no bridge is connected, Janus says "notepad, Windows program, …" when
switching and, on Janus+Tab, that the content cannot be read yet. If you
start the **Windows version** of Janus itself in Wine, it notices (through
`wine_get_version`) and advises starting Janus on Linux.

### Installing and setting up the Wine bridge separately

Since 1.0.0-beta.21 the Wine bridge has **its own package**: every GitHub
release has `janus-wine-bridge_<version>_amd64.deb`,
`janus-wine-bridge-<version>-1.x86_64.rpm` and the plain
`janus-wine-bridge-<version>.exe`. The package only puts
`/usr/lib/janus/janus-wine-bridge.exe` in place and needs the package
`janus`:

```bash
sudo apt install ./janus-wine-bridge_1.0.0~rc.1_amd64.deb   # Debian, Ubuntu, Mint
sudo dnf install ./janus-wine-bridge-1.0.0~rc.1-1.x86_64.rpm # Fedora
```

(GitHub turns the tilde in the download names into a dot.) Building the
packages yourself: `./scripts/build-bridge-packages.sh` (needs mingw and the
Rust target `x86_64-pc-windows-gnu`; `-e file.exe` takes a ready bridge;
`build-packages.sh -m` builds them along with Janus).

**Nothing has to be searched for:** when you open the first Windows program
without the bridge, Janus says "Windows program detected. The Wine bridge is
still missing …" and opens a short question:

* **Install now** (Alt+I, also Enter): a terminal opens and fetches the
  ready bridge for your Janus version – from the Downloads folder
  (`janus-wine-bridge…`.deb/.rpm/.exe) or from the GitHub release, with
  checksum. Only if there is none does it build the bridge from the source
  code (gets mingw and rustup, takes a few minutes). It asks for your
  password. Afterwards just switch back to the Windows program, Janus
  starts the bridge by itself.
* **Later** (Alt+L): Janus asks again the next time Janus starts.
* **Don't ask again** (Alt+D): switch it off; switch it on again on the tab
  **Wine** with "Offer to install when the bri_dge is missing".

The package brings the source code of the bridge along
(`/usr/share/janus/source`, only the core and the bridge, about 450 KB); it
is built in `~/.cache/janus/bridge-source`. By hand it works the same way, as
a normal user:

```bash
/usr/share/janus/scripts/install-wine-bridge.sh
```

Without an argument the script (German and English) first fetches the
ready bridge as described above; `-b`/`--build` builds right away. It also
takes a project folder, the `janus.zip` with the source code, a ready
`janus-wine-bridge.exe` or the package `.deb`/`.rpm`. If rustup or mingw are
missing for building, it offers to install them; it uses the bundled source
code and only asks if it finds none at all. The bridge goes next to the existing Janus installation
(`/usr/lib/janus` for the package, `/usr/local/lib/janus` for the .run
file). Janus does not need a restart: it finds the bridge by itself with the
next Windows program in Wine. More switches: `-y`/`--yes`, `-n`/`--dry-run`,
`-u`/`--uninstall`, `-l de|en`.

The start menu has **Janus Wine bridge** for this. It opens the settings
window directly on the tab **Wine** (otherwise Janus+J, then Alt+W):

* read Windows programs in Wine (on/off, after restarting Janus)
* whether the bridge is installed and where, and whether Wine is there
* Wine program (empty = the program's own Wine, for example with Proton)
* own bridge file (empty = the installed one)
* write a bridge log (for troubleshooting)
* offer to install when the bridge is missing (the question above)
* button **Install or rebuild the Wine bridge …**: opens a terminal with the
  script above, because it asks for the password.

In the file:

```ini
[Wine]
program =
bridge_file =
log = yes
offer_install = yes
```

### Settings (Janus+J)

Janus+J opens the settings window (as in JAWS) (also in the start menu under
Accessibility: "Janus Settings"). It is a normal GTK window, so Janus reads
it itself. Tabs:

| Tab        | Settings                                                         |
|------------|------------------------------------------------------------------|
| Speech     | module, language, voice, rate, pitch, volume, punctuation        |
| Braille    | use the display, show the text cursor, label before fields       |
| Keyboard   | Janus key, own Alt+Tab, typing echo (characters/words)           |
| Sounds     | sound theme, role sounds, playback program (aplay, pw-play, paplay) |
| General    | announce window titles, browse mode on open, focus follows the browse cursor, check for updates, GitHub repository, update now, language of Janus |
| Wine       | Wine bridge on/off, Wine program, own bridge file, log, offer to install, install |
| Vision     | focus frame, frame colour and width, large print window, font size, colours |
| Voice input | recognizer (Vosk/Whisper), language, model files, stop on silence, maximum time, install button |

Buttons: **Test** speaks a sentence with the chosen values, **Apply** saves,
**OK** saves and closes, **Cancel** or Escape closes without saving. Every
label has a shortcut (Alt + underlined letter); the shortcuts are unique per
tab, also against the tabs and the buttons.

All fields can be reached with **Tab** in focus mode (Ctrl+Page down/up
changes the tab) and in **browse mode** with the arrows; Janus reads every
line with its label ("Rate, edit field, 0"). `janus-settings --self-test`
checks this on every run of the automatic tests: labels for the screen
reader, tab order tab by tab, unique shortcuts, saving and reading.

Everything is in the file `~/.config/janus/settings.ini`, which you can also
edit by hand (every line has a comment). Janus still reads an older
`einstellungen.ini` and replaces it on the first save. Janus applies every
change at once and says "Settings applied". Only another sound theme and the
Wine bridge take effect after restarting Janus. Options on the command line
(e.g. `--role-sounds off`) take precedence over the file.

The window loads GTK 3 at run time (present on every Mint/Ubuntu) and needs no
additional packages.

### For people with low vision: focus frame and large print

The tab **Vision** of the settings window (or `[Vision]` in the file) has two
helps for people who can still see something:

* **Focus frame:** a strong, coloured frame around the focused element, in
  browse mode around the current element and during object navigation around
  the navigator object. Colour (orange, yellow, red, green, blue, pink, white
  or `#rrggbb`) and width (2 to 20 pixels) can be set. The frame consists of
  four narrow windows that bypass the window manager: they take no focus and
  appear neither in the taskbar nor when switching windows. It works on X11
  (MATE, Cinnamon, Xfce …), not yet on Wayland and not yet in Wine programs.
* **Large print window:** shows everything Janus says in large, bold print
  (12 to 120 points) with strong contrast: yellow on black, white on black or
  black on white. It shows the last three announcements, stays above other
  windows, never takes the focus and is not in the taskbar.

```ini
[Vision]
focus_frame = yes
frame_color = yellow
frame_width = 8
large_print = yes
font_size = 48
colors = yellow-on-black
```

Both are off at first, because blind users do not need them.

### For newcomers: exercises, keyboard help, context help

Three helps make starting easier:

* **Janus + E – exercises** (introduction, as in VoiceOver): Janus explains
  the Janus key and guides you step by step through the most important keys.
  Every step is an exercise: "Press Janus plus T to hear the window title."
  Janus waits for the right combination, runs it, praises ("Right.") and says
  the next step. For a different combination Janus says what it would have
  done and repeats the task. Normal keys still go to the program. **Escape**
  ends the exercises, Janus + E starts again. The exercises: title (Janus+T),
  focus (Janus+Tab), next object (Janus+Right arrow), position (Janus+P),
  browse mode (Janus+Space), read the whole window (Janus+Ctrl+Space),
  keyboard help on and off (Janus+K), context help (Janus+F1); at the end
  Janus mentions Janus+H, Janus+J, Janus+B and Janus+Q. The exercises are
  also in the start menu as **Janus Exercises** under Accessibility; behind
  it is `janus --exercises` (short `-u`). If Janus is already running, the
  exercises start in that Janus; otherwise Janus starts and begins with the
  exercises right away. The message for this goes through a folder only your
  own user can read, and it knows only this one command.

  **Exercise window for trainers and teachers:** during the exercises a
  window **"Janus – exercises"** shows in large, high-contrast letters what
  is happening: "Exercise 3 of 9", a progress bar, the keys being looked for
  ("Keys: Janus + Right arrow"), the instruction as Janus reads it, and the
  answer to the last attempt – green for right, red for "Not quite, that
  was: …". It stays on top but **never takes the focus**, so the learner
  keeps working in the program. Escape closes it along with the exercises;
  after the last exercise it stays for two minutes. It shows only the
  exercises, never what is typed.
* **Janus + K – keyboard help:** while it is on, Janus says for every key
  what it would do and runs nothing: "Janus plus T: read the window title",
  in browse mode "H: next heading", otherwise "Tab: goes to the program".
  Modifier keys alone are only named and not passed on, so Alt does not open
  a menu bar either. Janus + K turns it off again.
* **Janus + F1 – context help:** says what you can do right now, depending
  on the mode: in browse mode the reading keys and what Janus + Space does
  next, in focus mode how to get back, plus a tip for the focused element
  ("List: arrows select, Enter opens"). During the exercises it repeats the
  current task.

Ideas for later: a welcome on the very first start offering the exercises; a
short guide with the ten most important keys as text and as audio.

### Region browse mode

**Janus + Space** works the same everywhere – in programs, in Thunderbird,
in e-mails and on web pages:

* In **browse mode of a whole document** (for example a web page) it switches
  to **focus mode**, as usual.
* From **focus mode** (or where there is no browse mode yet) it builds browse
  mode only for the **smallest region** around the focus: for example the
  toolbar, the list, the table, the menu or the dialog you are in. Janus
  announces it ("Region: Format, toolbar").
* **Janus + Space once more** takes the next larger region – through the
  **whole document** (for example the whole e-mail) up to the **whole
  window**. The next press after that switches back to focus mode ("Focus
  mode"), and everything starts again.
* **Janus + Shift + Space** goes back to the next smaller region; at the
  smallest one you hear "smallest region".
* Up/Down arrow, Ctrl+Home/End and quick navigation (B, E, K …) stay in the
  region; at the edge you hear "start of region" or "end of region".
* The region stays as long as the focus is in it.
* If you do not want to step through: **Janus + Ctrl + Space** takes the
  whole document or window at once; **Escape** in focus mode goes back to
  browse mode of the whole document.

Unnamed boxes that programs only use for layout do not count as regions.

### Browse mode by hand

If Janus does not recognise a window as a document (dialogs, help windows,
some programs) or browse mode did not work:

* **Janus + Ctrl + Space** builds browse mode at once for the whole document
  or window (Janus + Space goes region by region).
* **Janus + F5** rebuilds the buffer, reading everything fresh from the
  program, e.g. when a page has changed.

With Janus + Ctrl + Space, after the overview (headings, links, form fields)
Janus reads everything from the top; the cursor is at the start afterwards.
**Ctrl** stops reading. (The cursor does not move along while reading yet;
that comes with a real "say all".)

Forced browse mode stays as long as the focus stays in the window; Janus +
Space switches to focus mode as usual.

**Browse mode on open:** in the settings window (tab General) or with
`browse_on_open = yes` under `[General]`, every program starts in browse mode
for the whole window (default: on). Left/Right arrow reads character by
character, Up/Down arrow goes from element to element, so you also reach
elements the Tab key does not get to. Menus and edit fields switch to focus
mode by themselves. Turn it off with `browse_on_open = no` or faster with
**Janus + B** ("Browse mode on open off" or "on"); this is saved in the
settings file right away.

**The system focus follows the browse cursor** (like NVDA, default: on).
When the browse cursor lands on an element that can have the focus – a file
in the file manager (PCManFM, Caja), a table cell, a list entry, a button, a
link – Janus quietly moves the real focus there too, without announcing it
twice and without leaving browse mode. So Delete, the context menu, Ctrl+C
or F2 act on exactly the file you are on, and Enter opens it. Edit fields,
menus and terminals do not get the focus this way, otherwise you would end
up in focus mode by accident. If a program does not accept the focus for an
entry, Janus selects it through its list instead. Switch it off in the
settings window (tab General, "In browse mode the s_ystem focus follows the
browse cursor") or with `focus_follows_browse = no` under `[General]`.

Browse mode, regions and reading apply to Windows programs in Wine just the
same: the Wine bridge delivers its tree to the same core.

### Where am I? (Janus + P)

In browse mode the arrows only go up and down; you do not hear where an
element is on the screen. **Janus + P** ("position") tells you for the
current element (in browse mode) or the focus or navigator object: "top left
of the window", "top centre", "middle right", "in the centre", "bottom right"
… The window is divided into nine fields for this, a third each for top,
middle, bottom and left, centre, right; the centre of the element decides. In
Wine programs the position is not known yet.

### Voice input (Janus + V)

Janus listens only when you ask it to, and recognizes speech **offline on
your computer**: nothing goes to the internet, and neither the sound nor the
recognized text is stored or written to the log.

| Keys | What happens |
| --- | --- |
| Janus+V | speak a **voice command**; press again to stop listening right away |
| Janus+Shift+V | **dictate** text into the edit field that has the focus |
| Janus+Ctrl+V | switch speech recognition between **Vosk** and **Whisper** |
| Janus+F12 | say the time; with Shift the date (also as voice commands) |

A rising double tone means "listening", a falling one "recognizing". Janus
stops by itself after a pause of 1.5 seconds (can be switched off) or after
30 seconds at the latest. Dictation never goes into password fields.

**Voice commands** (German and English, whole words; the longest match wins):
"What time is it?", "date", "title", "focus", "where am I", "browse mode",
"read all", "browse mode on open", "help", "keyboard help", "what can I do
here", "settings", "exercises", "refresh", "next object", "previous
object", "click", "stop", "switch recognition", "dictate", "quit Janus".
Janus says what it did not understand.

**Dictating:** speak punctuation as words: "comma", "period", "question
mark", "exclamation mark", "colon", "semicolon", "new line", "new
paragraph" (in German "Komma", "Punkt", "Fragezeichen", "neue Zeile" …).
After the end of a sentence the next word starts with a capital letter.
Janus reads back what it wrote.

**Two recognizers, switchable:**

* **Vosk** – fast and small (about 60 MB), good for commands. Lower case,
  no punctuation of its own.
* **Whisper** (whisper.cpp) – more accurate, writes capital letters and
  punctuation itself, needs more computing power (about 500 MB) and takes a
  moment longer.

**Setting up from Janus:** simply press **Janus+V**. If no recognition is
set up yet, Janus says so and opens the window **"Set up voice input"**. It
asks: **Set up Whisper** (Alt+W), **Set up Vosk** (Alt+V), **Both** (Alt+B)
or **Cancel** (Alt+C); the check box **Larger, more accurate models**
(Alt+L) takes the big models. Janus sets the chosen recognition right away
and opens a terminal that downloads everything (and asks for your password
if packages are missing). Afterwards press Janus+V again – Janus does not
need to restart. The same window opens from the settings (Janus+J, tab
*Voice input*, button *Set up voice input*, Alt+E), from the start menu
entry **"Janus set up voice input"** or with `janus-settings --setup-voice`.
By hand in a terminal:

```bash
/usr/share/janus/scripts/install-voice.sh          # asks: Vosk, Whisper or both
/usr/share/janus/scripts/install-voice.sh --both --large   # larger, more accurate models
```

(With the .run file: `/usr/local/share/janus/scripts/install-voice.sh`.)
Everything goes to `~/.local/share/janus/voice`; the language of the models
follows Janus (German or English). `janus --voice-status` shows what Janus
finds. Recording uses `parec`, `pw-record` or `arecord`, whichever is there.

Own files work too (settings.ini, section `[Voice]`): `vosk_model`
(folder), `vosk_library` (libvosk.so, e.g. from `pip install vosk`),
`whisper_program`, `whisper_model`, `recorder`, `language`,
`stop_on_silence`, `max_seconds`.

### Text console (without a desktop)

Janus also works where there is no graphical desktop: on the text consoles
(Ctrl+Alt+F3 to F6), on a server, or when the desktop does not start. Like
the screen readers Fenrir and Speakup, it reads the visible console from
`/dev/vcsa` and `/dev/vcsu`. Speech (Speech Dispatcher), braille (BRLTTY),
the Janus key, voice commands and remote control work as on the desktop.

Janus notices by itself that there is no desktop (no `DISPLAY`, no
`WAYLAND_DISPLAY`) and then uses the console. By hand:

```bash
janus --backend console &       # after logging in on the console
```

What Janus does on the console:

* When you switch consoles it says "Console 3" and the line with the cursor
  (for example the prompt).
* Typed characters are echoed, deleted characters too; several characters
  at once (Tab completion) are read as a whole.
* **New output** is read automatically: after scrolling only the new lines,
  at most the last five lines of a long output (Ctrl stops speech).
* Arrow keys: one step left or right reads the character, a bigger jump the
  word, up and down the whole line.
* The braille display shows the line with the cursor.
* **Reading the screen:** Janus+Space switches to browse mode for the screen
  (arrows read line by line and character by character, Janus+Space again
  back to typing); **Janus+Ctrl+Space reads the whole screen**.
* Janus+T says which console you are on, Janus+F12 the time.

**Start by itself after login on the console:**

```bash
/usr/share/janus/scripts/console-autostart.sh on     # off switches it off again
```

This adds a small marked block to `~/.profile`. Janus then starts on a real
console (tty1 to tty63) after logging in, not on the desktop and not over
SSH, and ends when you log out, so nobody keeps hold of the keyboard
afterwards. (With the .run file the script is in
`/usr/local/share/janus/scripts/`.)

**Permissions:** the console belongs to root. The installation adds a udev
rule (`70-janus-console.rules`, `TAG+="uaccess"`): whoever sits at the
computer in the active session may read the visible console. That is what
can be seen on the screen anyway. Janus only ever reads the console that
is currently visible and never writes into it. After installing, log in
again once.

**Not yet:** the login prompt itself ("login:") before logging in (use
BRLTTY for that), dictation into the console (Janus says so), and programs
that redraw the whole screen all the time (for example `htop`) are read
every time they change; Ctrl stops speech.

### Extensions (your own commands in Rust)

Extensions give Janus new commands with their own keys, for example
"announce the weather" or "announce the battery". Each extension is a small
Rust program of its own; Janus starts it itself and talks to it through
simple lines of text. If an extension crashes, Janus keeps running.

**Create an extension – without knowing Rust:** in the start menu
**Janus Create extension** (or `janus-ext new` in a terminal). The
assistant asks step by step:

1. A name, for example "Weather report", and what it does in one sentence.
2. For each command, what it should do:
   * say a fixed text,
   * say what a terminal command prints (for example `date`, `acpi -b` for
     the battery, `uptime -p`, `curl -s wttr.in/Berlin?format=3`),
   * say the time with seconds or the calendar week,
   * nothing – you program it yourself in Rust.
3. A description for the keyboard help and the key. It suggests a free key
   (Janus+F11, Janus+Shift+F11 …); it refuses keys of Janus and of other
   extensions and says whom they belong to.

Then it creates the project in `~/janus-extensions/NAME`, builds it,
installs it, asks about permissions and loads it into the running Janus –
the key works at once. Janus+H lists the commands of all extensions,
Janus+K (keyboard help) says "extension Weather report" on their keys.

**Working on it (like the Script Manager of NVDA):**

```bash
janus-ext edit weather-report    # open src/main.rs in the editor, then build and reload
janus-ext build weather-report   # build, install, Janus reloads
janus-ext try weather-report     # try without Janus: shows what it would say
janus-ext list                   # all extensions, on/off, keys
janus-ext enable clock           # switch on (asks about permissions)
janus-ext disable clock          # switch off
janus-ext remove weather-report  # remove (the source code stays)
janus-ext pack weather-report    # share as the file weather-report-1.0.0.janus-extension
janus-ext install FILE           # install such a file (or a folder)
```

Building needs Rust (`cargo`); Janus brings the source of the helper crate
along (`/usr/share/janus/source`), nothing is downloaded.

**Example "Clock":** comes ready (`extensions/clock`, in the package under
`/usr/share/janus/extensions/clock`) and is off at first. Switch it on with
`janus-ext enable clock`: Janus+F11 says the time with seconds,
Janus+Shift+F11 the calendar week and the day of the year.

**Extension "Demonstration":** also comes ready (`extensions/demo`) and is
off at first: `janus-ext enable demo`. Janus+F9 records microphone and
Janus, Janus+Shift+F9 switches the virtual microphone for conferences (see
"Demonstrations: recording and virtual microphone").

**Programming it yourself:** an extension consists of `extension.ini`
(name, keys, permissions) and a Rust program using the helper crate
`janus-extension`:

```ini
[extension]
id = weather-report
version = 1.0.0
api = 1
run = weather-report

[name]
en = Weather report
de = Wetterbericht

[permissions]
events =            # focus, foreground – only if needed

[keys]
weather = janus+ctrl+f11

[commands]
weather.en = Announce the weather
weather.de = Wetter ansagen
```

```rust
use janus_extension::{Context, Extension};

struct Weather;

impl Extension for Weather {
    fn command(&mut self, cx: &mut Context, name: &str) {
        if name == "weather" {
            let text = cx.run_command("curl -s 'wttr.in/Berlin?format=3'");
            cx.speak_now(&text);
        }
    }
}

fn main() {
    janus_extension::run(Weather);
}
```

`Context` offers: `speak` (after what Janus is saying), `speak_now`
(at once), `braille`, `sound` (a sound from the sound theme), `log` (to the
log), `tr("German", "English")`, `ui_language`, `local_time` (with
`iso_week`), `run_command`, `dir`. Optional are `start`, `focus`,
`foreground`, `language_changed` and `shutdown`. Important: never use
`println!` – standard output is the line to Janus.

**Permissions and safety:**

* Without special permissions an extension may speak, show braille, play
  sounds and have its own keys.
* `events = focus` (which element has the focus) or `foreground` (which
  window is in front) it only gets if you allow it when switching it on.
  Password fields never send their content or length.
* No extension sees typed keys, only its own commands. Keys come from
  `extension.ini`; keys of Janus always win.
* Janus drops more than 50 messages per second or lines over 64 KiB. If an
  extension crashes, Janus restarts it after 1, 5 and 30 seconds; after the
  third crash in 10 minutes it stays off.
* An extension is a program with your rights: only switch on extensions
  from a trustworthy source. `janus -E` (`--no-extensions`) starts Janus
  without extensions.

Own extensions are in `~/.local/share/janus/extensions`, on/off and
permissions in `~/.config/janus/extensions.ini` (an own key goes there too:
`key.weather = janus+u`). The protocol (JSON lines, API 1) is described in
the concept for extensions and translations.

### Demonstrations: recording and virtual microphone

For a presentation, a tutorial or a video call you often want others to
hear **you and Janus together**. The add-on program **janus-demo** (comes
with Janus) does that, in two ways that can also run at the same time:

* **Recording into a file:** microphone and everything the sound card plays
  (speech, sounds of Janus) end up together in one WAV file, by default in
  the folder `Music/Janus-Aufnahmen` (German name kept on purpose, so the
  folder is the same in both languages).
* **Virtual microphone for conferences:** Zoom, Jitsi, Teams, Discord or the
  browser see a new microphone **"Janus-Vorfuehrung"**. Choose it there as
  microphone, and the others hear you and Janus.

Nothing of it goes to your loudspeakers, so there is no echo. Easiest is the
extension **"Demonstration"** (off by default; switch it on once with
`janus-ext enable demo`, then restart Janus):

| Keys                | Function                                              |
| ------------------- | ----------------------------------------------------- |
| Janus + F9          | start or stop recording (microphone and Janus)       |
| Janus + Shift + F9  | virtual microphone "Janus-Vorfuehrung" on or off      |
| Janus + Ctrl + F9   | what is running                                       |

Janus speaks the result, for example "Recording (microphone and Janus):
janus-2026-12-15-203812.wav". Everything also works in the terminal:

```sh
janus-demo record                 # start recording (with microphone)
janus-demo record --no-mic        # only Janus, without microphone
janus-demo record ~/demo.flac     # own file name, also FLAC
janus-demo stop-recording         # stop recording
janus-demo mic-on                 # virtual microphone on
janus-demo mic-off                # virtual microphone off
janus-demo status                 # what is running
janus-demo stop                   # stop everything
```

German commands work too (`aufnehmen`, `aufnahme-beenden`, `mikrofon-an`,
`mikrofon-aus`, `stopp`). It needs PipeWire or PulseAudio and the programs
`pactl` and `parec` from `pulseaudio-utils` (`sudo apt install
pulseaudio-utils`). Good to know:

* The sound card output contains **everything** that plays – also music or
  a video playing at the same time.
* The recording contains everything Janus reads aloud. The file can only be
  read by you (permissions 0600); passwords are only spoken as "star" anyway.
* Headphones are best for the virtual microphone, so the microphone does not
  pick up the loudspeakers a second time.

### Remote control from a terminal, also over SSH

A running Janus can be controlled from any terminal of the same user, also
from another computer through SSH. What Janus says then also appears in that
terminal, so the screen reader on the other computer can read it.

```bash
ssh wolfram@berlin-pc
janus --send title            # one command; the answer appears right away
janus --send time
janus --send say Hello from Augsburg
janus --send "focus; next"    # several commands, separated by ;
janus --remote                # session: one command per line, q ends
```

Commands are words in English or German: `title`, `focus`, `line`, `next`,
`previous`, `parent`, `child`, `click`, `stop`, `time`, `date`, `where`,
`browse`, `read all`, `region`, `refresh`, `keys`, `keyboard help`,
`context help`, `settings`, `exercises`, `browse on open`, `voice`,
`dictate`, `switch voice`, `braille forward`, `braille back`,
`quit janus`, `say TEXT`. Real keys go with `#`, exactly as if pressed on
the keyboard: `#tab`, `#enter`, `#alt+f4`, `#ctrl+l`, `#janus+t`,
`#janus+space`, `#down`, `#f5`. `help` lists everything.

Only the same user can control Janus: the commands go through the folder
`$XDG_RUNTIME_DIR/janus` (mode 0700); over SSH without that variable Janus
uses `/run/user/UID` as on the desktop. What Janus says is only written
there while a remote control is connected, and that file disappears with it.
Password fields only say "star" as always. In the remote control, Janus does
not log keys either.

### Activating with Enter

In browse mode **Enter** and **Space** activate every element without a
mouse: Janus uses the element's matching action ("activate", "click",
"press", "open" …). If an element has none (entries in the file manager,
table cells, some tabs), Janus gives it the focus and presses Enter for it,
as you would yourself. Edit fields and combo boxes switch to focus mode. In
Wine programs buttons click through a window message, list entries are
selected and opened with Enter. Janus never uses mouse movements or
simulated clicks.

### Browse and focus mode (web pages)

When the focus lands in a web page (Firefox, Chromium, Thunderbird …), Janus
loads the whole page into a virtual buffer and announces how many headings,
links and form fields it has. You are then in **browse mode**:

| Key                   | Effect                                         |
|-----------------------|------------------------------------------------|
| Down / Up arrow       | next / previous line                           |
| Right / Left arrow    | characters                                     |
| Home / End            | read the line                                  |
| Ctrl + Home / End     | start / end of the page                        |
| Page up / down        | 25 lines                                       |
| H, 1 to 6             | heading, heading of a level                    |
| K                     | link                                           |
| F, B, E               | form field, button, edit field                 |
| X, R, C               | check box, radio button, combo box             |
| L, I                  | list, list item                                |
| T, G                  | table, graphic                                 |
| Shift + letter        | backwards                                      |
| Enter / Space         | open a link, press a button, enter a field     |
| Tab                   | goes to the page, Janus follows the focus      |

In edit fields Janus switches to **focus mode** by itself (sound
"focus-mode"): all keys then go to the page. **Escape** leads back to browse
mode of the whole page; **Janus + Space** reads region by region from there
(see "Region browse mode").

### Language: German and English

Janus speaks German or English: announcements, roles, states, help, the
settings window and the settings file. The default is "like the system"
(German if `LANG` starts with `de`, otherwise English). Change it in the tab
General or in the file:

```ini
[General]
interface_language = english     ; auto, german, english
```

In German the same line is `[Allgemein]` / `oberflaeche = englisch`. The file
understands both spellings and is saved in the interface language. If no
language is set for speech, the voice speaks the interface language.
`janus --help`, the scripts and the packages are bilingual too; a few error
messages in the terminal are still German.

### Alt+Tab: own window switcher

Janus handles Alt+Tab itself, so switching windows sounds the same
everywhere – whatever desktop is running:

| Key (Alt held)             | Effect                                     |
|----------------------------|--------------------------------------------|
| Tab / Shift+Tab            | announce the next / previous window        |
| arrow keys                 | also forward and back                      |
| release Alt or Enter       | bring the chosen window to the front       |
| Escape                     | cancel, nothing changes                    |

The first window announced is the one used last, as usual. The title is also
shown on the braille display. Wine programs are in the list.

Where it works:

* **X11**, with every window manager (MATE/Marco, Cinnamon, Xfce, KDE, GNOME
  on X11, Openbox, i3 …). Janus reads the window list the way taskbars do.
* **Wayland** with wlroots compositors and all that offer the protocol
  `wlr-foreign-toplevel-management` (Sway, Hyprland, labwc, Wayfire, river …).
* **GNOME and KDE on Wayland** do not allow any other program to list windows
  and bring them to the front. There Alt+Tab stays with the desktop; Janus
  says at start "Alt+Tab: desktop switcher". After switching, Janus announces
  the window and the focus as everywhere.

Independently of that, Janus announces the window title after every window
switch (also by mouse or desktop shortcut) if the program itself reports no
focus.

To turn it off, if you want the desktop's switcher: `janus --no-alt-tab`.
Janus needs the global keyboard for this; with `--no-grab` or
`--no-keyboard` Alt+Tab also stays with the desktop.

### Interacting (as in VoiceOver)

With object navigation (Janus + Left/Right arrow) groups such as toolbars,
lists or tab lists count as **one** element, e.g. "Format, toolbar, 3 items".
**Janus + Shift + Down arrow** goes in ("Interacting with Format, toolbar,
Bold, button"); the arrows then only move within the toolbar. **Janus +
Shift + Up arrow** brings you out again ("Interaction ended"). Groups can be
nested. If the focus moves out of a group, the interaction ends by itself.

### Sound themes

Janus plays sounds for **roles** (button, check box, link, heading …), for
**states** (checked, expanded …) and for **events** (focus mode, browse mode,
page loaded, edge …). The theme **standard** in the folder `sounds/standard`
is bundled.

```sh
janus --sound-themes                  # themes found and missing sounds
janus --sound-theme mytheme           # theme by name or folder
janus --role-sounds instead           # sound instead of the role name
janus --role-sounds additional        # sound and role name (default)
janus --no-sounds                     # no sounds at all
```

With **instead** Janus says, for example, only "Search" with the button
sound instead of "Search, button" – like audio themes in NVDA.

**Creating your own theme:** create a folder under
`~/.local/share/janus/sound-themes/`, e.g. `mytheme`, and put files in it
named like the sounds: `role-button.ogg`, `role-link.wav`, `focus-mode.ogg` …
(the earlier German names like `rolle-schalter.ogg` still work). **OGG, OGA,
WAV and FLAC** are allowed. If a sound is missing, Janus simply speaks the
word. A `theme.ini` is optional:

```ini
name = My theme
description = Soft sounds
roles = instead
volume = 70
# map other file names
role-button = click.ogg
```

All sound names are in `crates/janus-core/src/sounds.rs` (`ALL_KEYS`);
`janus --sound-themes` shows which ones a theme still lacks. The standard
theme can be generated again or copied as a template:

```sh
cargo run -p janus-sound --example standard-theme -- ~/.local/share/janus/sound-themes/mytheme
```

**Playback program.** Sounds are played through one of three programs:
`aplay` (ALSA, WAV only), `pw-play` (PipeWire) or `paplay` (PulseAudio). The
packages bring them along (`alsa-utils`, `pipewire-bin`, `pulseaudio-utils`;
install them by hand with `sudo apt install alsa-utils pipewire-bin
pulseaudio-utils`). Which one Janus uses is set in the settings window, tab
**Sounds**, field **Playback program** (Alt+M), or in the file:

```ini
[Sound]
player = automatic     ; automatic, aplay, pw-play, paplay
```

**Automatic** takes aplay, else pw-play, else paplay. If the chosen program
does not work (missing, no access to the sound card …), Janus takes the next
one by itself, plays the sound again with it and keeps it. With aplay Janus
computes the volume of the theme into the sound itself. The button **Test**
in the settings window plays the start sound with the chosen program.

**Hearing nothing?** `janus --sound-test` plays the start sound with every
program one after another and says which ones work and which one Janus
takes:

```
Each player now plays the start sound. Listen:
  aplay: played
  pw-play: played
  paplay: not installed
Set: automatic
Janus uses: aplay
```

If Janus finds no program at all, it says so at start ("Sounds are silent:
no player installed"). Another program can be set with the environment
variable `JANUS_PLAYER`.

---

## Building for Windows

### Directly on Windows

1. Install Rust from https://rustup.rs (MSVC variant, plus the "Build Tools
   for Visual Studio" with C++).
2. In the folder `janus`: `cargo build --release`
3. Result: `target\release\janus.exe`

### Cross-build from Linux

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Result: `target/x86_64-pc-windows-gnu/release/janus.exe`

On Windows Janus currently uses the console as its speech output. OneCore,
SAPI and the UIA backend come next (see `backends/janus-windows/PLAN.md`).

---

## How it works

Everything runs in one loop:

1. Backends (platform, keyboard, braille display) send `Input` messages into
   a channel, each in its own thread.
2. The main loop passes every message to `reduce(&mut State, Input)`.
3. `reduce` updates the tree and returns a list of `Effect`s: speak, write
   braille, play a sound, run an action.
4. The main loop carries out the effects.

`reduce` never calls a platform itself. That is why the whole screen reader
logic can be checked in normal Rust tests, see
`crates/janus-core/src/reducer.rs`.

## Next steps

1. Text console: read the login prompt before logging in (system service),
   dictation into the console, quieter with full-screen programs.
2. Voice input: more commands, and dictation corrections ("delete that").
3. Table navigation (Ctrl+Alt+arrows) and say all (Janus+Down arrow in
   browse mode).
4. Play sounds directly in the program (without pw-play), with a stereo
   position depending on where the element is on the screen.
5. UIA backend following `backends/janus-windows/PLAN.md` (from Verbatim),
   then the keyboard hook for Windows.
6. Extend the Wine bridge: menus, list views, tree views and MSAA/UI
   Automation for programs with their own controls.
7. Extensions in Rust and translations into more languages following the
   concept (folders, files and code in English; what you see and hear,
   translatable).

## Versions

Janus is in the **release candidate phase** (since 1.0.0-rc.1, at most up to
rc.9, then 1.0.0). The version numbers follow the usual scheme (Semantic
Versioning):

* `1.0.0-beta.1` … `1.0.0-beta.21` – beta versions on the way to 1.0:
  everything important is there, but is still being tried in everyday use.
* `1.0.0-rc.1` … `1.0.0-rc.9` – release candidates: on the home stretch to
  1.0, mainly fixes and finishing touches.
* `1.0.0` – the first stable version.

`janus -V` shows the installed version; the .run file carries it in its name.
Before the beta, the versions were called 0.1 to 0.10.

## License

GPL-3.0-or-later, see `LICENSE`. This allows taking over code from Verbatim
(GPL-3.0). Check Odilia's license before taking over its code.
