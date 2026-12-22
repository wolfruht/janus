#!/bin/bash
# Paketverwaltung für Janus: erkennt den Paketmanager der Distribution und
# kennt die Paketnamen für alles, was Janus braucht.
#
# Wird von install.sh und update.sh eingebunden (source), nicht
# direkt gestartet. Erwartet die Funktionen say und root.
#
# Unterstützt: apt (Debian, Ubuntu, Mint), dnf/yum (Fedora, RHEL, Alma, Rocky),
# zypper (openSUSE), pacman (Arch, Manjaro, EndeavourOS), apk (Alpine),
# xbps (Void), eopkg (Solus). Andere: Pakete von Hand nachinstallieren.
#
# Ein Paketname kann Alternativen haben: "libgtk-3-0t64|libgtk-3-0" nimmt
# das erste, das es gibt (Paketnamen ändern sich zwischen Versionen).

# Started with "sh script.sh"? Then restart in bash. / Mit sh gestartet? Dann in bash neu starten.
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi

detect_pm() {
    local pm
    for pm in apt-get dnf yum zypper pacman apk xbps-install eopkg; do
        if command -v "$pm" > /dev/null 2>&1; then
            echo "$pm"
            return
        fi
    done
    echo none
}

# Pakete, die Janus zum Laufen braucht.
#   Sprachausgabe, Barrierefreiheits-Bus, GTK 3 (Einstellungsfenster),
#   alle drei Abspielprogramme für Töne (aplay, pw-play, paplay – gewählt
#   wird in den Einstellungen), BRLTTY (Treiber für Braillezeilen)
runtime_packages() {
    case "$1" in
        apt-get) echo "speech-dispatcher espeak-ng at-spi2-core libgtk-3-0t64|libgtk-3-0 alsa-utils pipewire-bin pulseaudio-utils brltty" ;;
        dnf|yum) echo "speech-dispatcher espeak-ng at-spi2-core gtk3 alsa-utils pipewire-utils pulseaudio-utils brltty" ;;
        zypper)  echo "speech-dispatcher espeak-ng at-spi2-core libgtk-3-0|gtk3 alsa-utils pipewire-tools pulseaudio-utils brltty" ;;
        pacman)  echo "speech-dispatcher espeak-ng at-spi2-core gtk3 alsa-utils pipewire libpulse brltty" ;;
        apk)     echo "speech-dispatcher espeak-ng at-spi2-core gtk+3.0 alsa-utils pipewire-tools pulseaudio-utils brltty" ;;
        xbps-install) echo "speech-dispatcher espeak-ng at-spi2-core gtk+3 alsa-utils pipewire pulseaudio-utils brltty" ;;
        eopkg)   echo "speech-dispatcher espeak-ng at-spi2-core libgtk-3 alsa-utils pipewire pulseaudio brltty" ;;
        *) echo "" ;;
    esac
}

# Pakete zum Bauen aus dem Quellcode (nur nötig, wenn die mitgelieferten
# Programme auf diesem System nicht laufen). mingw baut die Wine-Brücke.
build_packages() {
    case "$1" in
        apt-get) echo "build-essential pkg-config curl mingw-w64" ;;
        dnf|yum) echo "gcc gcc-c++ make pkgconf-pkg-config|pkgconfig curl mingw64-gcc" ;;
        zypper)  echo "gcc gcc-c++ make pkg-config curl mingw64-cross-gcc" ;;
        pacman)  echo "base-devel pkgconf curl mingw-w64-gcc" ;;
        apk)     echo "build-base pkgconf curl mingw-w64-gcc" ;;
        xbps-install) echo "base-devel pkg-config curl cross-x86_64-w64-mingw32" ;;
        eopkg)   echo "system.devel pkgconf curl" ;;
        *) echo "" ;;
    esac
}

# Spracheingabe: Aufnahme (eines davon), Herunterladen und Entpacken.
voice_packages() {
    case "$1" in
        apt-get) echo "pipewire-bin|pulseaudio-utils|alsa-utils curl unzip" ;;
        dnf|yum) echo "pipewire-utils|pulseaudio-utils|alsa-utils curl unzip" ;;
        zypper)  echo "pipewire-tools|pulseaudio-utils|alsa-utils curl unzip" ;;
        pacman)  echo "pipewire|libpulse|alsa-utils curl unzip" ;;
        apk)     echo "pipewire-tools|pulseaudio-utils|alsa-utils curl unzip" ;;
        xbps-install) echo "pipewire|pulseaudio-utils|alsa-utils curl unzip" ;;
        eopkg)   echo "pipewire|pulseaudio|alsa-utils curl unzip" ;;
        *) echo "" ;;
    esac
}

# Whisper (whisper.cpp) wird aus dem Quellcode gebaut.
whisper_build_packages() {
    case "$1" in
        apt-get) echo "build-essential cmake git" ;;
        dnf|yum) echo "gcc gcc-c++ make cmake git" ;;
        zypper)  echo "gcc gcc-c++ make cmake git" ;;
        pacman)  echo "base-devel cmake git" ;;
        apk)     echo "build-base cmake git" ;;
        xbps-install) echo "base-devel cmake git" ;;
        eopkg)   echo "system.devel cmake git" ;;
        *) echo "" ;;
    esac
}

# Rust aus den Paketen der Distribution (falls kein rustup gewünscht ist).
# Ohne rustup gibt es kein Windows-Ziel, also keine Wine-Brücke.
rust_packages() {
    case "$1" in
        pacman|eopkg) echo "rust" ;;
        none) echo "" ;;
        *) echo "cargo" ;;
    esac
}

# Paketquellen auffrischen (einmal vor dem Installieren).
pm_refresh() {
    case "$1" in
        apt-get) root apt-get update -qq ;;
        zypper)  root zypper --non-interactive refresh ;;
        pacman)  root pacman -Sy --noconfirm ;;
        apk)     root apk update ;;
        xbps-install) root xbps-install -S ;;
        eopkg)   root eopkg update-repo ;;
        *) true ;;
    esac
}

# Ein oder mehrere Pakete installieren (ohne Rückfragen).
pm_install_one() {
    local pm="$1"
    shift
    case "$pm" in
        apt-get) root apt-get install -y "$@" ;;
        dnf)     root dnf install -y "$@" ;;
        yum)     root yum install -y "$@" ;;
        zypper)  root zypper --non-interactive install --no-recommends "$@" ;;
        pacman)  root pacman -S --needed --noconfirm "$@" ;;
        apk)     root apk add "$@" ;;
        xbps-install) root xbps-install -y "$@" ;;
        eopkg)   root eopkg install -y "$@" ;;
        *) return 1 ;;
    esac
}

# Gibt es das Paket in den Quellen? (für Alternativen "a|b")
pm_has() {
    local pm="$1" pkg="$2"
    case "$pm" in
        apt-get) apt-cache show "$pkg" > /dev/null 2>&1 ;;
        dnf)     dnf -q info "$pkg" > /dev/null 2>&1 ;;
        yum)     yum -q info "$pkg" > /dev/null 2>&1 ;;
        zypper)  zypper --non-interactive info "$pkg" 2>/dev/null | grep -q "^Name" ;;
        pacman)  pacman -Si "$pkg" > /dev/null 2>&1 || pacman -Sg "$pkg" > /dev/null 2>&1 ;;
        apk)     apk info -e "$pkg" > /dev/null 2>&1 || apk search -e "$pkg" 2>/dev/null | grep -q . ;;
        xbps-install) xbps-query -R "$pkg" > /dev/null 2>&1 ;;
        eopkg)   eopkg info "$pkg" > /dev/null 2>&1 ;;
        *) return 1 ;;
    esac
}

# Pakete installieren; was es nicht gibt, wird gemeldet und übersprungen.
# Aufruf: pm_install PAKETMANAGER "paket1 paket2|ersatz ..."
pm_install() {
    local pm="$1" list="$2" entry choice alt missing=() chosen=()
    [ -z "$list" ] && return 0
    for entry in $list; do
        choice=""
        if [[ "$entry" == *"|"* ]]; then
            IFS='|' read -r -a alt <<< "$entry"
            for a in "${alt[@]}"; do
                if [ "${DRY:-0}" = 1 ] || pm_has "$pm" "$a"; then
                    choice="$a"
                    break
                fi
            done
        else
            choice="$entry"
        fi
        if [ -z "$choice" ]; then
            missing+=("$entry")
        else
            chosen+=("$choice")
        fi
    done
    # Erst alle auf einmal (schnell); klappt das nicht, einzeln, damit ein
    # fehlendes Paket die anderen nicht aufhält.
    if [ "${#chosen[@]}" -gt 0 ] && ! pm_install_one "$pm" "${chosen[@]}"; then
        for choice in "${chosen[@]}"; do
            pm_install_one "$pm" "$choice" || missing+=("$choice")
        done
    fi
    if [ "${#missing[@]}" -gt 0 ]; then
        command -v t > /dev/null 2>&1 || t() { printf '%s' "$1"; }
        say "$(t "Nicht installiert (fehlt in den Paketquellen oder heißt anders):" "Not installed (missing in the package sources or named differently):") ${missing[*]}"
        say "$(t "Janus läuft meist trotzdem; diese Pakete bei Bedarf von Hand nachinstallieren." "Janus usually runs anyway; install these packages by hand if needed.")"
    fi
    return 0
}

# Name der Distribution für Meldungen.
distro_name() {
    if [ -r /etc/os-release ]; then
        # shellcheck disable=SC1091
        (. /etc/os-release && echo "${PRETTY_NAME:-${NAME:-Linux}}")
    else
        echo "Linux"
    fi
}
