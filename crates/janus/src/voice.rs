//! Spracheingabe in der Shell: Mikrofon aufnehmen und erkennen.
//!
//! * Aufnahme: ein Programm, das rohe 16-kHz-Mono-Daten ausgibt (parec,
//!   pw-record oder arecord, oder der Befehl aus den Einstellungen).
//! * Vosk: `libvosk.so` wird zur Laufzeit geladen (wie GTK im
//!   Einstellungsfenster), kein Rust-Paket nötig. Das Modell bleibt geladen.
//! * Whisper: das Programm `whisper-cli` aus whisper.cpp bekommt eine
//!   WAV-Datei im privaten Laufzeitordner (0700), die danach gelöscht wird.
//!
//! Datenschutz: Weder Ton noch erkannter Text werden gespeichert oder
//! protokolliert. Das Mikrofon ist nur offen, solange Janus zuhört.

use janus_core::i18n::{language, tr, Lang};
use janus_core::settings::{VoiceEngine, VoiceSettings};
use janus_core::voice::{ListenRequest, SilenceDetector, VoiceEvent};
use janus_core::Input;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

const RATE: usize = 16_000;

/// Läuft im Hintergrund; der Reducer erfährt alles über `Input::Voice`.
pub struct Voice {
    tx: mpsc::Sender<Input>,
    stop: Option<Arc<AtomicBool>>,
}

impl Voice {
    pub fn new(tx: mpsc::Sender<Input>) -> Voice {
        Voice { tx, stop: None }
    }

    /// Zuhören und erkennen (in einem eigenen Thread).
    pub fn listen(&mut self, req: ListenRequest) {
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ev = match run(&req, &stop, &tx) {
                Ok(text) => VoiceEvent::Text(text),
                Err(msg) => VoiceEvent::Failed(msg),
            };
            let _ = tx.send(Input::Voice(ev));
        });
    }

    /// Jetzt aufhören zuzuhören (Janus+V nochmal).
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            s.store(true, Ordering::SeqCst);
        }
    }
}

fn de_en(de: &str, en: &str) -> String {
    match language() {
        Lang::De => de.to_string(),
        Lang::En => en.to_string(),
    }
}

fn run(req: &ListenRequest, stop: &AtomicBool, tx: &mpsc::Sender<Input>) -> Result<String, String> {
    let s = &req.settings;
    // Erst prüfen, ob die Erkennung da ist – sonst spricht man ins Leere.
    // Fehlt sie, gleich die Einrichtung anbieten.
    let engine = match Engine::find(s, &req.language) {
        Ok(e) => e,
        Err(msg) => {
            if offer_setup() {
                return Err(de_en(
                    "Die Spracheingabe ist noch nicht eingerichtet. Gleich kommt die Frage, ob Whisper oder Vosk eingerichtet werden soll.",
                    "Voice input is not set up yet. A question follows whether Whisper or Vosk should be set up.",
                ));
            }
            return Err(msg);
        }
    };
    // Vosk-Modell schon laden, während aufgenommen wird.
    let preload = match &engine {
        Engine::Vosk { library, model } => {
            let (l, m) = (library.clone(), model.clone());
            Some(std::thread::spawn(move || vosk::model(&l, &m).map(|_| ())))
        }
        Engine::Whisper { .. } => None,
    };
    let audio = record(s, stop)?;
    let _ = tx.send(Input::Voice(VoiceEvent::Recognizing));
    if let Some(h) = preload {
        h.join().map_err(|_| "Vosk".to_string())??;
    }
    if audio.is_empty() {
        return Ok(String::new());
    }
    match engine {
        Engine::Vosk { library, model } => vosk::recognize(&library, &model, &audio),
        Engine::Whisper { program, model } => whisper(&program, &model, &req.language, &audio),
    }
}

// ---------------------------------------------------------------------------
// Aufnahme

/// Aufnahme-Befehl: aus den Einstellungen oder das erste vorhandene Programm.
fn recorder(s: &VoiceSettings) -> Result<Vec<String>, String> {
    let own: Vec<String> = s.recorder.split_whitespace().map(String::from).collect();
    if !own.is_empty() {
        return Ok(own);
    }
    let candidates: [&[&str]; 3] = [
        &[
            "parec",
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16le",
            "--latency-msec=50",
        ],
        &[
            "pw-record",
            "--rate",
            "16000",
            "--channels",
            "1",
            "--format",
            "s16",
            "-",
        ],
        &[
            "arecord", "-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-t", "raw",
        ],
    ];
    for c in candidates {
        if in_path(c[0]).is_some() {
            return Ok(c.iter().map(|a| a.to_string()).collect());
        }
    }
    Err(de_en(
        "Kein Aufnahmeprogramm gefunden. Bitte pulseaudio-utils oder alsa-utils installieren.",
        "No recording program found. Please install pulseaudio-utils or alsa-utils.",
    ))
}

/// Nimmt auf, bis Janus+V gedrückt wird, eine Sprechpause kommt oder die
/// Höchstdauer erreicht ist. Gibt die Samples zurück (leer = nichts gesagt).
fn record(s: &VoiceSettings, stop: &AtomicBool) -> Result<Vec<i16>, String> {
    let cmd = recorder(s)?;
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", cmd[0]))?;
    let mut out = child.stdout.take().expect("piped");
    let mut detector = SilenceDetector::default();
    let max = s.max_seconds.clamp(5, 120) as usize * RATE;
    // Die ersten 200 ms enthalten den Startton aus den Lautsprechern.
    let mut skip = RATE / 5;
    let mut audio: Vec<i16> = Vec::new();
    let mut buf = [0u8; 3200]; // 100 ms
    let mut carry: Option<u8> = None;
    let mut got_any = false;
    let mut manual = false;
    loop {
        if stop.load(Ordering::SeqCst) {
            manual = true;
            break;
        }
        let n = match out.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        got_any = true;
        let mut bytes: Vec<u8> = carry.take().into_iter().collect();
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() % 2 == 1 {
            carry = bytes.pop();
        }
        let mut chunk: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        if skip > 0 {
            let k = skip.min(chunk.len());
            chunk.drain(..k);
            skip -= k;
        }
        audio.extend_from_slice(&chunk);
        if s.stop_on_silence && detector.feed(&chunk) {
            break;
        }
        if audio.len() >= max {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if !got_any {
        return Err(de_en(
            "Das Mikrofon liefert keinen Ton.",
            "The microphone delivers no sound.",
        ));
    }
    // Automatisch beendet, ohne dass jemand sprach: nichts zu erkennen.
    if !manual && s.stop_on_silence && !detector.heard_speech() {
        return Ok(Vec::new());
    }
    Ok(audio)
}

// ---------------------------------------------------------------------------
// Dateien finden

/// Wo Janus Modelle und Programme der Spracheingabe sucht.
pub fn voice_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    if let Some(d) = data {
        dirs.push(d.join("janus/voice"));
    }
    dirs.push(PathBuf::from("/usr/local/share/janus/voice"));
    dirs.push(PathBuf::from("/usr/share/janus/voice"));
    dirs
}

fn in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn language_name(lang: &str) -> String {
    match (language(), lang) {
        (Lang::De, "de") => "Deutsch".into(),
        (Lang::De, "en") => "Englisch".into(),
        (Lang::En, "de") => "German".into(),
        (Lang::En, "en") => "English".into(),
        (_, l) => l.into(),
    }
}

/// Passt ein Modellname zur Sprache? ("vosk-model-small-de-0.15",
/// "vosk-model-en-us-0.22")
fn model_matches(name: &str, lang: &str) -> bool {
    name.split(['-', '_', '.']).any(|part| part == lang)
}

pub fn find_vosk_model(s: &VoiceSettings, lang: &str) -> Option<PathBuf> {
    if !s.vosk_model.is_empty() {
        return Some(PathBuf::from(&s.vosk_model)).filter(|p| p.is_dir());
    }
    voice_dirs().iter().flat_map(|d| entries(d)).find(|p| {
        let n = file_name(p);
        p.is_dir() && n.starts_with("vosk-model") && model_matches(&n, lang)
    })
}

pub fn find_vosk_library(s: &VoiceSettings) -> Option<PathBuf> {
    if !s.vosk_library.is_empty() {
        return Some(PathBuf::from(&s.vosk_library)).filter(|p| p.is_file());
    }
    let mut list: Vec<PathBuf> = voice_dirs().iter().map(|d| d.join("libvosk.so")).collect();
    for d in ["/usr/local/lib", "/usr/lib", "/usr/lib/x86_64-linux-gnu"] {
        list.push(Path::new(d).join("libvosk.so"));
    }
    // pip install vosk (für den Benutzer oder systemweit)
    let mut py_dirs = Vec::new();
    if let Some(h) = std::env::var_os("HOME") {
        py_dirs.push(PathBuf::from(h).join(".local/lib"));
    }
    py_dirs.push(PathBuf::from("/usr/local/lib"));
    py_dirs.push(PathBuf::from("/usr/lib"));
    for base in py_dirs {
        for py in entries(&base) {
            if file_name(&py).starts_with("python3") {
                for sub in ["site-packages", "dist-packages"] {
                    list.push(py.join(sub).join("vosk/libvosk.so"));
                }
            }
        }
    }
    list.push(PathBuf::from(
        "/usr/lib/python3/dist-packages/vosk/libvosk.so",
    ));
    list.into_iter().find(|p| p.is_file())
}

pub fn find_whisper_program(s: &VoiceSettings) -> Option<PathBuf> {
    if !s.whisper_program.is_empty() {
        let p = PathBuf::from(&s.whisper_program);
        return if p.components().count() == 1 {
            in_path(&s.whisper_program)
        } else {
            Some(p).filter(|p| p.is_file())
        };
    }
    for d in voice_dirs() {
        for p in [
            d.join("whisper.cpp/build/bin/whisper-cli"),
            d.join("whisper-cli"),
        ] {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    ["whisper-cli", "whisper-cpp", "whisper.cpp"]
        .iter()
        .find_map(|n| in_path(n))
}

pub fn find_whisper_model(s: &VoiceSettings, lang: &str) -> Option<PathBuf> {
    if !s.whisper_model.is_empty() {
        return Some(PathBuf::from(&s.whisper_model)).filter(|p| p.is_file());
    }
    let models: Vec<PathBuf> = voice_dirs()
        .iter()
        .flat_map(|d| {
            let mut v = entries(d);
            v.extend(entries(&d.join("whisper.cpp/models")));
            v
        })
        .filter(|p| {
            let n = file_name(p);
            // ".en"-Modelle können nur Englisch.
            n.starts_with("ggml-") && n.ends_with(".bin") && (lang == "en" || !n.contains(".en."))
        })
        .collect();
    // Gute Mischung aus Genauigkeit und Tempo zuerst.
    for want in ["large-v3-turbo", "small", "base", "medium", "large", "tiny"] {
        if let Some(p) = models.iter().find(|p| file_name(p).contains(want)) {
            return Some(p.clone());
        }
    }
    models.into_iter().next()
}

/// Das Fenster „Spracheingabe einrichten“ öffnen (janus-settings
/// --setup-voice), nachdem Janus ausgeredet hat. Höchstens einmal pro Minute,
/// damit mehrfaches Janus+V nicht mehrere Fenster öffnet.
fn offer_setup() -> bool {
    use std::sync::atomic::AtomicU64;
    static LAST: AtomicU64 = AtomicU64::new(0);
    if cfg!(test) {
        return false;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = LAST.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < 60 {
        return false;
    }
    LAST.store(now, Ordering::Relaxed);
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(4));
        let exe = crate::helper_exe("janus-settings");
        if let Err(e) = std::process::Command::new(&exe)
            .arg("--setup-voice")
            .stdin(std::process::Stdio::null())
            .spawn()
        {
            eprintln!("{}: {e}", exe.display());
        }
    });
    true
}

fn missing_hint() -> String {
    de_en(
        "Installieren im Einstellungsfenster, Register Spracheingabe, oder mit install-voice.sh.",
        "Install it in the settings window, Voice input tab, or with install-voice.sh.",
    )
}

enum Engine {
    Vosk { library: PathBuf, model: PathBuf },
    Whisper { program: PathBuf, model: PathBuf },
}

impl Engine {
    fn find(s: &VoiceSettings, lang: &str) -> Result<Engine, String> {
        match s.engine {
            VoiceEngine::Vosk => {
                let library = find_vosk_library(s).ok_or_else(|| {
                    format!(
                        "{} {}",
                        de_en("Vosk fehlt.", "Vosk is missing."),
                        missing_hint()
                    )
                })?;
                let model = find_vosk_model(s, lang).ok_or_else(|| {
                    let t = match language() {
                        Lang::De => {
                            format!("Kein Vosk-Modell für {} gefunden.", language_name(lang))
                        }
                        Lang::En => format!("No Vosk model for {} found.", language_name(lang)),
                    };
                    format!("{t} {}", missing_hint())
                })?;
                Ok(Engine::Vosk { library, model })
            }
            VoiceEngine::Whisper => {
                let program = find_whisper_program(s).ok_or_else(|| {
                    format!(
                        "{} {}",
                        de_en("Whisper fehlt.", "Whisper is missing."),
                        missing_hint()
                    )
                })?;
                let model = find_whisper_model(s, lang).ok_or_else(|| {
                    let t = match language() {
                        Lang::De => {
                            format!("Kein Whisper-Modell für {} gefunden.", language_name(lang))
                        }
                        Lang::En => format!("No Whisper model for {} found.", language_name(lang)),
                    };
                    format!("{t} {}", missing_hint())
                })?;
                Ok(Engine::Whisper { program, model })
            }
        }
    }
}

/// Kurzer Bericht für das Einstellungsfenster bzw. `janus --voice-status`.
pub fn status(s: &VoiceSettings, lang: &str) -> String {
    let show = |p: Option<PathBuf>| match p {
        Some(p) => p.display().to_string(),
        None => tr("fehlt", "missing").to_string(),
    };
    format!(
        "Vosk: {}, {}: {}\nWhisper: {}, {}: {}\n{}: {}",
        show(find_vosk_library(s)),
        tr("Modell", "model"),
        show(find_vosk_model(s, lang)),
        show(find_whisper_program(s)),
        tr("Modell", "model"),
        show(find_whisper_model(s, lang)),
        tr("Aufnahme", "Recording"),
        recorder(s).map_or_else(|e| e, |c| c[0].clone()),
    )
}

// ---------------------------------------------------------------------------
// Vosk über libvosk.so

mod vosk {
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_float, c_int, c_void};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    extern "C" {
        fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    struct Api {
        set_log_level: unsafe extern "C" fn(c_int),
        model_new: unsafe extern "C" fn(*const c_char) -> *mut c_void,
        recognizer_new: unsafe extern "C" fn(*mut c_void, c_float) -> *mut c_void,
        accept_waveform: unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_int,
        final_result: unsafe extern "C" fn(*mut c_void) -> *const c_char,
        recognizer_free: unsafe extern "C" fn(*mut c_void),
    }

    /// Geladene Bibliothek und Modell (Modelle zu laden dauert Sekunden).
    struct Loaded {
        library: PathBuf,
        api: Api,
        model: Option<(PathBuf, usize)>,
    }

    // SAFETY: Zeiger werden nur unter dem Mutex benutzt.
    unsafe impl Send for Loaded {}

    static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

    fn load_api(lib: &Path) -> Result<Api, String> {
        let name = CString::new(lib.as_os_str().to_string_lossy().as_bytes())
            .map_err(|e| e.to_string())?;
        // SAFETY: gültiger Name; RTLD_NOW.
        let h = unsafe { dlopen(name.as_ptr(), 2) };
        if h.is_null() {
            return Err(format!(
                "{} {}",
                super::de_en("Vosk lässt sich nicht laden:", "Cannot load Vosk:"),
                lib.display()
            ));
        }
        macro_rules! sym {
            ($n:literal, $t:ty) => {{
                // SAFETY: Name nullterminiert.
                let p = unsafe { dlsym(h, concat!($n, "\0").as_ptr() as *const c_char) };
                if p.is_null() {
                    return Err(janus_core::trf!(
                        "libvosk: {} fehlt",
                        "libvosk: {} is missing",
                        $n
                    ));
                }
                // SAFETY: Signatur wie in vosk_api.h.
                unsafe { std::mem::transmute::<*mut c_void, $t>(p) }
            }};
        }
        Ok(Api {
            set_log_level: sym!("vosk_set_log_level", unsafe extern "C" fn(c_int)),
            model_new: sym!(
                "vosk_model_new",
                unsafe extern "C" fn(*const c_char) -> *mut c_void
            ),
            recognizer_new: sym!(
                "vosk_recognizer_new",
                unsafe extern "C" fn(*mut c_void, c_float) -> *mut c_void
            ),
            accept_waveform: sym!(
                "vosk_recognizer_accept_waveform",
                unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_int
            ),
            final_result: sym!(
                "vosk_recognizer_final_result",
                unsafe extern "C" fn(*mut c_void) -> *const c_char
            ),
            recognizer_free: sym!("vosk_recognizer_free", unsafe extern "C" fn(*mut c_void)),
        })
    }

    /// Bibliothek und Modell laden (oder die schon geladenen nehmen).
    fn with_model<T>(
        lib: &Path,
        model: &Path,
        f: impl FnOnce(&Api, *mut c_void) -> T,
    ) -> Result<T, String> {
        let mut guard = LOADED.lock().map_err(|_| "Vosk".to_string())?;
        if guard.as_ref().map_or(true, |l| l.library != lib) {
            let api = load_api(lib)?;
            // SAFETY: Funktion aus libvosk; -1 = keine Meldungen.
            unsafe { (api.set_log_level)(-1) };
            *guard = Some(Loaded {
                library: lib.to_path_buf(),
                api,
                model: None,
            });
        }
        let l = guard.as_mut().expect("eben gesetzt");
        if l.model.as_ref().map_or(true, |(p, _)| p != model) {
            let path = CString::new(model.as_os_str().to_string_lossy().as_bytes())
                .map_err(|e| e.to_string())?;
            // SAFETY: gültiger Pfad.
            let m = unsafe { (l.api.model_new)(path.as_ptr()) };
            if m.is_null() {
                return Err(format!(
                    "{} {}",
                    super::de_en(
                        "Vosk-Modell lässt sich nicht laden:",
                        "Cannot load the Vosk model:"
                    ),
                    model.display()
                ));
            }
            // Das alte Modell bleibt im Speicher (selten, und sicher).
            l.model = Some((model.to_path_buf(), m as usize));
        }
        let m = l.model.as_ref().expect("geladen").1 as *mut c_void;
        Ok(f(&l.api, m))
    }

    pub fn model(lib: &Path, model: &Path) -> Result<(), String> {
        with_model(lib, model, |_, _| ())
    }

    pub fn recognize(lib: &Path, model: &Path, audio: &[i16]) -> Result<String, String> {
        with_model(lib, model, |api, m| {
            // SAFETY: Modell lebt; 16 kHz wie die Aufnahme.
            let rec = unsafe { (api.recognizer_new)(m, super::RATE as c_float) };
            if rec.is_null() {
                return Err("Vosk: recognizer".to_string());
            }
            let bytes: Vec<u8> = audio.iter().flat_map(|s| s.to_le_bytes()).collect();
            for chunk in bytes.chunks(8000) {
                // SAFETY: Puffer gültig für die angegebene Länge.
                unsafe {
                    (api.accept_waveform)(
                        rec,
                        chunk.as_ptr() as *const c_char,
                        chunk.len() as c_int,
                    )
                };
            }
            // SAFETY: Ergebnis gehört dem Recognizer, gültig bis zum Freigeben.
            let json = unsafe {
                let p = (api.final_result)(rec);
                let s = if p.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(p).to_string_lossy().into_owned()
                };
                (api.recognizer_free)(rec);
                s
            };
            Ok(janus_core::voice::json_text(&json).unwrap_or_default())
        })?
    }
}

// ---------------------------------------------------------------------------
// Whisper über whisper-cli

/// Privater Ordner für die kurze WAV-Datei (wie der Steuerordner: 0700).
fn private_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("janus");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

fn write_wav(path: &Path, audio: &[i16]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = std::io::BufWriter::new(opts.open(path)?);
    let data = (audio.len() * 2) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&(RATE as u32).to_le_bytes())?;
    f.write_all(&(RATE as u32 * 2).to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data.to_le_bytes())?;
    for s in audio {
        f.write_all(&s.to_le_bytes())?;
    }
    f.flush()
}

/// Ausgabe von whisper-cli säubern: Zeilen zusammen, Marken wie
/// "[BLANK_AUDIO]" oder "(Musik)" weg.
pub fn clean_whisper_output(out: &str) -> String {
    let mut text = String::new();
    for line in out.lines() {
        let mut l = line.trim().to_string();
        // Falls doch Zeitstempel kommen: "[00:00:00.000 --> 00:00:02.000]   Hallo"
        if l.starts_with('[') && l.contains("-->") {
            l = l
                .split_once(']')
                .map_or(l.clone(), |(_, r)| r.trim().to_string());
        }
        let mut kept = String::new();
        let mut depth = 0;
        for c in l.chars() {
            match c {
                '[' | '(' => depth += 1,
                ']' | ')' if depth > 0 => depth -= 1,
                _ if depth == 0 => kept.push(c),
                _ => {}
            }
        }
        let kept = kept.trim();
        if !kept.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(kept);
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn whisper(program: &Path, model: &Path, lang: &str, audio: &[i16]) -> Result<String, String> {
    let wav = private_dir().join(format!("voice-{}.wav", std::process::id()));
    write_wav(&wav, audio).map_err(|e| format!("{}: {e}", wav.display()))?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let out = Command::new(program)
        .arg("-m")
        .arg(model)
        .args(["-l", lang, "-t", &threads.to_string(), "-nt", "-np", "-f"])
        .arg(&wav)
        .stdin(Stdio::null())
        .output();
    let _ = std::fs::remove_file(&wav);
    let out = out.map_err(|e| format!("{}: {e}", program.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(format!("Whisper: {last}"));
    }
    Ok(clean_whisper_output(&String::from_utf8_lossy(&out.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_output_is_cleaned() {
        assert_eq!(
            clean_whisper_output("\n Wie spät ist es?\n"),
            "Wie spät ist es?"
        );
        assert_eq!(clean_whisper_output(" [BLANK_AUDIO]\n"), "");
        assert_eq!(
            clean_whisper_output("[00:00:00.000 --> 00:00:02.000]   Hallo (Musik) Welt\n"),
            "Hallo Welt"
        );
    }

    /// Aufnahme-Datei: 0,5 s leise, 1 s laut (wie Sprache), 2 s leise.
    fn fake_audio(dir: &Path) -> PathBuf {
        let mut bytes = Vec::new();
        for i in 0..(RATE * 7 / 2) {
            let loud = (RATE / 2..RATE * 3 / 2).contains(&i);
            let v: i16 = if loud {
                if i % 20 < 10 {
                    4000
                } else {
                    -4000
                }
            } else {
                (i % 7) as i16 - 3
            };
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let p = dir.join("audio.raw");
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("janus-voice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn request(s: VoiceSettings) -> ListenRequest {
        ListenRequest {
            mode: janus_core::voice::VoiceMode::Command,
            settings: s,
            language: "de".into(),
        }
    }

    #[test]
    fn whisper_end_to_end_with_fake_programs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("whisper");
        let audio = fake_audio(&dir);
        let prog = dir.join("whisper-cli");
        // Antwortet nur, wenn die WAV-Datei da ist und Daten hat.
        std::fs::write(
            &prog,
            "#!/bin/sh\nfor a; do f=$a; done\nhead -c 4 \"$f\" | grep -q RIFF || exit 3\n\
             [ $(wc -c < \"$f\") -gt 30000 ] || exit 4\necho ' Wie spät ist es?'\n",
        )
        .unwrap();
        std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
        let model = dir.join("ggml-small.bin");
        std::fs::write(&model, b"x").unwrap();
        let mut s = janus_core::Settings::default().voice;
        s.engine = VoiceEngine::Whisper;
        s.whisper_program = prog.display().to_string();
        s.whisper_model = model.display().to_string();
        s.recorder = format!("cat {}", audio.display());
        let (tx, rx) = mpsc::channel();
        let stop = AtomicBool::new(false);
        let text = run(&request(s), &stop, &tx).unwrap();
        assert_eq!(text, "Wie spät ist es?");
        assert_eq!(
            rx.try_recv().unwrap(),
            Input::Voice(VoiceEvent::Recognizing)
        );
        // Die WAV-Datei ist wieder weg.
        let wav = private_dir().join(format!("voice-{}.wav", std::process::id()));
        assert!(!wav.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vosk_end_to_end_with_fake_library() {
        let dir = temp_dir("vosk");
        let src = dir.join("fake.c");
        std::fs::write(
            &src,
            r#"#include <stdlib.h>
#include <stdio.h>
static long total;
void vosk_set_log_level(int l) {}
void *vosk_model_new(const char *p) { return (void*)1; }
void *vosk_recognizer_new(void *m, float rate) { total = 0; return rate == 16000.0f ? (void*)2 : 0; }
int vosk_recognizer_accept_waveform(void *r, const char *d, int n) { total += n; return 0; }
static char buf[200];
const char *vosk_recognizer_final_result(void *r) {
  snprintf(buf, sizeof buf, "{\n  \"text\" : \"titel %ld\"\n}", total > 30000 ? 1L : 0L);
  return buf;
}
void vosk_recognizer_free(void *r) {}
"#,
        )
        .unwrap();
        let lib = dir.join("libvosk.so");
        let Ok(status) = Command::new("gcc")
            .args(["-shared", "-fPIC", "-o"])
            .arg(&lib)
            .arg(&src)
            .status()
        else {
            eprintln!("gcc fehlt: Vosk-Test übersprungen");
            return;
        };
        assert!(status.success(), "Test-Bibliothek ließ sich nicht bauen");
        let model = dir.join("vosk-model-small-de-0.15");
        std::fs::create_dir_all(&model).unwrap();
        let mut s = janus_core::Settings::default().voice;
        s.engine = VoiceEngine::Vosk;
        s.vosk_library = lib.display().to_string();
        s.vosk_model = model.display().to_string();
        s.recorder = format!("cat {}", fake_audio(&dir).display());
        let (tx, _rx) = mpsc::channel();
        let text = run(&request(s), &AtomicBool::new(false), &tx).unwrap();
        assert_eq!(text, "titel 1");
        assert_eq!(
            janus_core::voice::match_command(&text),
            Some(janus_core::Command::ReadTitle)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_engine_is_reported_before_recording() {
        let mut s = janus_core::Settings::default().voice;
        s.engine = VoiceEngine::Whisper;
        s.whisper_program = "/nicht/da/whisper-cli".into();
        s.recorder = "false".into();
        let (tx, rx) = mpsc::channel();
        let err = run(&request(s), &AtomicBool::new(false), &tx).unwrap_err();
        assert!(err.contains("Whisper"), "{err}");
        assert!(rx.try_recv().is_err(), "nicht aufgenommen");
    }

    #[test]
    fn model_names() {
        assert!(model_matches("vosk-model-small-de-0.15", "de"));
        assert!(model_matches("vosk-model-en-us-0.22", "en"));
        assert!(!model_matches("vosk-model-small-de-0.15", "en"));
        assert!(!model_matches("vosk-model-small-en-us-0.15", "de"));
    }
}
