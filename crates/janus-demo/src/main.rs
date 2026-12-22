//! janus-demo – Vorführungen mit Janus: Mikrofon und Ton der Soundkarte
//! (Sprachausgabe und Töne von Janus) zusammen aufnehmen oder als
//! virtuelles Mikrofon an Videokonferenzen (Zoom, Jitsi, Teams …) geben.
//! / Demonstrations with Janus: record microphone and sound card output
//! (speech and sounds of Janus) together, or give them to video conferences
//! as a virtual microphone.
//!
//! Technik: PipeWire (über pipewire-pulse) oder PulseAudio, gesteuert mit
//! `pactl`, aufgenommen mit `parec`. Es entsteht ein Mischpult „janus_demo“:
//! Mikrofon und das, was die Soundkarte ausgibt, laufen hinein; daraus wird
//! aufgenommen, und das virtuelle Mikrofon „Janus-Vorfuehrung“ gibt es weiter.
//! Nichts davon geht auf die Lautsprecher, es gibt also kein Echo.

use janus_core::i18n::tr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const SINK: &str = "janus_demo";
const MIC: &str = "janus_demo_mic";

/// `--kurz`: nur den Dateinamen nennen (für die Ansage der Erweiterung).
static SHORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn show(p: &Path) -> String {
    if SHORT.load(std::sync::atomic::Ordering::Relaxed) {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        p.display().to_string()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = janus_core::Settings::load();
    janus_core::i18n::set_language(settings.general.language.resolve());
    let mut opts = Options::default();
    let mut command = String::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-l" | "--sprache" | "--language" => {
                if let Some(v) = it.next() {
                    janus_core::i18n::set_language(if v.starts_with("de") {
                        janus_core::i18n::Lang::De
                    } else {
                        janus_core::i18n::Lang::En
                    });
                }
            }
            "--no-mic" | "--ohne-mikrofon" => opts.with_mic = false,
            "--flac" => opts.format = "flac",
            "--kurz" | "--short" => SHORT.store(true, std::sync::atomic::Ordering::Relaxed),
            "--wav" => opts.format = "wav",
            "-o" | "--datei" | "--file" => opts.file = it.next().map(PathBuf::from),
            "-h" | "--hilfe" | "--help" => command = "help".into(),
            c if command.is_empty() && !c.starts_with('-') => command = c.to_string(),
            c if !c.starts_with('-') && opts.file.is_none() => opts.file = Some(PathBuf::from(c)),
            other => {
                println!("{} {other}", tr("Unbekannte Angabe:", "Unknown argument:"));
                std::process::exit(2);
            }
        }
    }
    let result = match command.as_str() {
        "" | "status" | "zustand" => status(),
        "record" | "aufnehmen" | "aufnahme" => start_recording(&opts),
        "stop-recording" | "aufnahme-beenden" => stop_recording(true),
        "toggle-recording" | "aufnahme-umschalten" => {
            if load_state().recorder.is_some() {
                stop_recording(true)
            } else {
                start_recording(&opts)
            }
        }
        "mic-on" | "mikrofon-an" | "start" | "starten" => start_mic(&opts),
        "mic-off" | "mikrofon-aus" => stop_mic(),
        "toggle-mic" | "mikrofon-umschalten" => {
            if load_state().virtual_mic.is_some() {
                stop_mic()
            } else {
                start_mic(&opts)
            }
        }
        "stop" | "stopp" | "aus" => stop_all(),
        "help" | "hilfe" => {
            print_help();
            return;
        }
        other => Err(format!(
            "{} {other} ({})",
            tr("Unbekannter Befehl:", "Unknown command:"),
            tr("Hilfe mit --hilfe", "help with --help")
        )),
    };
    match result {
        Ok(text) => println!("{text}"),
        Err(text) => {
            println!("{text}");
            std::process::exit(1);
        }
    }
}

#[derive(Debug)]
struct Options {
    with_mic: bool,
    format: &'static str,
    file: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            with_mic: true,
            format: "wav",
            file: None,
        }
    }
}

fn print_help() {
    println!(
        "{}",
        tr(
            "janus-demo – Vorführungen: Mikrofon und Ton von Janus zusammen

  janus-demo aufnehmen [DATEI]   Aufnahme beginnen (Vorgabe: Ordner Musik/Janus-Aufnahmen)
  janus-demo aufnahme-beenden    Aufnahme beenden
  janus-demo mikrofon-an         virtuelles Mikrofon „Janus-Vorfuehrung“ für Konferenzen
  janus-demo mikrofon-aus        virtuelles Mikrofon abschalten
  janus-demo aufnahme-umschalten / mikrofon-umschalten   ein oder aus
  janus-demo stopp               alles beenden
  janus-demo status              was gerade läuft

Optionen:
  --ohne-mikrofon   nur den Ton der Soundkarte (Janus), ohne Mikrofon
  --flac            als FLAC statt WAV aufnehmen
  --kurz            nur den Dateinamen nennen
  -l de|en          Sprache

Englische Befehle gehen auch: record, stop-recording, mic-on, mic-off,
toggle-recording, toggle-mic, stop, status.",
            "janus-demo – demonstrations: microphone and Janus sound together

  janus-demo record [FILE]   start recording (default: folder Music/Janus-Aufnahmen)
  janus-demo stop-recording  stop recording
  janus-demo mic-on          virtual microphone \"Janus-Vorfuehrung\" for conferences
  janus-demo mic-off         switch the virtual microphone off
  janus-demo toggle-recording / toggle-mic   on or off
  janus-demo stop            stop everything
  janus-demo status          what is running

Options:
  --no-mic   only the sound card output (Janus), no microphone
  --flac     record as FLAC instead of WAV
  --short    name only the file, not the folder
  -l de|en   language

German commands work too: aufnehmen, aufnahme-beenden, mikrofon-an,
mikrofon-aus, aufnahme-umschalten, mikrofon-umschalten, stopp, status."
        )
    );
}

// ------------------------------------------------------------------ Zustand

/// Was gerade läuft; gespeichert im Steuerordner (nur für den Benutzer).
#[derive(Debug, Default, Clone, PartialEq)]
struct State {
    /// Module des Mischpults (Senke und Schleifen).
    mix: Vec<u32>,
    mic_included: bool,
    virtual_mic: Option<u32>,
    recorder: Option<u32>,
    file: Option<PathBuf>,
}

fn uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(0)
}

fn state_dir() -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let dir = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(r) if Path::new(&r).is_dir() => PathBuf::from(r).join("janus"),
        _ => {
            let run = PathBuf::from(format!("/run/user/{}", uid()));
            if run.is_dir() {
                run.join("janus")
            } else {
                PathBuf::from(format!("/tmp/janus-{}", uid()))
            }
        }
    };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    dir
}

fn state_file() -> PathBuf {
    state_dir().join("demo-state")
}

fn parse_state(text: &str) -> State {
    let mut s = State::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "mix" => s.mix = v.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
            "mic_included" => s.mic_included = v.trim() == "1",
            "virtual_mic" => s.virtual_mic = v.trim().parse().ok(),
            "recorder" => s.recorder = v.trim().parse().ok(),
            "file" if !v.trim().is_empty() => s.file = Some(PathBuf::from(v.trim())),
            _ => {}
        }
    }
    s
}

fn state_text(s: &State) -> String {
    format!(
        "mix={}\nmic_included={}\nvirtual_mic={}\nrecorder={}\nfile={}\n",
        s.mix
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(","),
        if s.mic_included { 1 } else { 0 },
        s.virtual_mic.map(|n| n.to_string()).unwrap_or_default(),
        s.recorder.map(|n| n.to_string()).unwrap_or_default(),
        s.file
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
    )
}

/// Gespeicherten Zustand lesen und mit der Wirklichkeit abgleichen
/// (nach einem Neustart von PipeWire sind die Module weg).
fn load_state() -> State {
    let mut s = std::fs::read_to_string(state_file())
        .map(|t| parse_state(&t))
        .unwrap_or_default();
    if let Some(pid) = s.recorder {
        if !recorder_alive(pid) {
            s.recorder = None;
        }
    }
    if !s.mix.is_empty() || s.virtual_mic.is_some() {
        if let Ok(loaded) = loaded_modules() {
            if !s.mix.iter().all(|m| loaded.contains(m)) {
                s.mix.clear();
            }
            if s.virtual_mic.is_some_and(|m| !loaded.contains(&m)) {
                s.virtual_mic = None;
            }
        }
    }
    s
}

fn save_state(s: &State) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = state_file();
    if *s == State::default() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
    {
        let _ = f.write_all(state_text(s).as_bytes());
    }
}

fn recorder_alive(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|c| String::from_utf8_lossy(&c).contains("parec"))
        .unwrap_or(false)
}

// ------------------------------------------------------------------ pactl

fn pactl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| {
            tr(
                "pactl fehlt. Nachinstallieren: sudo apt install pulseaudio-utils",
                "pactl is missing. Install it: sudo apt install pulseaudio-utils",
            )
            .to_string()
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "{} pactl {}: {}",
            tr("Fehler bei", "Error with"),
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn loaded_modules() -> Result<Vec<u32>, String> {
    Ok(pactl(&["list", "short", "modules"])?
        .lines()
        .filter_map(|l| l.split_whitespace().next()?.parse().ok())
        .collect())
}

fn info_value(key: &str) -> Option<String> {
    pactl(&["info"]).ok()?.lines().find_map(|l| {
        l.trim()
            .strip_prefix(key)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

/// Namen aus `pactl list short sinks|sources` (zweite Spalte).
fn short_names(kind: &str) -> Vec<String> {
    pactl(&["list", "short", kind])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split('\t').nth(1).map(String::from))
        .collect()
}

/// Die echte Ausgabe (Soundkarte), nicht unser Mischpult.
fn output_sink() -> Result<String, String> {
    let default = pactl(&["get-default-sink"])
        .ok()
        .or_else(|| info_value("Default Sink:"));
    if let Some(d) = default.filter(|d| !d.starts_with(SINK)) {
        return Ok(d);
    }
    short_names("sinks")
        .into_iter()
        .find(|n| !n.starts_with(SINK))
        .ok_or_else(|| tr("Keine Soundkarte gefunden.", "No sound card found.").to_string())
}

/// Das echte Mikrofon, kein Monitor und nicht unser virtuelles.
fn input_source() -> Result<String, String> {
    let real = |n: &str| !n.ends_with(".monitor") && !n.starts_with(SINK) && !n.starts_with(MIC);
    let default = pactl(&["get-default-source"])
        .ok()
        .or_else(|| info_value("Default Source:"));
    if let Some(d) = default.filter(|d| real(d)) {
        return Ok(d);
    }
    short_names("sources")
        .into_iter()
        .find(|n| real(n))
        .ok_or_else(|| tr("Kein Mikrofon gefunden.", "No microphone found.").to_string())
}

fn load_module(name: &str, args: &[String]) -> Result<u32, String> {
    let mut all = vec!["load-module", name];
    all.extend(args.iter().map(String::as_str));
    let out = pactl(&all)?;
    out.trim().parse().map_err(|_| {
        format!(
            "{} {name}: {out}",
            tr("Unerwartete Antwort bei", "Unexpected answer for")
        )
    })
}

fn unload(ids: &[u32]) {
    for id in ids.iter().rev() {
        let _ = pactl(&["unload-module", &id.to_string()]);
    }
}

// ------------------------------------------------------------------ Mischpult

/// Mischpult aufbauen, falls es noch nicht steht.
fn ensure_mix(s: &mut State, with_mic: bool) -> Result<(), String> {
    if !s.mix.is_empty() {
        return Ok(());
    }
    pactl(&["info"]).map_err(|e| {
        format!(
            "{} {e}",
            tr(
                "Kein Tonserver erreichbar (PipeWire oder PulseAudio).",
                "No sound server reachable (PipeWire or PulseAudio).",
            )
        )
    })?;
    let out = output_sink()?;
    let mic = if with_mic {
        Some(input_source()?)
    } else {
        None
    };
    let mut ids = Vec::new();
    let result = (|| -> Result<(), String> {
        ids.push(load_module(
            "module-null-sink",
            &[
                format!("sink_name={SINK}"),
                "sink_properties=device.description=Janus-Mischpult".into(),
            ],
        )?);
        // Ton der Soundkarte (Janus, Töne) ins Mischpult.
        ids.push(load_module(
            "module-loopback",
            &[
                format!("source={out}.monitor"),
                format!("sink={SINK}"),
                "latency_msec=30".into(),
            ],
        )?);
        if let Some(mic) = &mic {
            ids.push(load_module(
                "module-loopback",
                &[
                    format!("source={mic}"),
                    format!("sink={SINK}"),
                    "latency_msec=30".into(),
                ],
            )?);
        }
        Ok(())
    })();
    if let Err(e) = result {
        unload(&ids);
        return Err(e);
    }
    s.mix = ids;
    s.mic_included = mic.is_some();
    Ok(())
}

/// Mischpult abbauen, wenn weder Aufnahme noch virtuelles Mikrofon es braucht.
fn drop_mix_if_unused(s: &mut State) {
    if s.recorder.is_none() && s.virtual_mic.is_none() && !s.mix.is_empty() {
        unload(&s.mix);
        s.mix.clear();
    }
}

fn what(s: &State) -> &'static str {
    if s.mic_included {
        tr("Mikrofon und Janus", "microphone and Janus")
    } else {
        tr("nur Janus, ohne Mikrofon", "only Janus, no microphone")
    }
}

// ------------------------------------------------------------------ Befehle

fn start_mic(opts: &Options) -> Result<String, String> {
    let mut s = load_state();
    if s.virtual_mic.is_some() {
        return Ok(tr(
            "Das virtuelle Mikrofon läuft schon.",
            "The virtual microphone is already running.",
        )
        .into());
    }
    ensure_mix(&mut s, opts.with_mic)?;
    match load_module(
        "module-remap-source",
        &[
            format!("master={SINK}.monitor"),
            format!("source_name={MIC}"),
            "source_properties=device.description=Janus-Vorfuehrung".into(),
        ],
    ) {
        Ok(id) => s.virtual_mic = Some(id),
        Err(e) => {
            drop_mix_if_unused(&mut s);
            save_state(&s);
            return Err(e);
        }
    }
    save_state(&s);
    Ok(format!(
        "{} ({}). {}",
        tr(
            "Virtuelles Mikrofon „Janus-Vorfuehrung“ an",
            "Virtual microphone \"Janus-Vorfuehrung\" on",
        ),
        what(&s),
        tr(
            "In der Konferenz als Mikrofon „Janus-Vorfuehrung“ wählen.",
            "Choose \"Janus-Vorfuehrung\" as microphone in the conference.",
        )
    ))
}

fn stop_mic() -> Result<String, String> {
    let mut s = load_state();
    let Some(id) = s.virtual_mic.take() else {
        return Ok(tr(
            "Das virtuelle Mikrofon ist nicht an.",
            "The virtual microphone is not on.",
        )
        .into());
    };
    unload(&[id]);
    drop_mix_if_unused(&mut s);
    save_state(&s);
    Ok(tr("Virtuelles Mikrofon aus.", "Virtual microphone off.").into())
}

fn music_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    if let Ok(t) = std::fs::read_to_string(cfg.join("user-dirs.dirs")) {
        for l in t.lines() {
            if let Some(v) = l.trim().strip_prefix("XDG_MUSIC_DIR=") {
                let p = PathBuf::from(
                    v.trim_matches('"')
                        .replace("$HOME", &home.to_string_lossy()),
                );
                if p.is_dir() && p != home {
                    return p;
                }
            }
        }
    }
    for name in ["Musik", "Music"] {
        if home.join(name).is_dir() {
            return home.join(name);
        }
    }
    home
}

fn timestamp() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d-%H%M%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "aufnahme".into())
}

fn start_recording(opts: &Options) -> Result<String, String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::process::CommandExt;
    let mut s = load_state();
    if s.recorder.is_some() {
        return Ok(format!(
            "{} {}",
            tr("Die Aufnahme läuft schon:", "Recording is already running:"),
            s.file.as_deref().map(show).unwrap_or_default()
        ));
    }
    let file = match &opts.file {
        Some(f) => f.clone(),
        None => {
            let dir = music_dir().join("Janus-Aufnahmen");
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            dir.join(format!("janus-{}.{}", timestamp(), opts.format))
        }
    };
    let format = match file.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("flac") => "flac",
        _ => "wav",
    };
    // Die Aufnahme enthält alles, was Janus vorliest: nur für den Benutzer.
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&file)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    ensure_mix(&mut s, opts.with_mic)?;
    let child = Command::new("parec")
        .arg(format!("--device={SINK}.monitor"))
        .arg(format!("--file-format={format}"))
        .arg(&file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    let child = match child {
        Ok(c) => c,
        Err(_) => {
            drop_mix_if_unused(&mut s);
            save_state(&s);
            return Err(tr(
                "parec fehlt. Nachinstallieren: sudo apt install pulseaudio-utils",
                "parec is missing. Install it: sudo apt install pulseaudio-utils",
            )
            .into());
        }
    };
    s.recorder = Some(child.id());
    s.file = Some(file.clone());
    save_state(&s);
    std::thread::sleep(Duration::from_millis(300));
    if !recorder_alive(child.id()) {
        s.recorder = None;
        drop_mix_if_unused(&mut s);
        save_state(&s);
        return Err(tr(
            "Die Aufnahme ließ sich nicht starten.",
            "Recording could not be started.",
        )
        .into());
    }
    Ok(format!(
        "{} ({}): {}",
        tr("Aufnahme läuft", "Recording"),
        what(&s),
        show(&file)
    ))
}

fn stop_recording(drop_mix: bool) -> Result<String, String> {
    let mut s = load_state();
    let Some(pid) = s.recorder.take() else {
        return Ok(tr("Es läuft keine Aufnahme.", "No recording is running.").into());
    };
    // SIGINT: parec schreibt die Datei sauber zu Ende.
    let _ = Command::new("kill")
        .args(["-INT", &pid.to_string()])
        .status();
    for _ in 0..30 {
        if !recorder_alive(pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if recorder_alive(pid) {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
    let file = s.file.take();
    if drop_mix {
        drop_mix_if_unused(&mut s);
    }
    save_state(&s);
    let size = file
        .as_ref()
        .and_then(|f| std::fs::metadata(f).ok())
        .map(|m| m.len())
        .unwrap_or(0);
    Ok(format!(
        "{} {} ({} KB)",
        tr("Aufnahme beendet:", "Recording stopped:"),
        file.as_deref().map(show).unwrap_or_default(),
        size / 1024
    ))
}

fn stop_all() -> Result<String, String> {
    let mut parts = Vec::new();
    let s = load_state();
    if s.recorder.is_some() {
        parts.push(stop_recording(false)?);
    }
    let mut s = load_state();
    if let Some(id) = s.virtual_mic.take() {
        unload(&[id]);
        parts.push(tr("Virtuelles Mikrofon aus.", "Virtual microphone off.").to_string());
    }
    if !s.mix.is_empty() {
        unload(&s.mix);
        s.mix.clear();
    }
    save_state(&State::default());
    // Reste aus einem früheren Lauf (Zustandsdatei verloren) mit abbauen.
    if let Ok(list) = pactl(&["list", "short", "modules"]) {
        let stale: Vec<u32> = list
            .lines()
            .filter(|l| l.contains(SINK))
            .filter_map(|l| l.split_whitespace().next()?.parse().ok())
            .collect();
        unload(&stale);
    }
    if parts.is_empty() {
        parts.push(tr("Vorführung beendet.", "Demonstration stopped.").into());
    }
    Ok(parts.join(" "))
}

fn status() -> Result<String, String> {
    let s = load_state();
    save_state(&s);
    let mut parts = Vec::new();
    if s.recorder.is_some() {
        parts.push(format!(
            "{} {}",
            tr("Aufnahme läuft:", "Recording:"),
            s.file.as_deref().map(show).unwrap_or_default()
        ));
    }
    if s.virtual_mic.is_some() {
        parts.push(tr("Virtuelles Mikrofon an.", "Virtual microphone on.").into());
    }
    if parts.is_empty() {
        return Ok(tr(
            "Keine Aufnahme, kein virtuelles Mikrofon.",
            "No recording, no virtual microphone.",
        )
        .into());
    }
    parts.push(format!("({})", what(&s)));
    Ok(parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trip() {
        let s = State {
            mix: vec![3, 4, 5],
            mic_included: true,
            virtual_mic: Some(7),
            recorder: Some(1234),
            file: Some(PathBuf::from("/home/w/Musik/Janus-Aufnahmen/janus-1.wav")),
        };
        assert_eq!(parse_state(&state_text(&s)), s);
        assert_eq!(
            parse_state(&state_text(&State::default())),
            State::default()
        );
        assert_eq!(parse_state("unsinn\nmix=a,2\n").mix, vec![2]);
    }
}
