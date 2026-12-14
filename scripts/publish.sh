#!/bin/bash
# Janus auf GitHub veröffentlichen – Vorabversionen (Beta, RC) und fertige
# Versionen. / Publish Janus on GitHub – pre-releases (beta, rc) and final
# versions.
#
# Das Skript speichert den Stand des Projektordners (git commit), lädt ihn
# hoch (git push), setzt die Versionsmarke v<Version> und lädt sie hoch.
# GitHub baut daraufhin .run, .deb, .rpm, Zip und SHA256SUMS und legt das
# Release an. Das Skript wartet darauf und sagt, wie es ausgegangen ist.
#
# Ob Vorabversion oder fertige Version, steht in der Versionsnummer:
#   1.0.0-beta.14, 1.0.0-rc.1  → Vorabversion (alles mit Bindestrich)
#   1.0.0, 1.2.3               → fertige Version
#
# Aufruf (im Projektordner, als normaler Benutzer):
#   ./scripts/publish.sh                     die Version aus Cargo.toml veröffentlichen
#   ./scripts/publish.sh -v 1.0.0            vorher die Version auf 1.0.0 setzen
#   ./scripts/publish.sh ~/Downloads/janus.zip
#                                            den Inhalt einer Zip-Datei veröffentlichen
#                                            (z. B. ältere Versionen der Reihe nach)
#   ./scripts/publish.sh -n, --trocken       nur zeigen, was passieren würde
#   ./scripts/publish.sh -y, --ja            keine Rückfragen
#   ./scripts/publish.sh -f, --erzwingen     GitHub-Stand überschreiben (git push --force)
#   ./scripts/publish.sh -W, --nicht-warten  nicht auf GitHub warten
#   ./scripts/publish.sh -C, --projekt ORDNER  anderer Projektordner
#   ./scripts/publish.sh -l, --sprache de|en   Sprache (sonst wird gefragt)

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

# Run from a copy: a zip file may replace this very script while it runs.
# Von einer Kopie aus laufen: eine Zip-Datei kann dieses Skript ersetzen.
if [ -z "${JANUS_PUBLISH_COPY:-}" ]; then
    copy="$(mktemp "${TMPDIR:-/tmp}/janus-publish.XXXXXX")"
    cp "$0" "$copy"
    JANUS_PUBLISH_COPY="$copy" JANUS_PUBLISH_START="$PWD" \
        JANUS_PUBLISH_HOME="$(cd "$(dirname "$0")/.." 2>/dev/null && pwd)" \
        exec bash "$copy" "$@"
fi
trap 'rm -f "$JANUS_PUBLISH_COPY"' EXIT

set -uo pipefail

DRY=0
YES=0
FORCE=0
WAIT=1
ZIP=""
NEW_VERSION=""
PROJECT_ARG=""

# Sprache: -l, sonst JANUS_SPRACHE, sonst wird gefragt; Vorgabe ist die
# Sprache, die in Janus eingestellt ist (settings.ini), sonst LANG.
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
LANG_CHOSEN=0
UI_LANG="$(janus_language)"
if [ -n "${JANUS_SPRACHE:-}" ]; then UI_LANG="$JANUS_SPRACHE"; LANG_CHOSEN=1; fi
if [ -z "$UI_LANG" ]; then
    case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
fi
case "$UI_LANG" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
t() { if [ "$UI_LANG" = en ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

SHOW_HELP=0
EXPECT=""
ARGS=()
for arg in "$@"; do
    if [[ "$arg" =~ ^-[a-zA-Z]{2,}$ ]]; then
        for ((k = 1; k < ${#arg}; k++)); do ARGS+=("-${arg:k:1}"); done
    else
        ARGS+=("$arg")
    fi
done
for arg in "${ARGS[@]+"${ARGS[@]}"}"; do
    case "$EXPECT" in
        lang)
            case "${arg,,}" in de*) UI_LANG=de ;; *) UI_LANG=en ;; esac
            LANG_CHOSEN=1; EXPECT=""; continue ;;
        version) NEW_VERSION="${arg#v}"; EXPECT=""; continue ;;
        project) PROJECT_ARG="$arg"; EXPECT=""; continue ;;
    esac
    case "$arg" in
        -n|--trocken|--dry-run) DRY=1 ;;
        -y|--ja|--yes) YES=1 ;;
        -f|--erzwingen|--force) FORCE=1 ;;
        -W|--nicht-warten|--no-wait) WAIT=0 ;;
        -v|--version) EXPECT=version ;;
        --version=*) NEW_VERSION="${arg#*=}"; NEW_VERSION="${NEW_VERSION#v}" ;;
        -C|--projekt|--project) EXPECT=project ;;
        -l|--sprache|--language) EXPECT=lang ;;
        --sprache=de*|--language=de*) UI_LANG=de; LANG_CHOSEN=1 ;;
        --sprache=*|--language=*) UI_LANG=en; LANG_CHOSEN=1 ;;
        -h|--hilfe|--help) SHOW_HELP=1 ;;
        *.zip) ZIP="$arg" ;;
        *) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
    esac
done

if [ "$SHOW_HELP" = 1 ]; then
    if [ "$UI_LANG" = en ]; then
        cat <<'HELP'
Publish Janus on GitHub – pre-releases (beta, rc) and final versions.

The script saves the state of the project folder (git commit), uploads it
(git push), sets the version tag v<version> and uploads it. GitHub then
builds .run, .deb, .rpm, zip and SHA256SUMS and creates the release. The
script waits for it and tells you how it went.

Whether pre-release or final version is decided by the version number:
  1.0.0-beta.14, 1.0.0-rc.1  → pre-release (anything with a hyphen)
  1.0.0, 1.2.3               → final version

Usage (in the project folder, as a normal user):
  ./scripts/publish.sh                     publish the version in Cargo.toml
  ./scripts/publish.sh -v 1.0.0            first set the version to 1.0.0
  ./scripts/publish.sh ~/Downloads/janus.zip
                                           publish the contents of a zip file
                                           (e.g. older versions one after another)
  ./scripts/publish.sh -n, --dry-run       only show what would happen
  ./scripts/publish.sh -y, --yes           no questions
  ./scripts/publish.sh -f, --force         overwrite what is on GitHub (git push --force)
  ./scripts/publish.sh -W, --no-wait       do not wait for GitHub
  ./scripts/publish.sh -C, --project DIR   another project folder
  ./scripts/publish.sh -l, --language de|en   language (otherwise you are asked)
HELP
    else
        sed -n '2,27p' "$JANUS_PUBLISH_COPY" | sed 's/^# \{0,1\}//'
    fi
    exit 0
fi
if [ -n "$EXPECT" ]; then
    echo "$(t "Nach $arg fehlt ein Wert." "A value is missing after $arg.")"; exit 2
fi

if [ "$LANG_CHOSEN" = 0 ] && [ "$YES" = 0 ] && [ -t 0 ]; then
    echo "Sprache wählen / Choose language:"
    echo "  1 = Deutsch"
    echo "  2 = English"
    if [ "$UI_LANG" = de ]; then default=1; else default=2; fi
    choice=""
    read -r -p "1/2 [$default]: " choice || choice=""
    case "${choice:-$default}" in
        1|d|de|deutsch) UI_LANG=de ;;
        2|e|en|english|englisch) UI_LANG=en ;;
    esac
    echo
fi

STEP=0
say()  { echo "$*"; }
step() { STEP=$((STEP + 1)); echo; echo "$(t Schritt Step) $STEP: $*"; }
fail() { echo; echo "$(t FEHLER ERROR): $*"; exit 1; }
run()  { if [ "$DRY" = 1 ]; then echo "  $(t "würde ausführen" "would run"): $*"; else "$@"; fi; }

# Ja/Nein-Frage mit Vorgabe: yes_no "Frage" j|n
yes_no() {
    local answer="" hint
    if [ "$YES" = 1 ] || [ ! -t 0 ]; then [ "$2" = j ]; return; fi
    if [ "$2" = j ]; then hint="$(t "[J/n]" "[Y/n]")"; else hint="$(t "[j/N]" "[y/N]")"; fi
    read -r -p "$1 $hint " answer || answer=""
    answer="${answer,,}"
    [ -z "$answer" ] && answer="$2"
    case "$answer" in j|ja|y|yes) return 0 ;; *) return 1 ;; esac
}

# Semver-Vergleich: -1, 0 oder 1 (1.0.0-beta.2 < 1.0.0-rc.1 < 1.0.0).
version_compare() {
    local a b first
    a="$(printf '%s' "$1" | tr '-' '~')"
    b="$(printf '%s' "$2" | tr '-' '~')"
    if [ "$a" = "$b" ]; then echo 0; return; fi
    first="$(printf '%s\n%s\n' "$a" "$b" | sort -V | head -n 1)"
    if [ "$first" = "$a" ]; then echo -1; else echo 1; fi
}
valid_version() { [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$ ]]; }
# Punkte usw. für sed maskieren.
esc() { printf '%s' "$1" | sed 's/[][\.*^$/]/\\&/g'; }

# ---------------------------------------------------------------- Prüfen
command -v git > /dev/null 2>&1 || fail "$(t "git fehlt: sudo apt install git" "git is missing: sudo apt install git")"

if [ -n "$ZIP" ]; then
    case "$ZIP" in /*) ;; *) ZIP="$JANUS_PUBLISH_START/$ZIP" ;; esac
    [ -f "$ZIP" ] || fail "$(t "Zip-Datei nicht gefunden: $ZIP" "Zip file not found: $ZIP")"
    command -v unzip > /dev/null 2>&1 || fail "$(t "unzip fehlt: sudo apt install unzip" "unzip is missing: sudo apt install unzip")"
fi

# Projektordner: -C, sonst das Git-Repository, in dem man gerade steht,
# sonst der Ordner, zu dem dieses Skript gehört.
PROJECT=""
for candidate in "$PROJECT_ARG" "$JANUS_PUBLISH_START" "$JANUS_PUBLISH_HOME"; do
    [ -n "$candidate" ] || continue
    case "$candidate" in /*) ;; *) candidate="$JANUS_PUBLISH_START/$candidate" ;; esac
    top="$(git -C "$candidate" rev-parse --show-toplevel 2>/dev/null)" || continue
    if [ -f "$top/Cargo.toml" ] || [ -n "$ZIP" ]; then PROJECT="$top"; break; fi
    [ -n "$PROJECT_ARG" ] && break
done
[ -n "$PROJECT" ] || fail "$(t "Kein Git-Projektordner gefunden. Zuerst im Projektordner einmal: git init -b main und git remote add origin https://github.com/BESITZER/janus.git" \
                              "No git project folder found. First, once in the project folder: git init -b main and git remote add origin https://github.com/OWNER/janus.git")"
cd "$PROJECT" || exit 1
git remote get-url origin > /dev/null 2>&1 || fail "$(t "Kein GitHub-Repository verbunden. Einmal: git remote add origin https://github.com/BESITZER/janus.git" \
                                                     "No GitHub repository connected. Once: git remote add origin https://github.com/OWNER/janus.git")"
ORIGIN="$(git remote get-url origin)"

say "$(t "Janus veröffentlichen" "Publish Janus")"
say "$(t "Projektordner:" "Project folder:") $PROJECT"
say "$(t "GitHub:" "GitHub:") $ORIGIN"

# Name und E-Mail stehen öffentlich bei jedem Commit.
EMAIL="$(git config user.email || true)"
if [ -z "$EMAIL" ] || [ "$EMAIL" = "deine@mail.de" ] || [[ "$EMAIL" == *example.* ]]; then
    fail "$(t "Bitte zuerst deine E-Mail-Adresse eintragen (sie steht öffentlich bei jedem Commit): git config --global user.email \"adresse\"" \
              "Please set your e-mail address first (it is public on every commit): git config --global user.email \"address\"")"
fi
[ -n "$(git config user.name || true)" ] || fail "$(t "Bitte zuerst deinen Namen eintragen: git config --global user.name \"Name\"" \
                                                   "Please set your name first: git config --global user.name \"Name\"")"

BRANCH="$(git symbolic-ref --short HEAD 2>/dev/null || true)"
[ -n "$BRANCH" ] || fail "$(t "Kein Zweig ausgecheckt (git switch main)." "No branch checked out (git switch main).")"

# ------------------------------------------- Zuerst nur lesen, nichts ändern
CARGO="$PROJECT/Cargo.toml"
cargo_version() { sed -n -E 's/^version = "([^"]+)".*/\1/p' "$1" | head -n 1; }
SRC=""
if [ -n "$ZIP" ]; then
    UNPACK="$(mktemp -d "${TMPDIR:-/tmp}/janus-publish-zip.XXXXXX")"
    trap 'rm -f "$JANUS_PUBLISH_COPY"; rm -rf "$UNPACK"' EXIT
    unzip -q "$ZIP" -d "$UNPACK" || fail "$(t "Die Zip-Datei lässt sich nicht auspacken." "The zip file cannot be unpacked.")"
    SRC="$(find "$UNPACK" -maxdepth 2 -name Cargo.toml -printf '%h\n' | sort | head -n 1)"
    [ -n "$SRC" ] || fail "$(t "In der Zip-Datei ist kein Janus-Projekt (Cargo.toml fehlt)." "The zip file contains no Janus project (Cargo.toml missing).")"
    OLD_VERSION="$(cargo_version "$SRC/Cargo.toml")"
    say "$(t "Version in der Zip-Datei:" "Version in the zip file:") ${OLD_VERSION:-?}"
else
    [ -f "$CARGO" ] || fail "$(t "Cargo.toml fehlt im Projektordner." "Cargo.toml is missing in the project folder.")"
    OLD_VERSION="$(cargo_version "$CARGO")"
fi
[ -n "$OLD_VERSION" ] || fail "$(t "Keine Version in Cargo.toml gefunden." "No version found in Cargo.toml.")"
VERSION="$OLD_VERSION"
if [ -n "$NEW_VERSION" ]; then
    valid_version "$NEW_VERSION" || fail "$(t "Ungültige Version: $NEW_VERSION (Beispiele: 1.0.0, 1.0.0-beta.14, 1.0.0-rc.1)" \
                                              "Invalid version: $NEW_VERSION (examples: 1.0.0, 1.0.0-beta.14, 1.0.0-rc.1)")"
    VERSION="$NEW_VERSION"
fi
valid_version "$VERSION" || fail "$(t "Ungültige Version in Cargo.toml: $VERSION" "Invalid version in Cargo.toml: $VERSION")"
TAG="v$VERSION"
case "$VERSION" in
    *-*) KIND="$(t "Vorabversion" "pre-release")" ;;
    *)   KIND="$(t "fertige Version" "final version")" ;;
esac

# --------------------------------------------------- Marke schon vergeben?
step "$(t "Bei GitHub nachsehen" "Ask GitHub")"
REMOTE_TAGS="$(git ls-remote --tags --refs origin 'v*' 2>/dev/null)" \
    || fail "$(t "GitHub ist nicht erreichbar oder du bist nicht angemeldet (gh auth login)." \
                 "GitHub cannot be reached or you are not logged in (gh auth login).")"
if printf '%s\n' "$REMOTE_TAGS" | grep -q "refs/tags/$TAG$"; then
    fail "$(t "$TAG ist bei GitHub schon veröffentlicht. Für eine neue Version: ./scripts/publish.sh -v NEUE-VERSION" \
              "$TAG is already published on GitHub. For a new version: ./scripts/publish.sh -v NEW-VERSION")"
fi
NEWEST=""
for v in $(printf '%s\n' "$REMOTE_TAGS" | sed -n -E 's#.*refs/tags/v(.*)$#\1#p'); do
    valid_version "$v" || continue
    if [ -z "$NEWEST" ] || [ "$(version_compare "$NEWEST" "$v")" = -1 ]; then NEWEST="$v"; fi
done
if [ -n "$NEWEST" ]; then
    say "$(t "Neueste Version bei GitHub:" "Newest version on GitHub:") $NEWEST"
    if [ "$(version_compare "$NEWEST" "$VERSION")" != -1 ]; then
        say "$(t "Achtung: $VERSION ist nicht neuer als $NEWEST. Der Updater bietet sie niemandem an." \
                 "Warning: $VERSION is not newer than $NEWEST. The updater will not offer it to anyone.")"
        yes_no "$(t "Trotzdem veröffentlichen?" "Publish anyway?")" n \
            || fail "$(t "Abgebrochen, es wurde nichts verändert." "Cancelled, nothing was changed.")"
    fi
else
    say "$(t "Bei GitHub ist noch keine Version veröffentlicht." "No version is published on GitHub yet.")"
fi
if [ -n "$ZIP" ] && [ -n "$(git status --porcelain 2>/dev/null)" ]; then
    say "$(t "Achtung: Im Projektordner gibt es Änderungen, die noch nicht gespeichert sind:" \
             "Warning: the project folder has changes that are not saved yet:")"
    git status --short | head -n 20
    yes_no "$(t "Diese Änderungen verwerfen und durch die Zip-Datei ersetzen?" \
                "Throw these changes away and replace them with the zip file?")" n \
        || fail "$(t "Abgebrochen, es wurde nichts verändert." "Cancelled, nothing was changed.")"
fi

# ------------------------------------------------------------- Nachfragen
echo
say "$(t "Janus $VERSION wird als $KIND veröffentlicht (Marke $TAG, Zweig $BRANCH)." \
         "Janus $VERSION is published as $KIND (tag $TAG, branch $BRANCH).")"
[ -n "$ZIP" ] && say "$(t "Der Inhalt des Projektordners wird durch $(basename "$ZIP") ersetzt." \
                         "The contents of the project folder are replaced by $(basename "$ZIP").")"
[ "$VERSION" != "$OLD_VERSION" ] && say "$(t "Die Version wird von $OLD_VERSION auf $VERSION gesetzt." \
                                            "The version is set from $OLD_VERSION to $VERSION.")"
[ "$FORCE" = 1 ] && say "$(t "Der Stand bei GitHub wird überschrieben (--erzwingen)." \
                             "What is on GitHub is overwritten (--force).")"
if [ "$DRY" = 0 ]; then
    yes_no "$(t "Jetzt veröffentlichen?" "Publish now?")" j \
        || fail "$(t "Abgebrochen, es wurde nichts verändert." "Cancelled, nothing was changed.")"
fi

# ------------------------------------------------- Inhalt aus der Zip-Datei
if [ -n "$ZIP" ]; then
    step "$(t "Inhalt aus $(basename "$ZIP") übernehmen" "Take the contents of $(basename "$ZIP")")"
    if [ "$DRY" = 1 ]; then
        say "  $(t "würde die bisherigen Dateien durch den Inhalt der Zip-Datei ersetzen" \
                   "would replace the current files with the contents of the zip file")"
    else
        # Only files known to git are removed; target/ and other ignored
        # files stay. / Nur Dateien, die git kennt; target/ usw. bleiben.
        git rm -r -q --ignore-unmatch . > /dev/null
        cp -a "$SRC"/. "$PROJECT"/
    fi
fi

# ----------------------------------------------------- Version setzen
if [ "$VERSION" != "$OLD_VERSION" ]; then
    step "$(t "Version von $OLD_VERSION auf $VERSION setzen" "Set the version from $OLD_VERSION to $VERSION")"
    OLD_TILDE="${OLD_VERSION/-/\~}"
    NEW_TILDE="${VERSION/-/\~}"
    if [ "$DRY" = 1 ]; then
        say "  $(t "würde Cargo.toml, Cargo.lock und die README-Dateien ändern" \
                   "would change Cargo.toml, Cargo.lock and the README files")"
    else
        sed -i "0,/^version = \"$(esc "$OLD_VERSION")\"/s//version = \"$VERSION\"/" "$CARGO"
        [ -f Cargo.lock ] && sed -i "s/^version = \"$(esc "$OLD_VERSION")\"$/version = \"$VERSION\"/" Cargo.lock
        for readme in README.md README.de.md; do
            [ -f "$readme" ] || continue
            sed -i \
                -e "s/\*\*Status: $(esc "$OLD_VERSION")\.\*\*/**Status: $VERSION.**/" \
                -e "s/\*\*Stand: $(esc "$OLD_VERSION")\.\*\*/**Stand: $VERSION.**/" \
                -e "s/janus-$(esc "$OLD_VERSION")-linux-x86_64\.run/janus-$VERSION-linux-x86_64.run/g" \
                -e "s/janus_$(esc "$OLD_TILDE")_amd64\.deb/janus_${NEW_TILDE}_amd64.deb/g" \
                -e "s/janus-$(esc "$OLD_TILDE")-1\.x86_64\.rpm/janus-$NEW_TILDE-1.x86_64.rpm/g" \
                "$readme"
        done
    fi
fi
# A tag only here (not on GitHub) is set again. / Nur lokal vorhandene Marke neu setzen.
if git rev-parse -q --verify "refs/tags/$TAG" > /dev/null; then
    run git tag -d "$TAG" > /dev/null
fi

# ------------------------------------------------------------- Speichern
step "$(t "Stand speichern (git commit)" "Save the state (git commit)")"
run git add -A
if [ "$DRY" = 1 ] || ! git diff --cached --quiet 2>/dev/null || ! git rev-parse -q --verify HEAD > /dev/null; then
    if [ "$DRY" = 0 ] && git diff --cached --quiet 2>/dev/null && ! git rev-parse -q --verify HEAD > /dev/null; then
        fail "$(t "Der Projektordner ist leer." "The project folder is empty.")"
    fi
    run git commit -q -m "Janus $VERSION" || fail "$(t "git commit ist fehlgeschlagen." "git commit failed.")"
    [ "$DRY" = 0 ] && say "$(t "Gespeichert: Janus $VERSION" "Saved: Janus $VERSION")"
else
    say "$(t "Nichts Neues zu speichern; der letzte Stand wird veröffentlicht." \
             "Nothing new to save; the last state is published.")"
    # A commit not uploaded yet named for another version ("Janus 1.0.0-beta.13"
    # with beta 11 inside) gets the right name. / Falsch benannten, noch nicht
    # hochgeladenen Commit umbenennen.
    SUBJECT="$(git log -1 --format=%s)"
    if [[ "$SUBJECT" =~ ^Janus\ [0-9] ]] && [ "$SUBJECT" != "Janus $VERSION" ] \
        && [ -z "$(git branch -r --contains HEAD 2>/dev/null)" ]; then
        say "$(t "Der letzte Commit heißt „$SUBJECT“, enthält aber $VERSION; er wird umbenannt." \
                 "The last commit is called \"$SUBJECT\" but contains $VERSION; it is renamed.")"
        run git commit -q --amend --reset-author -m "Janus $VERSION"
    fi
fi

# ------------------------------------------------------------- Hochladen
step "$(t "Hochladen (git push)" "Upload (git push)")"
if [ "$FORCE" = 1 ]; then
    run git push -q --force -u origin "$BRANCH"
else
    run git push -q -u origin "$BRANCH"
fi || {
    echo
    say "$(t "GitHub hat das Hochladen abgelehnt. Meist liegt dort ein Stand, der hier fehlt." \
             "GitHub refused the upload. Usually it has a state that is missing here.")"
    say "$(t "Entweder erst holen:      git pull --rebase origin $BRANCH" \
             "Either fetch it first:   git pull --rebase origin $BRANCH")"
    say "$(t "oder GitHub überschreiben: ./scripts/publish.sh --erzwingen" \
             "or overwrite GitHub:     ./scripts/publish.sh --force")"
    say "$(t "Die Marke $TAG wurde nicht gesetzt." "The tag $TAG was not set.")"
    exit 1
}

step "$(t "Versionsmarke $TAG setzen und hochladen" "Set and upload the version tag $TAG")"
run git tag -a "$TAG" -m "Janus $VERSION" || fail "$(t "git tag ist fehlgeschlagen." "git tag failed.")"
run git push -q origin "$TAG" || fail "$(t "Die Marke ließ sich nicht hochladen." "The tag could not be uploaded.")"

REPO_PATH="$(printf '%s' "$ORIGIN" | sed -E 's#^(https://|git@)github\.com[:/]##; s#\.git$##; s#/$##')"
RELEASE_URL="https://github.com/$REPO_PATH/releases/tag/$TAG"

if [ "$DRY" = 1 ]; then
    echo
    say "$(t "Trockenlauf beendet, es wurde nichts verändert." "Dry run finished, nothing was changed.")"
    exit 0
fi

# ------------------------------------------------------- Auf GitHub warten
if [ "$WAIT" = 0 ] || ! command -v gh > /dev/null 2>&1 || ! gh auth status > /dev/null 2>&1; then
    echo
    say "$(t "Fertig hochgeladen. GitHub baut jetzt die Pakete; das dauert etwa 10 Minuten." \
             "Uploaded. GitHub now builds the packages; that takes about 10 minutes.")"
    say "$(t "Nachsehen mit: gh run list – das Release erscheint unter:" \
             "Check with: gh run list – the release appears at:") $RELEASE_URL"
    exit 0
fi

step "$(t "Auf GitHub warten" "Wait for GitHub")"
RUN_ID=""
for _ in $(seq 1 24); do
    RUN_ID="$(gh run list --repo "$REPO_PATH" --workflow release.yml --branch "$TAG" --limit 1 \
                 --json databaseId --jq '.[0].databaseId // empty' 2>/dev/null || true)"
    [ -n "$RUN_ID" ] && break
    sleep 5
done
if [ -z "$RUN_ID" ]; then
    say "$(t "GitHub hat nach 2 Minuten noch nicht mit dem Bauen begonnen. Ist .github/workflows/release.yml im Projekt? Nachsehen mit: gh run list" \
             "GitHub has not started building after 2 minutes. Is .github/workflows/release.yml in the project? Check with: gh run list")"
    exit 1
fi
say "$(t "GitHub baut. Ich sage jede Minute Bescheid; Abbrechen mit Strg+C ändert nichts am Bau." \
         "GitHub is building. I report every minute; Ctrl+C does not stop the build.")"
MINUTES=0
while :; do
    sleep 60
    MINUTES=$((MINUTES + 1))
    STATE="$(gh run view "$RUN_ID" --repo "$REPO_PATH" --json status,conclusion \
                --jq '.status + " " + .conclusion' 2>/dev/null || echo "unknown ")"
    case "$STATE" in
        completed\ success)
            echo
            say "$(t "Fertig: Janus $VERSION ist als $KIND veröffentlicht." "Done: Janus $VERSION is published as $KIND.")"
            say "$RELEASE_URL"
            exit 0 ;;
        completed\ *)
            echo
            say "$(t "Der Bau bei GitHub ist fehlgeschlagen (${STATE#completed }). Die letzten Zeilen:" \
                     "The build on GitHub failed (${STATE#completed }). The last lines:")"
            gh run view "$RUN_ID" --repo "$REPO_PATH" --log-failed 2>/dev/null | tail -n 25 | cut -c1-200
            say "$(t "Alles ansehen: gh run view $RUN_ID --log-failed" "See everything: gh run view $RUN_ID --log-failed")"
            exit 1 ;;
        *)
            say "$(t "läuft noch, $MINUTES Minuten" "still running, $MINUTES minutes")"
            if [ "$MINUTES" -ge 45 ]; then
                say "$(t "Ich warte nicht länger. Nachsehen mit: gh run view $RUN_ID" \
                         "I stop waiting. Check with: gh run view $RUN_ID")"
                exit 1
            fi ;;
    esac
done
