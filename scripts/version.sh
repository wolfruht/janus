# Fassungen vergleichen und vor dem Installieren nachfragen.
# Wird von install.sh und update.sh eingebunden; t, say, YES und
# DRY kommen von dort.

# Nur die Versionsnummer aus "janus 1.0.0-beta.1" oder "1.0.0-beta.1".
version_number() {
    printf '%s\n' "$1" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?' | head -n 1
}

# Vergleich nach Semver: -1, 0 oder 1. Vorabfassungen (1.0.0-beta.2) liegen
# vor der fertigen Fassung (1.0.0); dafür wird "-" zu "~", das sort -V
# vor alles andere sortiert.
version_compare() {
    local a b first
    a="$(printf '%s' "$1" | tr '-' '~')"
    b="$(printf '%s' "$2" | tr '-' '~')"
    if [ "$a" = "$b" ]; then echo 0; return; fi
    first="$(printf '%s\n%s\n' "$a" "$b" | sort -V | head -n 1)"
    if [ "$first" = "$a" ]; then echo -1; else echo 1; fi
}

# Ja/Nein-Frage mit Vorgabe: yes_no "Frage" j|n
yes_no() {
    local answer="" hint
    if [ "$2" = j ]; then hint="$(t "[J/n]" "[Y/n]")"; else hint="$(t "[j/N]" "[y/N]")"; fi
    read -r -p "$1 $hint " answer || answer=""
    answer="${answer,,}"
    [ -z "$answer" ] && answer="$2"
    case "$answer" in j|ja|y|yes) return 0 ;; *) return 1 ;; esac
}

# Vor dem Installieren fragen: confirm_version ALT NEU
# Gibt 1 zurück, wenn abgebrochen werden soll. Mit --ja und im Trockenlauf
# wird nur angesagt, nicht gefragt.
confirm_version() {
    local old new cmp
    old="$(version_number "$1")"
    new="$(version_number "$2")"
    if [ -z "$old" ] || [ -z "$new" ]; then
        say "$(t "Neue Fassung: ${new:-unbekannt}" "New version: ${new:-unknown}")"
        return 0
    fi
    cmp="$(version_compare "$old" "$new")"
    if [ "$YES" = 1 ] || [ "$DRY" = 1 ] || [ ! -t 0 ]; then
        case "$cmp" in
            -1) say "$(t "Fassung: $old → $new" "Version: $old → $new")" ;;
            0) say "$(t "Fassung $new ist schon installiert und wird noch einmal installiert." \
                        "Version $new is already installed and will be installed again.")" ;;
            1) say "$(t "Achtung: $new ist älter als die installierte Fassung $old." \
                        "Warning: $new is older than the installed version $old.")" ;;
        esac
        return 0
    fi
    case "$cmp" in
        -1) yes_no "$(t "Janus von $old auf $new aktualisieren?" "Update Janus from $old to $new?")" j ;;
        0)
            say "$(t "Janus $new ist schon installiert." "Janus $new is already installed.")"
            yes_no "$(t "Dieselbe Fassung noch einmal installieren?" "Install the same version again?")" n ;;
        1)
            say "$(t "Achtung: $new ist älter als die installierte Fassung $old." \
                     "Warning: $new is older than the installed version $old.")"
            yes_no "$(t "Wirklich auf $new zurückgehen?" "Really go back to $new?")" n ;;
    esac || {
        say "$(t "Abgebrochen, es wurde nichts verändert." "Cancelled, nothing was changed.")"
        return 1
    }
}
