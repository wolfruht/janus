#!/bin/bash
# Eine Janus-Version aus einer Zip-Datei auf GitHub veröffentlichen.
# / Publish a Janus version from a zip file on GitHub.
#
# Es genügt der Pfad zur Zip-Datei; den Rest erledigt das Skript:
#   - fehlende Programme nachinstallieren (git, gh, unzip),
#   - bei GitHub anmelden, falls nötig (Code im Browser bestätigen),
#   - Name und E-Mail für git einrichten, falls nötig,
#   - das Repository anlegen, falls es noch keins gibt,
#   - den Inhalt der Zip-Datei hochladen, die Versionsmarke setzen
#   - und warten, bis GitHub .run, .deb, .rpm und Zip gebaut hat.
# Gearbeitet wird in einer eigenen Kopie des Repositorys unter
# ~/.local/share/janus/publish; der eigene Projektordner bleibt unberührt.
#
# Vorabversion oder fertige Version steht in der Versionsnummer:
#   1.0.0-beta.14, 1.0.0-rc.1  → Vorabversion (alles mit Bindestrich)
#   1.0.0, 1.2.3               → fertige Version
#
# Aufruf (als normaler Benutzer, NICHT mit sudo):
#   publish.sh ~/Downloads/janus.zip
#   publish.sh ~/Downloads/janus.zip -v 1.0.0   vorher die Version auf 1.0.0 setzen
#   publish.sh -n, --trocken        nur zeigen, was passieren würde
#   publish.sh -y, --ja             keine Rückfragen
#   publish.sh -r, --repository BESITZER/NAME   anderes GitHub-Repository
#   publish.sh -W, --nicht-warten   nicht auf GitHub warten
#   publish.sh -l, --sprache de|en  Sprache (sonst wird gefragt)

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

set -uo pipefail

DRY=0
YES=0
WAIT=1
ZIP=""
NEW_VERSION=""
REPO=""
START_DIR="$PWD"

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
LAST=""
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
        repo) REPO="$arg"; EXPECT=""; continue ;;
    esac
    LAST="$arg"
    case "$arg" in
        -n|--trocken|--dry-run) DRY=1 ;;
        -y|--ja|--yes) YES=1 ;;
        -W|--nicht-warten|--no-wait) WAIT=0 ;;
        -v|--version) EXPECT=version ;;
        -r|--repository|--repositorium) EXPECT=repo ;;
        -l|--sprache|--language) EXPECT=lang ;;
        --sprache=de*|--language=de*) UI_LANG=de; LANG_CHOSEN=1 ;;
        --sprache=*|--language=*) UI_LANG=en; LANG_CHOSEN=1 ;;
        -h|--hilfe|--help) SHOW_HELP=1 ;;
        -*) echo "$(t "Unbekannte Option: $arg (Hilfe mit --hilfe)" "Unknown option: $arg (help with --help)")"; exit 2 ;;
        *) ZIP="$arg" ;;
    esac
done

if [ "$SHOW_HELP" = 1 ]; then
    if [ "$UI_LANG" = en ]; then
        cat <<'HELP'
Publish a Janus version from a zip file on GitHub.

The path to the zip file is enough; the script does the rest:
  - install missing programs (git, gh, unzip),
  - log in to GitHub if needed (confirm a code in the browser),
  - set up name and e-mail for git if needed,
  - create the repository if there is none yet,
  - upload the contents of the zip file, set the version tag
  - and wait until GitHub has built .run, .deb, .rpm and zip.
It works in its own copy of the repository under
~/.local/share/janus/publish; your own project folder is not touched.

Pre-release or final version is decided by the version number:
  1.0.0-beta.14, 1.0.0-rc.1  → pre-release (anything with a hyphen)
  1.0.0, 1.2.3               → final version

Usage (as a normal user, NOT with sudo):
  publish.sh ~/Downloads/janus.zip
  publish.sh ~/Downloads/janus.zip -v 1.0.0   first set the version to 1.0.0
  publish.sh -n, --dry-run        only show what would happen
  publish.sh -y, --yes            no questions
  publish.sh -r, --repository OWNER/NAME   another GitHub repository
  publish.sh -W, --no-wait        do not wait for GitHub
  publish.sh -l, --language de|en language (otherwise you are asked)
HELP
    else
        sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'
    fi
    exit 0
fi
if [ -n "$EXPECT" ]; then
    echo "$(t "Nach $LAST fehlt ein Wert." "A value is missing after $LAST.")"; exit 2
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
cancelled() { fail "$(t "Abgebrochen. Bei GitHub wurde nichts verändert." "Cancelled. Nothing was changed on GitHub.")"; }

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
# Frage mit Vorgabe-Antwort: ask "Frage" VORGABE → Antwort auf stdout
ask() {
    local answer=""
    if [ "$YES" = 1 ] || [ ! -t 0 ]; then printf '%s' "$2"; return; fi
    read -r -p "$1 [$2]: " answer || answer=""
    printf '%s' "${answer:-$2}"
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
valid_repo() { [[ "$1" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] && [[ "$1" != *..* ]]; }
# Punkte usw. für sed maskieren.
esc() { printf '%s' "$1" | sed 's/[][\.*^$/]/\\&/g'; }
cargo_version() { sed -n -E 's/^version = "([^"]+)".*/\1/p' "$1" | head -n 1; }

[ "$(id -u)" = 0 ] && [ -z "${JANUS_PUBLISH_ALLOW_ROOT:-}" ] && fail "$(t "Bitte als normaler Benutzer starten, nicht mit sudo. Das Skript fragt selbst nach dem Passwort, wenn es etwas installieren muss." \
                                "Please start as a normal user, not with sudo. The script asks for the password itself when it has to install something.")"

# ------------------------------------------------------------ Zip-Datei
if [ -z "$ZIP" ]; then
    if [ "$YES" = 0 ] && [ -t 0 ]; then
        read -r -p "$(t "Pfad zur Zip-Datei: " "Path to the zip file: ")" ZIP || ZIP=""
    fi
    [ -n "$ZIP" ] || fail "$(t "Bitte den Pfad zur Zip-Datei angeben, z. B.: publish.sh ~/Downloads/janus.zip" \
                               "Please give the path to the zip file, e.g.: publish.sh ~/Downloads/janus.zip")"
fi
ZIP="${ZIP/#\~/$HOME}"
case "$ZIP" in /*) ;; *) ZIP="$START_DIR/$ZIP" ;; esac
[ -f "$ZIP" ] || fail "$(t "Zip-Datei nicht gefunden: $ZIP" "Zip file not found: $ZIP")"

say "$(t "Janus veröffentlichen" "Publish Janus")"
say "$(t "Zip-Datei:" "Zip file:") $ZIP"

# ---------------------------------------------- Fehlende Programme
step "$(t "Programme prüfen" "Check programs")"
MISSING=()
for prog in git gh unzip; do
    command -v "$prog" > /dev/null 2>&1 || MISSING+=("$prog")
done
if [ "${#MISSING[@]}" -gt 0 ]; then
    say "$(t "Es fehlen:" "Missing:") ${MISSING[*]}"
    SUDO=sudo
    command -v sudo > /dev/null 2>&1 || SUDO=doas
    PKGS=()
    if command -v apt-get > /dev/null 2>&1; then
        PKGS=("${MISSING[@]}"); INSTALL=("$SUDO" apt-get install -y)
    elif command -v dnf > /dev/null 2>&1; then
        PKGS=("${MISSING[@]}"); INSTALL=("$SUDO" dnf install -y)
    elif command -v zypper > /dev/null 2>&1; then
        PKGS=("${MISSING[@]}"); INSTALL=("$SUDO" zypper --non-interactive install)
    elif command -v pacman > /dev/null 2>&1; then
        for p in "${MISSING[@]}"; do [ "$p" = gh ] && PKGS+=(github-cli) || PKGS+=("$p"); done
        INSTALL=("$SUDO" pacman -S --needed --noconfirm)
    else
        fail "$(t "Bitte selbst installieren: ${MISSING[*]}" "Please install them yourself: ${MISSING[*]}")"
    fi
    yes_no "$(t "Jetzt installieren (${INSTALL[*]} ${PKGS[*]})? Dabei wird nach deinem Passwort gefragt." \
                "Install now (${INSTALL[*]} ${PKGS[*]})? You will be asked for your password.")" j || cancelled
    if [ "$DRY" = 1 ]; then
        run "${INSTALL[@]}" "${PKGS[@]}"
    else
        [ "${INSTALL[1]}" = apt-get ] && "$SUDO" apt-get update -qq
        "${INSTALL[@]}" "${PKGS[@]}" || fail "$(t "Die Installation hat nicht geklappt." "The installation failed.")"
        for prog in "${MISSING[@]}"; do
            command -v "$prog" > /dev/null 2>&1 || fail "$(t "$prog ist immer noch nicht da." "$prog is still not there.")"
        done
    fi
else
    say "$(t "git, gh und unzip sind da." "git, gh and unzip are there.")"
fi
if [ "$DRY" = 1 ] && [ "${#MISSING[@]}" -gt 0 ]; then
    say "$(t "Trockenlauf: ohne diese Programme geht es hier nicht weiter." \
             "Dry run: without these programs it cannot go on here.")"
    exit 0
fi

# ---------------------------------------------- Zip-Datei lesen
UNPACK="$(mktemp -d "${TMPDIR:-/tmp}/janus-publish-zip.XXXXXX")"
trap 'rm -rf "$UNPACK"' EXIT
unzip -q "$ZIP" -d "$UNPACK" || fail "$(t "Die Zip-Datei lässt sich nicht auspacken." "The zip file cannot be unpacked.")"
SRC="$(find "$UNPACK" -maxdepth 2 -name Cargo.toml -printf '%h\n' | sort | head -n 1)"
[ -n "$SRC" ] || fail "$(t "In der Zip-Datei ist kein Janus-Projekt (Cargo.toml fehlt)." \
                           "The zip file contains no Janus project (Cargo.toml missing).")"
OLD_VERSION="$(cargo_version "$SRC/Cargo.toml")"
valid_version "$OLD_VERSION" || fail "$(t "Keine gültige Version in der Zip-Datei: ${OLD_VERSION:-keine}" \
                                          "No valid version in the zip file: ${OLD_VERSION:-none}")"
VERSION="$OLD_VERSION"
if [ -n "$NEW_VERSION" ]; then
    valid_version "$NEW_VERSION" || fail "$(t "Ungültige Version: $NEW_VERSION (Beispiele: 1.0.0, 1.0.0-beta.14, 1.0.0-rc.1)" \
                                              "Invalid version: $NEW_VERSION (examples: 1.0.0, 1.0.0-beta.14, 1.0.0-rc.1)")"
    VERSION="$NEW_VERSION"
fi
TAG="v$VERSION"
case "$VERSION" in
    *-*) KIND="$(t "Vorabversion" "pre-release")" ;;
    *)   KIND="$(t "fertige Version" "final version")" ;;
esac
say "$(t "Version in der Zip-Datei:" "Version in the zip file:") $OLD_VERSION"
HAS_WORKFLOW=0
[ -f "$SRC/.github/workflows/release.yml" ] && HAS_WORKFLOW=1

# ---------------------------------------------- Bei GitHub anmelden
step "$(t "Bei GitHub anmelden" "Log in to GitHub")"
gh_status() { gh auth status -h github.com 2>&1; }
if ! gh auth status -h github.com > /dev/null 2>&1; then
    say "$(t "Du bist bei GitHub noch nicht angemeldet. Gleich erscheint ein Code aus acht Zeichen." \
             "You are not logged in to GitHub yet. A code of eight characters appears in a moment.")"
    say "$(t "Merke ihn dir, drück Enter, gib ihn im Browser auf github.com/login/device ein und bestätige mit Authorize." \
             "Note it, press Enter, type it in the browser at github.com/login/device and confirm with Authorize.")"
    [ "$DRY" = 1 ] && { run gh auth login -h github.com -p https -w -s workflow; exit 0; }
    gh auth login -h github.com -p https -w -s workflow \
        || fail "$(t "Die Anmeldung hat nicht geklappt. Noch einmal versuchen: gh auth login" \
                     "Logging in failed. Try again: gh auth login")"
elif ! gh_status | grep -q "workflow"; then
    say "$(t "Deiner Anmeldung fehlt das Recht workflow; das wird jetzt ergänzt (Code im Browser bestätigen)." \
             "Your login lacks the workflow permission; it is added now (confirm the code in the browser).")"
    run gh auth refresh -h github.com -s workflow || fail "$(t "Das Ergänzen hat nicht geklappt." "Adding it failed.")"
fi
# git soll die Anmeldung von gh benutzen. / Let git use the gh login.
run gh auth setup-git -h github.com > /dev/null 2>&1 || true
LOGIN="$(gh api user --jq .login 2>/dev/null)" || fail "$(t "GitHub ist nicht erreichbar." "GitHub cannot be reached.")"
say "$(t "Angemeldet als" "Logged in as") $LOGIN"

# ---------------------------------------------- Name und E-Mail für git
NAME="$(git config --global user.name || true)"
EMAIL="$(git config --global user.email || true)"
if [ -z "$NAME" ]; then
    default="$(gh api user --jq '.name // empty' 2>/dev/null)"
    NAME="$(ask "$(t "Dein Name für die Commits" "Your name for the commits")" "${default:-$LOGIN}")"
    run git config --global user.name "$NAME"
fi
if [ -z "$EMAIL" ] || [ "$EMAIL" = "deine@mail.de" ] || [[ "$EMAIL" == *@example.* ]]; then
    ID="$(gh api user --jq .id 2>/dev/null)"
    NOREPLY="$ID+$LOGIN@users.noreply.github.com"
    say "$(t "Bei jedem Commit steht öffentlich eine E-Mail-Adresse. Mit Enter nimmst du die geschützte Adresse von GitHub, die keine echte Adresse verrät." \
             "Every commit shows an e-mail address publicly. Press Enter to use GitHub's protected address that reveals no real address.")"
    EMAIL="$(ask "$(t "E-Mail-Adresse für die Commits" "E-mail address for the commits")" "$NOREPLY")"
    run git config --global user.email "$EMAIL"
fi

# ---------------------------------------------- Repository
step "$(t "Repository" "Repository")"
WORK_ROOT="${XDG_DATA_HOME:-$HOME/.local/share}/janus/publish"
if [ -z "$REPO" ]; then
    # Aus der Zip-Datei (Cargo.toml), sonst das zuletzt benutzte, sonst LOGIN/janus.
    REPO="$(sed -n -E 's#^repository = "https://github\.com/([^"/]+/[^"/]+)/?".*#\1#p' "$SRC/Cargo.toml" | head -n 1)"
    case "$REPO" in DEIN-NAME/*|OWNER/*|BESITZER/*|YOUR-NAME/*) REPO="" ;; esac
    [ -z "$REPO" ] && [ -f "$WORK_ROOT/last-repository" ] && REPO="$(head -n 1 "$WORK_ROOT/last-repository")"
    [ -z "$REPO" ] && REPO="$LOGIN/janus"
fi
REPO="${REPO#https://github.com/}"; REPO="${REPO%.git}"; REPO="${REPO%/}"
valid_repo "$REPO" || fail "$(t "Ungültiges Repository: $REPO (Form: besitzer/name)" "Invalid repository: $REPO (form: owner/name)")"
say "GitHub: https://github.com/$REPO"
if ! gh repo view "$REPO" > /dev/null 2>&1; then
    say "$(t "Das Repository $REPO gibt es bei GitHub noch nicht." "The repository $REPO does not exist on GitHub yet.")"
    yes_no "$(t "Jetzt öffentlich anlegen?" "Create it now as public?")" j || cancelled
    run gh repo create "$REPO" --public --description "Janus – screen reader for Linux and Windows programs in Wine" \
        || fail "$(t "Das Anlegen hat nicht geklappt." "Creating it failed.")"
fi
CLONE_URL="https://github.com/$REPO.git"
WORK="$WORK_ROOT/${REPO//\//-}"

# ---------------------------------------------- Was liegt schon bei GitHub?
REMOTE_TAGS="$(git ls-remote --tags --refs "$CLONE_URL" 'v*' 2>/dev/null)" \
    || { [ "$DRY" = 1 ] && REMOTE_TAGS=""; } \
    || fail "$(t "Das Repository lässt sich nicht lesen." "The repository cannot be read.")"
if printf '%s\n' "$REMOTE_TAGS" | grep -q "refs/tags/$TAG$"; then
    fail "$(t "$TAG ist bei GitHub schon veröffentlicht. Für eine neue Version: -v NEUE-VERSION" \
              "$TAG is already published on GitHub. For a new version: -v NEW-VERSION")"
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
        yes_no "$(t "Trotzdem veröffentlichen?" "Publish anyway?")" n || cancelled
    fi
else
    say "$(t "Bei GitHub ist noch keine Version veröffentlicht." "No version is published on GitHub yet.")"
fi
if [ "$HAS_WORKFLOW" = 0 ]; then
    say "$(t "Hinweis: In der Zip-Datei fehlt .github/workflows/release.yml. GitHub baut deshalb keine Pakete; das Skript legt das Release selbst an und hängt die Zip-Datei an." \
             "Note: the zip file lacks .github/workflows/release.yml. GitHub therefore builds no packages; the script creates the release itself and attaches the zip file.")"
fi

# ---------------------------------------------- Nachfragen
echo
say "$(t "Janus $VERSION wird als $KIND auf github.com/$REPO veröffentlicht." \
         "Janus $VERSION is published as $KIND on github.com/$REPO.")"
[ "$VERSION" != "$OLD_VERSION" ] && say "$(t "Die Version wird vorher von $OLD_VERSION auf $VERSION gesetzt." \
                                            "The version is first set from $OLD_VERSION to $VERSION.")"
if [ "$DRY" = 0 ]; then
    yes_no "$(t "Jetzt veröffentlichen?" "Publish now?")" j || cancelled
fi

# ---------------------------------------------- Eigene Kopie des Repositorys
step "$(t "Kopie des Repositorys vorbereiten" "Prepare the copy of the repository")"
say "$(t "Ordner:" "Folder:") $WORK"
if [ "$DRY" = 1 ]; then
    say "  $(t "würde $CLONE_URL dorthin holen bzw. auf den Stand von GitHub bringen" \
               "would fetch $CLONE_URL there or bring it to the state of GitHub")"
else
    mkdir -p "$WORK_ROOT"
    printf '%s\n' "$REPO" > "$WORK_ROOT/last-repository"
    if [ ! -d "$WORK/.git" ] || [ "$(git -C "$WORK" remote get-url origin 2>/dev/null)" != "$CLONE_URL" ]; then
        rm -rf "$WORK"
        git init -q -b main "$WORK" || fail "git init"
        git -C "$WORK" remote add origin "$CLONE_URL"
    fi
    cd "$WORK" || exit 1
    git fetch -q --prune --tags origin || fail "$(t "Holen von GitHub hat nicht geklappt." "Fetching from GitHub failed.")"
    BRANCH="$(git ls-remote --symref origin HEAD 2>/dev/null | sed -n -E 's#^ref: refs/heads/([^[:space:]]+)[[:space:]]+HEAD#\1#p')"
    BRANCH="${BRANCH:-main}"
    if git rev-parse -q --verify "refs/remotes/origin/$BRANCH" > /dev/null; then
        # The copy belongs to this script: always exactly the state of GitHub.
        # Die Kopie gehört dem Skript: immer genau der Stand von GitHub.
        git checkout -q -B "$BRANCH" "origin/$BRANCH"
        git reset -q --hard "origin/$BRANCH"
    else
        git checkout -q --orphan "$BRANCH" 2>/dev/null || git checkout -q -B "$BRANCH"
    fi
    git tag -d "$TAG" > /dev/null 2>&1 || true

    # ------------------------------------------ Inhalt der Zip-Datei übernehmen
    step "$(t "Inhalt der Zip-Datei übernehmen" "Take the contents of the zip file")"
    git rm -r -q --ignore-unmatch . > /dev/null 2>&1
    git clean -q -fdx
    cp -a "$SRC"/. "$WORK"/

    if [ "$VERSION" != "$OLD_VERSION" ]; then
        say "$(t "Version von $OLD_VERSION auf $VERSION setzen" "Set the version from $OLD_VERSION to $VERSION")"
        OLD_TILDE="${OLD_VERSION/-/\~}"
        NEW_TILDE="${VERSION/-/\~}"
        sed -i "0,/^version = \"$(esc "$OLD_VERSION")\"/s//version = \"$VERSION\"/" Cargo.toml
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

    # ------------------------------------------ Speichern und hochladen
    step "$(t "Speichern und hochladen" "Save and upload")"
    git add -A
    if git diff --cached --quiet 2>/dev/null && git rev-parse -q --verify HEAD > /dev/null; then
        say "$(t "Der Inhalt ist schon genau so bei GitHub; es wird nur die Marke gesetzt." \
                 "The contents are already exactly like this on GitHub; only the tag is set.")"
    else
        git commit -q -m "Janus $VERSION" || fail "$(t "git commit ist fehlgeschlagen." "git commit failed.")"
    fi
    git push -q -u origin "$BRANCH" || fail "$(t "Das Hochladen hat nicht geklappt." "Uploading failed.")"
    git tag -a "$TAG" -m "Janus $VERSION"
    git push -q origin "$TAG" || fail "$(t "Die Versionsmarke ließ sich nicht hochladen." "The version tag could not be uploaded.")"
    say "$(t "Hochgeladen: Janus $VERSION, Marke $TAG." "Uploaded: Janus $VERSION, tag $TAG.")"
fi

RELEASE_URL="https://github.com/$REPO/releases/tag/$TAG"
if [ "$DRY" = 1 ]; then
    run git push origin main
    run git push origin "$TAG"
    echo
    say "$(t "Trockenlauf beendet, es wurde nichts verändert." "Dry run finished, nothing was changed.")"
    exit 0
fi

# ---------------------------------------------- Release ohne Bauanleitung
if [ "$HAS_WORKFLOW" = 0 ]; then
    step "$(t "Release anlegen" "Create the release")"
    PRE=()
    [[ "$VERSION" == *-* ]] && PRE=(--prerelease)
    cp "$ZIP" "$UNPACK/janus-$VERSION.zip"
    gh release create "$TAG" --repo "$REPO" "${PRE[@]}" --title "Janus $VERSION" \
        --notes "$(t "Quellcode von Janus $VERSION." "Source code of Janus $VERSION.")" \
        "$UNPACK/janus-$VERSION.zip" \
        || fail "$(t "Das Release ließ sich nicht anlegen." "The release could not be created.")"
    say "$(t "Fertig: Janus $VERSION ist als $KIND veröffentlicht." "Done: Janus $VERSION is published as $KIND.")"
    say "$RELEASE_URL"
    exit 0
fi

# ---------------------------------------------- Auf GitHub warten
if [ "$WAIT" = 0 ]; then
    echo
    say "$(t "GitHub baut jetzt die Pakete; das dauert etwa 10 Minuten. Nachsehen mit: gh run list --repo $REPO" \
             "GitHub now builds the packages; that takes about 10 minutes. Check with: gh run list --repo $REPO")"
    say "$RELEASE_URL"
    exit 0
fi

step "$(t "Auf GitHub warten" "Wait for GitHub")"
RUN_ID=""
for _ in $(seq 1 24); do
    RUN_ID="$(gh run list --repo "$REPO" --workflow release.yml --branch "$TAG" --limit 1 \
                 --json databaseId --jq '.[0].databaseId // empty' 2>/dev/null || true)"
    [ -n "$RUN_ID" ] && break
    sleep 5
done
if [ -z "$RUN_ID" ]; then
    say "$(t "GitHub hat nach 2 Minuten noch nicht mit dem Bauen begonnen. Nachsehen mit: gh run list --repo $REPO" \
             "GitHub has not started building after 2 minutes. Check with: gh run list --repo $REPO")"
    exit 1
fi
say "$(t "GitHub baut. Ich sage jede Minute Bescheid; Strg+C hält nur das Warten an, nicht den Bau." \
         "GitHub is building. I report every minute; Ctrl+C only stops the waiting, not the build.")"
MINUTES=0
while :; do
    sleep ${JANUS_TEST_SLEEP:-60}
    MINUTES=$((MINUTES + 1))
    STATE="$(gh run view "$RUN_ID" --repo "$REPO" --json status,conclusion \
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
            gh run view "$RUN_ID" --repo "$REPO" --log-failed 2>/dev/null | tail -n 25 | cut -c1-200
            say "$(t "Alles ansehen: gh run view $RUN_ID --repo $REPO --log-failed" \
                     "See everything: gh run view $RUN_ID --repo $REPO --log-failed")"
            say "$(t "Die Marke $TAG ist schon bei GitHub. Nach einer Korrektur am besten mit der nächsten Nummer veröffentlichen (-v)." \
                     "The tag $TAG is already on GitHub. After a fix, best publish with the next number (-v).")"
            exit 1 ;;
        *)
            say "$(t "läuft noch, $MINUTES Minuten" "still running, $MINUTES minutes")"
            if [ "$MINUTES" -ge 45 ]; then
                say "$(t "Ich warte nicht länger. Nachsehen mit: gh run view $RUN_ID --repo $REPO" \
                         "I stop waiting. Check with: gh run view $RUN_ID --repo $REPO")"
                exit 1
            fi ;;
    esac
done
