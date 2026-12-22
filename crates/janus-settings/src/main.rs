//! Einstellungsfenster für Janus.
//!
//! Ein normales GTK3-Fenster, damit Janus (und jeder andere Screenreader)
//! es über AT-SPI vorlesen kann. GTK wird zur Laufzeit geladen
//! (`libgtk-3.so.0`, auf jedem Mint/Ubuntu vorhanden); es braucht also weder
//! Entwicklerpakete noch Crates aus dem Netz.
//!
//! Bedienung:
//! * Register (Strg+Bild ab/auf oder Alt+Buchstabe): Sprache, Braille,
//!   Tastatur, Klang, Allgemein. Jede Beschriftung hat ein Tastenkürzel.
//! * Die Texte gibt es auf Deutsch und Englisch (Einstellung "Sprache von Janus").
//! * **Testen** spricht einen Satz mit den eingestellten Werten.
//! * **Übernehmen** speichert, **OK** speichert und schließt,
//!   **Abbrechen** (oder Escape) schließt ohne zu speichern.
//!
//! Janus beobachtet die Datei und übernimmt Änderungen sofort
//! ("Einstellungen übernommen").
//!
//! `janus-settings --self-test` baut das Fenster, ändert Werte,
//! speichert und prüft das Ergebnis (für Tests ohne Bildschirmleser).

use janus_core::i18n::tr;
use janus_core::settings::{
    Echo, JanusKey, PrintColors, Punctuation, Settings, UiLanguage, VoiceEngine,
};
use janus_core::RoleSounds;
use janus_speech::ssip::{SsipSpeech, Voice};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uint, c_ulong, c_void};

type W = *mut c_void;

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// GTK-Funktionen, die das Fenster braucht, zur Laufzeit geladen.
macro_rules! gtk_api {
    ($($name:ident : fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Gtk { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Gtk {
            fn load() -> Result<Gtk, String> {
                let mut handle = std::ptr::null_mut();
                for lib in ["libgtk-3.so.0", "libgtk-3.so"] {
                    let name = CString::new(lib).unwrap();
                    // SAFETY: gültiger Name; RTLD_NOW | RTLD_GLOBAL.
                    handle = unsafe { dlopen(name.as_ptr(), 2 | 0x100) };
                    if !handle.is_null() { break; }
                }
                if handle.is_null() {
                    return Err(janus_core::i18n::tr("GTK 3 (libgtk-3.so.0) nicht gefunden: sudo apt install libgtk-3-0", "GTK 3 (libgtk-3.so.0) not found: sudo apt install libgtk-3-0").into());
                }
                Ok(Gtk { $($name: {
                    let sym = concat!(stringify!($name), "\0");
                    // SAFETY: Name nullterminiert; Signatur wie in den GTK-Headern.
                    let p = unsafe { dlsym(handle, sym.as_ptr() as *const c_char) };
                    if p.is_null() {
                        return Err(janus_core::trf!("GTK-Funktion {} fehlt", "GTK function {} is missing", stringify!($name)));
                    }
                    unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(p) }
                },)* })
            }
        }
    };
}

gtk_api! {
    gtk_init_check: fn(*mut c_int, *mut *mut *mut c_char) -> c_int;
    gtk_dialog_new: fn() -> W;
    gtk_window_set_title: fn(W, *const c_char);
    gtk_window_set_default_size: fn(W, c_int, c_int);
    gtk_dialog_add_button: fn(W, *const c_char, c_int) -> W;
    gtk_dialog_set_default_response: fn(W, c_int);
    gtk_dialog_get_content_area: fn(W) -> W;
    gtk_dialog_run: fn(W) -> c_int;
    gtk_widget_destroy: fn(W);
    gtk_widget_show_all: fn(W);
    gtk_widget_set_halign: fn(W, c_int);
    gtk_widget_set_hexpand: fn(W, c_int);
    gtk_box_pack_start: fn(W, W, c_int, c_int, c_uint);
    gtk_container_set_border_width: fn(W, c_uint);
    gtk_notebook_new: fn() -> W;
    gtk_notebook_append_page: fn(W, W, W) -> c_int;
    gtk_label_new: fn(*const c_char) -> W;
    gtk_label_new_with_mnemonic: fn(*const c_char) -> W;
    gtk_label_set_mnemonic_widget: fn(W, W);
    gtk_label_set_line_wrap: fn(W, c_int);
    gtk_grid_new: fn() -> W;
    gtk_grid_attach: fn(W, W, c_int, c_int, c_int, c_int);
    gtk_grid_set_row_spacing: fn(W, c_uint);
    gtk_grid_set_column_spacing: fn(W, c_uint);
    gtk_combo_box_text_new: fn() -> W;
    gtk_combo_box_text_append: fn(W, *const c_char, *const c_char);
    gtk_combo_box_text_remove_all: fn(W);
    gtk_combo_box_set_active_id: fn(W, *const c_char) -> c_int;
    gtk_combo_box_get_active_id: fn(W) -> *const c_char;
    gtk_combo_box_set_active: fn(W, c_int);
    gtk_spin_button_new_with_range: fn(f64, f64, f64) -> W;
    gtk_spin_button_set_value: fn(W, f64);
    gtk_spin_button_get_value_as_int: fn(W) -> c_int;
    gtk_check_button_new_with_mnemonic: fn(*const c_char) -> W;
    gtk_toggle_button_set_active: fn(W, c_int);
    gtk_toggle_button_get_active: fn(W) -> c_int;
    g_signal_connect_data: fn(W, *const c_char, *const c_void, *mut c_void, *const c_void, c_int) -> c_ulong;
    gtk_widget_list_mnemonic_labels: fn(W) -> *mut c_void;
    g_list_length: fn(*mut c_void) -> c_uint;
    g_list_free: fn(*mut c_void);
    gtk_notebook_set_current_page: fn(W, c_int);
    gtk_widget_grab_focus: fn(W);
    gtk_widget_child_focus: fn(W, c_int) -> c_int;
    gtk_window_get_focus: fn(W) -> W;
    gtk_window_present: fn(W);
    gtk_widget_is_ancestor: fn(W, W) -> c_int;
    gtk_events_pending: fn() -> c_int;
    gtk_main_iteration_do: fn(c_int) -> c_int;
    gtk_window_new: fn(c_int) -> W;
    gtk_container_add: fn(W, W);
    gtk_label_set_text: fn(W, *const c_char);
    gtk_label_set_xalign: fn(W, f32);
    gtk_window_set_keep_above: fn(W, c_int);
    gtk_window_set_accept_focus: fn(W, c_int);
    gtk_window_set_focus_on_map: fn(W, c_int);
    gtk_window_set_skip_taskbar_hint: fn(W, c_int);
    gtk_window_set_skip_pager_hint: fn(W, c_int);
    gtk_css_provider_new: fn() -> W;
    gtk_css_provider_load_from_data: fn(W, *const c_char, isize, *mut *mut c_void) -> c_int;
    gtk_style_context_add_provider_for_screen: fn(W, W, c_uint);
    gdk_screen_get_default: fn() -> W;
    g_timeout_add: fn(c_uint, *const c_void, *mut c_void) -> c_uint;
    gtk_main: fn();
    gtk_main_quit: fn();
    gtk_entry_new: fn() -> W;
    gtk_entry_set_text: fn(W, *const c_char);
    gtk_entry_get_text: fn(W) -> *const c_char;
    gtk_button_new_with_mnemonic: fn(*const c_char) -> W;
    gtk_label_get_mnemonic_keyval: fn(W) -> c_uint;
    g_list_nth_data: fn(*mut c_void, c_uint) -> W;
    gtk_notebook_get_nth_page: fn(W, c_int) -> W;
    gtk_notebook_get_tab_label: fn(W, W) -> W;
    gtk_dialog_get_widget_for_response: fn(W, c_int) -> W;
    gtk_bin_get_child: fn(W) -> W;
    gtk_widget_set_name: fn(W, *const c_char);
    gtk_progress_bar_new: fn() -> W;
    gtk_progress_bar_set_fraction: fn(W, f64);
    gtk_progress_bar_set_text: fn(W, *const c_char);
    gtk_progress_bar_set_show_text: fn(W, c_int);
}

const RESPONSE_OK: c_int = -5;
const RESPONSE_CANCEL: c_int = -6;
const RESPONSE_APPLY: c_int = -10;
const RESPONSE_TEST: c_int = 1;
const ALIGN_START: c_int = 1;

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

/// Alle Eingabefelder des Fensters.
struct Widgets {
    module: W,
    language: W,
    voice: W,
    rate: W,
    pitch: W,
    volume: W,
    punct: W,
    b_enabled: W,
    b_cursor: W,
    b_labels: W,
    key: W,
    alt_tab: W,
    echo: W,
    theme: W,
    roles: W,
    player: W,
    titles: W,
    browse_open: W,
    follow_focus: W,
    upd_repo: W,
    upd_check: W,
    upd_now: W,
    wine: W,
    ui_lang: W,
    v_frame: W,
    v_color: W,
    v_width: W,
    v_large: W,
    v_size: W,
    v_colors: W,
    w_program: W,
    w_file: W,
    w_log: W,
    w_offer: W,
    w_install: W,
    vc_engine: W,
    vc_lang: W,
    vc_vosk: W,
    vc_wprog: W,
    vc_wmodel: W,
    vc_silence: W,
    vc_max: W,
    vc_install: W,
}

struct App {
    gtk: &'static Gtk,
    w: Widgets,
    speech: Option<SsipSpeech>,
    voices: HashMap<String, Vec<Voice>>,
    /// Während des Aufbaus keine Änderungs-Rückrufe auswerten.
    loading: bool,
    /// Die Register (für den Selbsttest der Tab-Reihenfolge).
    notebook: W,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

// ───────────────────────── Bausteine ─────────────────────────

impl App {
    fn combo(&self, items: &[(&str, &str)], active: &str) -> W {
        let g = self.gtk;
        // SAFETY: GTK ist initialisiert, alle Zeiger stammen von GTK.
        unsafe {
            let cb = (g.gtk_combo_box_text_new)();
            for (id, text) in items {
                (g.gtk_combo_box_text_append)(cb, c(id).as_ptr(), c(text).as_ptr());
            }
            if (g.gtk_combo_box_set_active_id)(cb, c(active).as_ptr()) == 0 {
                (g.gtk_combo_box_set_active)(cb, 0);
            }
            cb
        }
    }

    fn spin_range(&self, lo: i32, hi: i32, step: i32, value: i32) -> W {
        let g = self.gtk;
        unsafe {
            let s = (g.gtk_spin_button_new_with_range)(lo as f64, hi as f64, step as f64);
            (g.gtk_spin_button_set_value)(s, value as f64);
            s
        }
    }

    fn spin(&self, value: i32) -> W {
        let g = self.gtk;
        unsafe {
            let s = (g.gtk_spin_button_new_with_range)(-100.0, 100.0, 5.0);
            (g.gtk_spin_button_set_value)(s, value as f64);
            s
        }
    }

    fn check(&self, label: &str, on: bool) -> W {
        let g = self.gtk;
        unsafe {
            let b = (g.gtk_check_button_new_with_mnemonic)(c(label).as_ptr());
            (g.gtk_toggle_button_set_active)(b, on as c_int);
            b
        }
    }

    fn id(&self, combo: W) -> String {
        // SAFETY: GTK gibt NULL oder eine eigene, gültige Zeichenkette zurück.
        unsafe {
            let p = (self.gtk.gtk_combo_box_get_active_id)(combo);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    fn text(&self, entry: W) -> String {
        // SAFETY: GTK gibt eine eigene, gültige Zeichenkette zurück.
        unsafe {
            let p = (self.gtk.gtk_entry_get_text)(entry);
            if p.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(p)
                    .to_string_lossy()
                    .trim()
                    .to_string()
            }
        }
    }

    fn entry(&self, value: &str) -> W {
        unsafe {
            let e = (self.gtk.gtk_entry_new)();
            (self.gtk.gtk_entry_set_text)(e, c(value).as_ptr());
            e
        }
    }

    fn on(&self, toggle: W) -> bool {
        unsafe { (self.gtk.gtk_toggle_button_get_active)(toggle) != 0 }
    }

    fn int(&self, spin: W) -> i32 {
        unsafe { (self.gtk.gtk_spin_button_get_value_as_int)(spin) }
    }

    /// Stimmen eines Moduls (zwischengespeichert).
    fn voices_of(&mut self, module: &str) -> Vec<Voice> {
        if let Some(v) = self.voices.get(module) {
            return v.clone();
        }
        let v = self
            .speech
            .as_mut()
            .and_then(|s| s.voices(module).ok())
            .unwrap_or_default();
        self.voices.insert(module.to_string(), v.clone());
        v
    }

    /// Sprachen der Stimmen des gewählten Moduls neu füllen.
    fn refill_languages(&mut self, keep: &str) {
        let module = self.id(self.w.module);
        let mut langs: Vec<String> = self
            .voices_of(&module)
            .into_iter()
            .map(|v| v.language)
            .filter(|l| !l.is_empty())
            .collect();
        langs.sort();
        langs.dedup();
        if !keep.is_empty() && !langs.iter().any(|l| l == keep) {
            langs.insert(0, keep.to_string());
        }
        let g = self.gtk;
        unsafe {
            (g.gtk_combo_box_text_remove_all)(self.w.language);
            (g.gtk_combo_box_text_append)(
                self.w.language,
                c("").as_ptr(),
                c(tr("Wie das System", "Same as the system")).as_ptr(),
            );
            for l in &langs {
                (g.gtk_combo_box_text_append)(
                    self.w.language,
                    c(l).as_ptr(),
                    c(&language_label(l)).as_ptr(),
                );
            }
            if (g.gtk_combo_box_set_active_id)(self.w.language, c(keep).as_ptr()) == 0 {
                (g.gtk_combo_box_set_active)(self.w.language, 0);
            }
        }
    }

    /// Stimmen passend zu Modul und Sprache neu füllen.
    fn refill_voices(&mut self, keep: &str) {
        let module = self.id(self.w.module);
        let lang = self.id(self.w.language).to_lowercase();
        let base = lang.split(['-', '_']).next().unwrap_or("").to_string();
        let voices: Vec<Voice> = self
            .voices_of(&module)
            .into_iter()
            .filter(|v| {
                let vl = v.language.to_lowercase();
                base.is_empty() || vl == lang || vl.split(['-', '_']).next() == Some(base.as_str())
            })
            .take(300)
            .collect();
        let g = self.gtk;
        unsafe {
            (g.gtk_combo_box_text_remove_all)(self.w.voice);
            (g.gtk_combo_box_text_append)(
                self.w.voice,
                c("").as_ptr(),
                c(tr("Standard", "Default")).as_ptr(),
            );
            let mut found = keep.is_empty();
            for v in &voices {
                found |= v.name == keep;
                let mut text = v.name.clone();
                if !v.language.is_empty() {
                    text.push_str(&format!(" ({})", v.language));
                }
                (g.gtk_combo_box_text_append)(self.w.voice, c(&v.name).as_ptr(), c(&text).as_ptr());
            }
            if !found {
                (g.gtk_combo_box_text_append)(self.w.voice, c(keep).as_ptr(), c(keep).as_ptr());
            }
            if (g.gtk_combo_box_set_active_id)(self.w.voice, c(keep).as_ptr()) == 0 {
                (g.gtk_combo_box_set_active)(self.w.voice, 0);
            }
        }
    }

    /// Werte aus dem Fenster einsammeln.
    fn collect(&self) -> Settings {
        let mut s = Settings::default();
        s.speech.module = self.id(self.w.module);
        s.speech.language = self.id(self.w.language);
        s.speech.voice = self.id(self.w.voice);
        s.speech.rate = self.int(self.w.rate);
        s.speech.pitch = self.int(self.w.pitch);
        s.speech.volume = self.int(self.w.volume);
        s.speech.punctuation = match self.id(self.w.punct).as_str() {
            "keine" => Punctuation::None,
            "alle" => Punctuation::All,
            _ => Punctuation::Some,
        };
        s.braille.enabled = self.on(self.w.b_enabled);
        s.braille.cursor = self.on(self.w.b_cursor);
        s.braille.labels = self.on(self.w.b_labels);
        s.keyboard.janus_key = match self.id(self.w.key).as_str() {
            "feststell" => JanusKey::CapsLock,
            "einfuegen" => JanusKey::Insert,
            _ => JanusKey::Both,
        };
        s.keyboard.alt_tab = self.on(self.w.alt_tab);
        s.keyboard.echo = match self.id(self.w.echo).as_str() {
            "nichts" => Echo::Off,
            "woerter" => Echo::Words,
            "beides" => Echo::Both,
            _ => Echo::Chars,
        };
        s.sound.theme = self.id(self.w.theme);
        s.sound.roles = match self.id(self.w.roles).as_str() {
            "aus" => RoleSounds::Off,
            "statt" => RoleSounds::Instead,
            _ => RoleSounds::Additional,
        };
        s.sound.player = self.id(self.w.player);
        s.general.window_titles = self.on(self.w.titles);
        s.general.wine_bridge = self.on(self.w.wine);
        s.general.browse_on_open = self.on(self.w.browse_open);
        s.general.focus_follows_browse = self.on(self.w.follow_focus);
        s.update.repository = janus_core::settings::parse_repository(&self.text(self.w.upd_repo));
        s.update.check_on_start = self.on(self.w.upd_check);
        s.general.language = match self.id(self.w.ui_lang).as_str() {
            "deutsch" => UiLanguage::German,
            "englisch" => UiLanguage::English,
            _ => UiLanguage::Auto,
        };
        s.wine.program = self.text(self.w.w_program);
        s.wine.bridge_file = self.text(self.w.w_file);
        s.wine.log = self.on(self.w.w_log);
        s.wine.offer_install = self.on(self.w.w_offer);
        s.voice.engine = match self.id(self.w.vc_engine).as_str() {
            "whisper" => VoiceEngine::Whisper,
            _ => VoiceEngine::Vosk,
        };
        s.voice.language = match self.id(self.w.vc_lang).as_str() {
            "auto" => String::new(),
            other => other.to_string(),
        };
        s.voice.vosk_model = self.text(self.w.vc_vosk);
        s.voice.whisper_program = self.text(self.w.vc_wprog);
        s.voice.whisper_model = self.text(self.w.vc_wmodel);
        s.voice.stop_on_silence = self.on(self.w.vc_silence);
        s.voice.max_seconds = self.int(self.w.vc_max).clamp(5, 120) as u32;
        s.vision.focus_frame = self.on(self.w.v_frame);
        s.vision.frame_color = self.id(self.w.v_color);
        s.vision.frame_width = self.int(self.w.v_width);
        s.vision.large_print = self.on(self.w.v_large);
        s.vision.font_size = self.int(self.w.v_size);
        s.vision.colors = match self.id(self.w.v_colors).as_str() {
            "weiss" => PrintColors::WhiteOnBlack,
            "schwarz" => PrintColors::BlackOnWhite,
            _ => PrintColors::YellowOnBlack,
        };
        s
    }

    /// Einen Satz mit den eingestellten Werten sprechen und den Startton mit
    /// dem gewählten Abspielprogramm spielen.
    fn test_speech(&mut self) {
        let s = self.collect();
        if !s.sound.theme.trim().is_empty() {
            if let Ok(theme) = janus_sound::Theme::find(&s.sound.theme) {
                let sounds = janus_sound::Sounds::with_player(theme, &s.sound.player);
                let _ = sounds.play("start");
            }
        }
        if self.speech.is_none() {
            self.speech = SsipSpeech::connect_default().ok();
        }
        if let Some(sp) = self.speech.as_mut() {
            let _ = sp.apply_settings(&s.speech);
            use janus_core::platform::SpeechOutput;
            let _ = sp.speak(
                tr(
                    "Hallo, so klingt Janus mit diesen Einstellungen.",
                    "Hello, this is how Janus sounds with these settings.",
                ),
                true,
            );
        }
    }
}

fn language_label(code: &str) -> String {
    let base = code.split(['-', '_']).next().unwrap_or(code).to_lowercase();
    let names: &[(&str, &str, &str)] = &[
        ("de", "Deutsch", "German"),
        ("en", "Englisch", "English"),
        ("fr", "Französisch", "French"),
        ("es", "Spanisch", "Spanish"),
        ("it", "Italienisch", "Italian"),
        ("nl", "Niederländisch", "Dutch"),
        ("pl", "Polnisch", "Polish"),
        ("cs", "Tschechisch", "Czech"),
        ("ru", "Russisch", "Russian"),
        ("tr", "Türkisch", "Turkish"),
        ("pt", "Portugiesisch", "Portuguese"),
        ("sv", "Schwedisch", "Swedish"),
        ("da", "Dänisch", "Danish"),
        ("nb", "Norwegisch", "Norwegian"),
        ("no", "Norwegisch", "Norwegian"),
        ("fi", "Finnisch", "Finnish"),
        ("hu", "Ungarisch", "Hungarian"),
        ("el", "Griechisch", "Greek"),
        ("uk", "Ukrainisch", "Ukrainian"),
        ("zh", "Chinesisch", "Chinese"),
        ("ja", "Japanisch", "Japanese"),
        ("ar", "Arabisch", "Arabic"),
    ];
    match names.iter().find(|(c, _, _)| *c == base) {
        Some((_, de, en)) => format!("{} ({code})", tr(de, en)),
        None => code.to_string(),
    }
}

extern "C" fn on_module_changed(_w: W, _d: *mut c_void) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            if !app.loading {
                let lang = app.id(app.w.language);
                app.refill_languages(&lang);
                app.refill_voices("");
            }
        }
    });
}

extern "C" fn on_language_changed(_w: W, _d: *mut c_void) {
    APP.with(|a| {
        if let Some(app) = a.borrow_mut().as_mut() {
            if !app.loading {
                app.refill_voices("");
            }
        }
    });
}

// ───────────────────────── Aufbau ─────────────────────────

/// Eine Registerseite: Raster mit Beschriftung links, Feld rechts.
struct Page {
    grid: W,
    row: c_int,
}

// ───────────────────────── Wine-Brücke ─────────────────────────

/// Wo die Wine-Brücke liegt und ob Wine da ist – als Satz für das Register.
fn wine_status() -> String {
    let own = Settings::load().wine.bridge_file;
    let found = [
        own.as_str(),
        "/usr/local/lib/janus/janus-wine-bridge.exe",
        "/usr/lib/janus/janus-wine-bridge.exe",
    ]
    .into_iter()
    .find(|p| !p.is_empty() && std::path::Path::new(p).is_file());
    let bridge = match found {
        Some(p) => format!(
            "{} {p}.",
            tr("Wine-Brücke installiert:", "Wine bridge installed:")
        ),
        None => tr(
            "Die Wine-Brücke ist nicht installiert.",
            "The Wine bridge is not installed.",
        )
        .to_string(),
    };
    let wine = if in_path("wine") {
        tr("Wine ist installiert.", "Wine is installed.")
    } else {
        tr(
            "Wine ist nicht installiert (Paket wine).",
            "Wine is not installed (package wine).",
        )
    };
    format!("{bridge} {wine}")
}

fn in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// Das Skript install-wine-bridge.sh neben diesem Programm: Paket
/// (/usr/share/janus), .run (/usr/local/share/janus) oder Projektordner.
fn install_script(name: &str) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    let mut candidates = vec![bin.join("../share/janus/scripts").join(name)];
    // target/release/janus-settings → Projektordner/scripts
    if let Some(project) = bin.parent().and_then(|t| t.parent()) {
        candidates.push(project.join("scripts").join(name));
    }
    candidates.push(std::path::Path::new("/usr/share/janus/scripts").join(name));
    candidates.push(std::path::Path::new("/usr/local/share/janus/scripts").join(name));
    candidates.into_iter().find(|p| p.is_file())
}

/// Öffnet ein Terminal mit dem Installationsskript der Wine-Brücke. Ein
/// Terminal, weil das Skript nach dem Passwort und dem Quellcode fragt.
fn open_install_terminal(name: &str) -> Result<(), String> {
    open_install_terminal_with(name, &[])
}

/// Wie [`open_install_terminal`], mit Schaltern für das Skript.
fn open_install_terminal_with(name: &str, args: &[&str]) -> Result<(), String> {
    let script = install_script(name).ok_or_else(|| {
        format!(
            "{} {name}",
            tr("Skript nicht gefunden:", "Script not found:")
        )
    })?;
    let close = tr(
        "Eingabetaste schließt dieses Fenster.",
        "Press Enter to close this window.",
    );
    let line = format!(
        "bash '{}' {}; echo; read -r -p '{}' _",
        script.display().to_string().replace('\'', ""),
        args.iter()
            .filter(|a| a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
        close.replace('\'', "")
    );
    open_terminal(&line).map_err(|e| e + " " + &script.display().to_string())
}

/// Einen Befehl in einem neuen Terminal ausführen (für Passwortfragen).
fn open_terminal(line: &str) -> Result<(), String> {
    // (Programm, Schalter vor dem Befehl)
    let terminals: [(&str, &[&str]); 6] = [
        ("mate-terminal", &["--"]),
        ("gnome-terminal", &["--"]),
        ("xfce4-terminal", &["-x"]),
        ("konsole", &["-e"]),
        ("x-terminal-emulator", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for (term, flags) in terminals {
        if !in_path(term) {
            continue;
        }
        let ok = std::process::Command::new(term)
            .args(flags)
            .args(["bash", "-c", line])
            .spawn()
            .is_ok();
        if ok {
            return Ok(());
        }
    }
    Err(tr(
        "Kein Terminal gefunden. Bitte im Terminal starten:",
        "No terminal found. Please run in a terminal:",
    )
    .to_string())
}

extern "C" fn on_update_now(_w: W, _d: *mut c_void) {
    let janus = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("janus")))
        .filter(|p| p.is_file())
        .map_or_else(|| "janus".to_string(), |p| p.display().to_string());
    if let Err(e) = open_terminal(&format!("'{}' --update --wait", janus.replace('\'', ""))) {
        eprintln!("{e} janus --update");
    }
}

extern "C" fn on_install_bridge(_w: W, _d: *mut c_void) {
    if let Err(e) = open_install_terminal("install-wine-bridge.sh") {
        eprintln!("{e}");
    }
}

/// Antworten der Frage nach der Wine-Brücke.
const OFFER_INSTALL: c_int = 1;
const OFFER_LATER: c_int = 2;
const OFFER_NEVER: c_int = 3;

/// Fragt, ob die fehlende Wine-Brücke jetzt installiert werden soll
/// (`janus-settings --offer-bridge`, von Janus geöffnet, sobald ein
/// Windows-Programm ohne Brücke vorne ist). Mit `--self-test` wird die
/// Frage nur aufgebaut und geprüft, nicht gezeigt.
fn offer_bridge(gtk: &Gtk, test: bool, given: Option<c_int>) -> i32 {
    let g = gtk;
    let buttons = [
        (tr("_Jetzt installieren", "_Install now"), OFFER_INSTALL),
        (tr("_Später", "_Later"), OFFER_LATER),
        (tr("_Nicht mehr fragen", "_Don't ask again"), OFFER_NEVER),
    ];
    if test {
        // Jede Schaltfläche mit eigenem Buchstaben.
        let mut keys: Vec<char> = buttons
            .iter()
            .filter_map(|(l, _)| l.split('_').nth(1)?.chars().next())
            .map(|c| c.to_lowercase().next().unwrap_or(c))
            .collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() != n {
            janus_core::eprintln_tr!(
                "FEHLER: doppelte Buchstaben in der Frage nach der Wine-Brücke",
                "ERROR: duplicate letters in the Wine bridge question"
            );
            return 1;
        }
    }
    // SAFETY: GTK ist initialisiert; alle Widgets frisch angelegt.
    let answer = unsafe {
        let d = (g.gtk_dialog_new)();
        (g.gtk_window_set_title)(
            d,
            c(tr("Janus: Wine-Brücke fehlt", "Janus: Wine bridge missing")).as_ptr(),
        );
        let area = (g.gtk_dialog_get_content_area)(d);
        (g.gtk_container_set_border_width)(area, 12);
        let text = tr(
            "Du hast ein Windows-Programm geöffnet. Damit Janus es vorlesen kann, braucht es die Wine-Brücke, und die ist noch nicht installiert.\n\n\
             Jetzt installieren? Ein Terminal öffnet sich und holt die fertige Brücke passend zu deiner Janus-Version (aus dem Download-Ordner oder von GitHub, mit Prüfsumme). Gibt es keine, baut es die Brücke aus dem Quellcode; das dauert einige Minuten. Dabei fragt es nach deinem Passwort. \
             Danach wechselst du einfach wieder in das Windows-Programm, Janus startet die Brücke dann von selbst.",
            "You opened a Windows program. For Janus to read it, it needs the Wine bridge, and that is not installed yet.\n\n\
             Install it now? A terminal opens and fetches the ready bridge for your Janus version (from the Downloads folder or from GitHub, with checksum). If there is none, it builds the bridge from the source code; that takes a few minutes. It asks for your password. \
             Afterwards just switch back to the Windows program, Janus then starts the bridge by itself.",
        );
        let label = (g.gtk_label_new)(c(text).as_ptr());
        (g.gtk_label_set_line_wrap)(label, 1);
        (g.gtk_box_pack_start)(area, label, 1, 1, 6);
        for (l, id) in buttons {
            (g.gtk_dialog_add_button)(d, c(l).as_ptr(), id);
        }
        (g.gtk_dialog_set_default_response)(d, OFFER_INSTALL);
        (g.gtk_window_set_default_size)(d, 480, -1);
        let answer = if let Some(a) = given {
            a
        } else if test {
            OFFER_LATER
        } else {
            (g.gtk_widget_show_all)(d);
            (g.gtk_window_present)(d);
            (g.gtk_dialog_run)(d)
        };
        (g.gtk_widget_destroy)(d);
        answer
    };
    match answer {
        OFFER_INSTALL => match open_install_terminal("install-wine-bridge.sh") {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        OFFER_NEVER => {
            let mut s = Settings::load();
            s.wine.offer_install = false;
            match s.save() {
                Ok(_) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
        _ => 0,
    }
}

extern "C" fn on_install_voice(_w: W, _d: *mut c_void) {
    // Die Einrichtung als eigenes Fenster (wie aus Janus mit Janus+V).
    match std::env::current_exe() {
        Ok(exe) => {
            if let Err(e) = std::process::Command::new(exe)
                .arg("--setup-voice")
                .stdin(std::process::Stdio::null())
                .spawn()
            {
                eprintln!("{e}");
            }
        }
        Err(e) => eprintln!("{e}"),
    }
}

const SETUP_WHISPER: c_int = 11;
const SETUP_VOSK: c_int = 12;
const SETUP_BOTH: c_int = 13;
const SETUP_CANCEL: c_int = 14;

/// Spracheingabe einrichten (`janus-settings --setup-voice`): von Janus
/// geöffnet, wenn Janus+V noch keine Erkennung findet, aus dem Register
/// Spracheingabe oder aus dem Startmenü. Fragt Whisper, Vosk oder beides
/// (und größere Modelle), stellt die Erkennung ein und öffnet ein Terminal
/// mit install-voice.sh.
fn setup_voice(gtk: &Gtk, test: bool, given: Option<c_int>, large_given: bool) -> i32 {
    let g = gtk;
    let buttons = [
        (tr("_Whisper einrichten", "Set up _Whisper"), SETUP_WHISPER),
        (tr("_Vosk einrichten", "Set up _Vosk"), SETUP_VOSK),
        (tr("_Beides", "_Both"), SETUP_BOTH),
        (tr("Abbre_chen", "_Cancel"), SETUP_CANCEL),
    ];
    let large_label = tr(
        "Größere, genauere Mode_lle (Whisper etwa 1,6 GB, Vosk etwa 1,9 GB)",
        "_Larger, more accurate models (Whisper about 1.6 GB, Vosk about 1.9 GB)",
    );
    if test {
        let mut keys: Vec<char> = buttons
            .iter()
            .map(|(l, _)| *l)
            .chain([large_label])
            .filter_map(|l| l.split('_').nth(1)?.chars().next())
            .map(|c| c.to_lowercase().next().unwrap_or(c))
            .collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() != n {
            janus_core::eprintln_tr!(
                "FEHLER: doppelte Buchstaben in der Einrichtung der Spracheingabe",
                "ERROR: duplicate letters in the voice input setup"
            );
            return 1;
        }
    }
    let status = voice_status();
    // SAFETY: GTK ist initialisiert; alle Widgets frisch angelegt.
    let (answer, large) = unsafe {
        let d = (g.gtk_dialog_new)();
        (g.gtk_window_set_title)(
            d,
            c(tr(
                "Janus: Spracheingabe einrichten",
                "Janus: set up voice input",
            ))
            .as_ptr(),
        );
        let area = (g.gtk_dialog_get_content_area)(d);
        (g.gtk_container_set_border_width)(area, 12);
        let text = format!(
            "{}\n\n{status}",
            tr(
                "Mit der Spracheingabe sprichst du Befehle (Janus+V) oder diktierst Text (Janus+Umschalt+V). Erkannt wird ohne Internet auf diesem Rechner.\n\n\
                 Whisper erkennt genauer, braucht etwa 500 MB und wird einmal gebaut; das dauert einige Minuten. Vosk ist schnell und klein, etwa 60 MB, erkennt aber ungenauer.\n\n\
                 Ein Terminal öffnet sich, lädt alles herunter und fragt bei Bedarf nach deinem Passwort. Danach einfach Janus+V drücken; Janus muss nicht neu starten.",
                "With voice input you speak commands (Janus+V) or dictate text (Janus+Shift+V). Recognition works offline on this computer.\n\n\
                 Whisper is more accurate, needs about 500 MB and is built once; that takes a few minutes. Vosk is fast and small, about 60 MB, but less accurate.\n\n\
                 A terminal opens, downloads everything and asks for your password if needed. Afterwards just press Janus+V; Janus does not need to restart.",
            )
        );
        let label = (g.gtk_label_new)(c(&text).as_ptr());
        (g.gtk_label_set_line_wrap)(label, 1);
        (g.gtk_box_pack_start)(area, label, 1, 1, 6);
        let check = (g.gtk_check_button_new_with_mnemonic)(c(large_label).as_ptr());
        (g.gtk_toggle_button_set_active)(check, large_given as c_int);
        (g.gtk_box_pack_start)(area, check, 0, 0, 6);
        for (l, id) in buttons {
            (g.gtk_dialog_add_button)(d, c(l).as_ptr(), id);
        }
        (g.gtk_dialog_set_default_response)(d, SETUP_WHISPER);
        (g.gtk_window_set_default_size)(d, 520, -1);
        let answer = if let Some(a) = given {
            a
        } else if test {
            SETUP_CANCEL
        } else {
            (g.gtk_widget_show_all)(d);
            (g.gtk_window_present)(d);
            (g.gtk_dialog_run)(d)
        };
        let large = (g.gtk_toggle_button_get_active)(check) != 0;
        (g.gtk_widget_destroy)(d);
        (answer, large)
    };
    let (which, engine) = match answer {
        SETUP_WHISPER => ("--whisper", janus_core::settings::VoiceEngine::Whisper),
        SETUP_VOSK => ("--vosk", janus_core::settings::VoiceEngine::Vosk),
        SETUP_BOTH => ("--both", janus_core::settings::VoiceEngine::Whisper),
        _ => return 0,
    };
    // Die gewählte Erkennung gleich einstellen.
    let mut s = Settings::load();
    s.voice.engine = engine;
    if let Err(e) = s.save() {
        eprintln!("{e}");
    }
    let lang = if janus_core::i18n::language() == janus_core::i18n::Lang::De {
        "de"
    } else {
        "en"
    };
    let mut args = vec![which, "-y", "-l", lang];
    if large {
        args.push("--large");
    }
    if test {
        println!("install-voice.sh {}", args.join(" "));
        return 0;
    }
    match open_install_terminal_with("install-voice.sh", &args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Was die Spracheingabe findet – fragt das Programm janus selbst
/// (`janus --voice-status`), damit beide dieselben Orte durchsuchen.
fn voice_status() -> String {
    let exe = std::env::current_exe().ok();
    let sibling = exe
        .as_ref()
        .and_then(|e| e.parent().map(|d| d.join("janus")))
        .filter(|p| p.is_file());
    let prog = sibling.unwrap_or_else(|| "janus".into());
    match std::process::Command::new(prog)
        .arg("--voice-status")
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => tr(
            "Stand der Spracheingabe unbekannt (janus nicht gefunden).",
            "Voice input status unknown (janus not found).",
        )
        .to_string(),
    }
}

fn page(g: &Gtk) -> Page {
    unsafe {
        let grid = (g.gtk_grid_new)();
        (g.gtk_grid_set_row_spacing)(grid, 8);
        (g.gtk_grid_set_column_spacing)(grid, 12);
        (g.gtk_container_set_border_width)(grid, 12);
        Page { grid, row: 0 }
    }
}

/// Zeile mit Beschriftung (Tastenkürzel mit `_`), die zum Feld gehört –
/// so liest der Screenreader die Beschriftung beim Feld vor.
fn row(g: &Gtk, p: &mut Page, label: &str, field: W) {
    unsafe {
        let l = (g.gtk_label_new_with_mnemonic)(c(label).as_ptr());
        (g.gtk_label_set_mnemonic_widget)(l, field);
        (g.gtk_widget_set_halign)(l, ALIGN_START);
        (g.gtk_widget_set_hexpand)(field, 1);
        (g.gtk_grid_attach)(p.grid, l, 0, p.row, 1, 1);
        (g.gtk_grid_attach)(p.grid, field, 1, p.row, 1, 1);
    }
    p.row += 1;
}

fn wide(g: &Gtk, p: &mut Page, w: W) {
    unsafe { (g.gtk_grid_attach)(p.grid, w, 0, p.row, 2, 1) };
    p.row += 1;
}

fn note(g: &Gtk, p: &mut Page, text: &str) {
    unsafe {
        let l = (g.gtk_label_new)(c(text).as_ptr());
        (g.gtk_label_set_line_wrap)(l, 1);
        (g.gtk_widget_set_halign)(l, ALIGN_START);
        (g.gtk_grid_attach)(p.grid, l, 0, p.row, 2, 1);
    }
    p.row += 1;
}

fn build(gtk: &'static Gtk, s: &Settings) -> W {
    let g = gtk;
    let mut speech = SsipSpeech::connect_default().ok();
    let mut modules: Vec<String> = speech
        .as_mut()
        .and_then(|sp| sp.output_modules().ok())
        .unwrap_or_default();
    if !s.speech.module.is_empty() && !modules.contains(&s.speech.module) {
        modules.insert(0, s.speech.module.clone());
    }
    let themes: Vec<String> = janus_sound::list_themes()
        .into_iter()
        .map(|(n, _)| n)
        .collect();

    let blank = std::ptr::null_mut();
    let mut app = App {
        gtk,
        w: Widgets {
            module: blank,
            language: blank,
            voice: blank,
            rate: blank,
            pitch: blank,
            volume: blank,
            punct: blank,
            b_enabled: blank,
            b_cursor: blank,
            b_labels: blank,
            key: blank,
            alt_tab: blank,
            echo: blank,
            theme: blank,
            roles: blank,
            player: blank,
            titles: blank,
            browse_open: blank,
            follow_focus: blank,
            upd_repo: blank,
            upd_check: blank,
            upd_now: blank,
            wine: blank,
            ui_lang: blank,
            v_frame: blank,
            v_color: blank,
            v_width: blank,
            v_large: blank,
            v_size: blank,
            v_colors: blank,
            w_program: blank,
            w_file: blank,
            w_log: blank,
            w_offer: blank,
            w_install: blank,
            vc_engine: blank,
            vc_lang: blank,
            vc_vosk: blank,
            vc_wprog: blank,
            vc_wmodel: blank,
            vc_silence: blank,
            vc_max: blank,
            vc_install: blank,
        },
        speech,
        voices: HashMap::new(),
        loading: true,
        notebook: std::ptr::null_mut(),
    };

    let mut module_items: Vec<(String, String)> =
        vec![(String::new(), tr("Standard", "Default").into())];
    module_items.extend(modules.iter().map(|m| (m.clone(), m.clone())));
    let mi: Vec<(&str, &str)> = module_items
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    app.w.module = app.combo(&mi, &s.speech.module);
    app.w.language = app.combo(&[], "");
    app.w.voice = app.combo(&[], "");
    app.refill_languages(&s.speech.language);
    app.refill_voices(&s.speech.voice);
    app.w.rate = app.spin(s.speech.rate);
    app.w.pitch = app.spin(s.speech.pitch);
    app.w.volume = app.spin(s.speech.volume);
    let punct = match s.speech.punctuation {
        Punctuation::None => "keine",
        Punctuation::Some => "einige",
        Punctuation::All => "alle",
    };
    app.w.punct = app.combo(
        &[
            ("keine", tr("Keine", "None")),
            ("einige", tr("Einige", "Some")),
            ("alle", tr("Alle", "All")),
        ],
        punct,
    );
    app.w.b_enabled = app.check(
        tr("Braillezeile _verwenden", "Use the braille _display"),
        s.braille.enabled,
    );
    app.w.b_cursor = app.check(
        tr(
            "Textcursor auf der _Zeile zeigen",
            "Show the te_xt cursor on the display",
        ),
        s.braille.cursor,
    );
    app.w.b_labels = app.check(
        tr(
            "Besc_hriftung vor dem Text von Eingabefeldern",
            "Show _labels before the text of edit fields",
        ),
        s.braille.labels,
    );
    let key = match s.keyboard.janus_key {
        JanusKey::CapsLock => "feststell",
        JanusKey::Insert => "einfuegen",
        JanusKey::Both => "beide",
    };
    app.w.key = app.combo(
        &[
            (
                "beide",
                tr("Feststelltaste und Einfügen", "Caps Lock and Insert"),
            ),
            ("feststell", tr("Nur Feststelltaste", "Caps Lock only")),
            ("einfuegen", tr("Nur Einfügen", "Insert only")),
        ],
        key,
    );
    app.w.alt_tab = app.check(
        tr(
            "Eigenes Alt+Tab mit Ansage der _Fenster",
            "Own Alt+Tab with win_dow announcements",
        ),
        s.keyboard.alt_tab,
    );
    let echo = match s.keyboard.echo {
        Echo::Off => "nichts",
        Echo::Chars => "zeichen",
        Echo::Words => "woerter",
        Echo::Both => "beides",
    };
    app.w.echo = app.combo(
        &[
            ("zeichen", tr("Zeichen", "Characters")),
            ("woerter", tr("Wörter", "Words")),
            ("beides", tr("Zeichen und Wörter", "Characters and words")),
            ("nichts", tr("Aus", "Off")),
        ],
        echo,
    );
    let mut theme_items: Vec<(String, String)> =
        vec![(String::new(), tr("Keine Klänge", "No sounds").into())];
    theme_items.extend(themes.iter().map(|t| (t.clone(), t.clone())));
    if !s.sound.theme.is_empty() && !themes.contains(&s.sound.theme) {
        theme_items.push((s.sound.theme.clone(), s.sound.theme.clone()));
    }
    let ti: Vec<(&str, &str)> = theme_items
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    app.w.theme = app.combo(&ti, &s.sound.theme);
    let roles = match s.sound.roles {
        RoleSounds::Off => "aus",
        RoleSounds::Additional => "zusaetzlich",
        RoleSounds::Instead => "statt",
    };
    app.w.roles = app.combo(
        &[
            (
                "zusaetzlich",
                tr("Zusätzlich zum Rollennamen", "In addition to the role name"),
            ),
            (
                "statt",
                tr("Statt des Rollennamens", "Instead of the role name"),
            ),
            ("aus", tr("Aus", "Off")),
        ],
        roles,
    );
    let installed = |name: &str| {
        if janus_sound::Backend::from_name(name).installed() {
            String::new()
        } else {
            tr(" (nicht installiert)", " (not installed)").to_string()
        }
    };
    let player_items: Vec<(String, String)> = vec![
        (
            "auto".into(),
            tr(
                "Automatisch (aplay, sonst pw-play, sonst paplay)",
                "Automatic (aplay, else pw-play, else paplay)",
            )
            .into(),
        ),
        (
            "aplay".into(),
            format!("aplay (ALSA){}", installed("aplay")),
        ),
        (
            "pw-play".into(),
            format!("pw-play (PipeWire){}", installed("pw-play")),
        ),
        (
            "paplay".into(),
            format!("paplay (PulseAudio){}", installed("paplay")),
        ),
    ];
    let pi: Vec<(&str, &str)> = player_items
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    app.w.player = app.combo(&pi, &s.sound.player);
    app.w.titles = app.check(
        tr(
            "_Fenstertitel ansagen, wenn ein Programm beim Wechsel nichts meldet",
            "Announce win_dow titles when a program reports nothing on switching",
        ),
        s.general.window_titles,
    );
    app.w.browse_open = app.check(
        tr(
            "Jedes Programm beim Öffnen gleich im _Lesemodus",
            "Start every program in b_rowse mode",
        ),
        s.general.browse_on_open,
    );
    app.w.follow_focus = app.check(
        tr(
            "Im Lesemodus folgt der S_ystemfokus dem Lesecursor",
            "In browse mode the s_ystem focus follows the browse cursor",
        ),
        s.general.focus_follows_browse,
    );
    app.w.upd_check = app.check(
        tr(
            "Beim Start nach neuen _Versionen sehen und sie ansagen",
            "C_heck for updates at start and announce them",
        ),
        s.update.check_on_start,
    );
    app.w.upd_repo = app.entry(&janus_core::settings::repository_text(
        &s.update.repository,
        janus_core::i18n::language() == janus_core::i18n::Lang::De,
    ));
    // SAFETY: GTK ist initialisiert.
    app.w.upd_now = unsafe {
        (gtk.gtk_button_new_with_mnemonic)(
            c(tr("_Jetzt aktualisieren …", "Update _now …")).as_ptr(),
        )
    };
    app.w.wine = app.check(
        tr(
            "Windows-Programme in Wine _lesen (Wine-Brücke, gilt nach einem Neustart von Janus)",
            "Read Windows programs in Wine (Wine b_ridge, after restarting Janus)",
        ),
        s.general.wine_bridge,
    );

    let ui = match s.general.language {
        UiLanguage::Auto => "auto",
        UiLanguage::German => "deutsch",
        UiLanguage::English => "englisch",
    };
    app.w.ui_lang = app.combo(
        &[
            ("auto", tr("Wie das System", "Same as the system")),
            ("deutsch", "Deutsch"),
            ("englisch", "English"),
        ],
        ui,
    );

    app.w.w_program = app.entry(&s.wine.program);
    app.w.w_file = app.entry(&s.wine.bridge_file);
    app.w.w_log = app.check(
        tr(
            "Protokoll der Brücke _schreiben (zur Fehlersuche)",
            "Write a bridge _log (for troubleshooting)",
        ),
        s.wine.log,
    );
    app.w.w_offer = app.check(
        tr(
            "Installation anbieten, wenn die Brück_e fehlt",
            "Offer to install when the bri_dge is missing",
        ),
        s.wine.offer_install,
    );
    // SAFETY: GTK ist initialisiert.
    app.w.w_install = unsafe {
        (gtk.gtk_button_new_with_mnemonic)(
            c(tr(
                "Wine-Brücke _installieren oder neu bauen …",
                "_Install or rebuild the Wine bridge …",
            ))
            .as_ptr(),
        )
    };

    let v = &s.vision;
    app.w.v_frame = app.check(
        tr("Fokusrahmen _zeigen", "Show _focus frame"),
        v.focus_frame,
    );
    let known_colors = ["orange", "gelb", "rot", "gruen", "blau", "pink", "weiss"];
    let mut color_items: Vec<(&str, &str)> = vec![
        ("orange", "Orange"),
        ("gelb", tr("Gelb", "Yellow")),
        ("rot", tr("Rot", "Red")),
        ("gruen", tr("Grün", "Green")),
        ("blau", tr("Blau", "Blue")),
        ("pink", "Pink"),
        ("weiss", tr("Weiß", "White")),
    ];
    let own = v.frame_color.trim().to_lowercase();
    if !own.is_empty() && !known_colors.contains(&own.as_str()) {
        color_items.push((own.as_str(), own.as_str())); // eigene Farbe (#rrggbb) behalten
    }
    app.w.v_color = app.combo(&color_items, &own);
    app.w.v_width = app.spin_range(2, 20, 1, v.frame_width);
    app.w.v_large = app.check(
        tr(
            "Groß_schrift-Fenster zeigen (alles Gesprochene groß und kontrastreich)",
            "Show large print wi_ndow (everything spoken, large and high contrast)",
        ),
        v.large_print,
    );
    app.w.v_size = app.spin_range(12, 120, 2, v.font_size);
    let colors = match v.colors {
        PrintColors::YellowOnBlack => "gelb",
        PrintColors::WhiteOnBlack => "weiss",
        PrintColors::BlackOnWhite => "schwarz",
    };
    app.w.v_colors = app.combo(
        &[
            ("gelb", tr("Gelb auf Schwarz", "Yellow on black")),
            ("weiss", tr("Weiß auf Schwarz", "White on black")),
            ("schwarz", tr("Schwarz auf Weiß", "Black on white")),
        ],
        colors,
    );

    let vc = &s.voice;
    app.w.vc_engine = app.combo(
        &[
            ("vosk", tr("Vosk (schnell)", "Vosk (fast)")),
            (
                "whisper",
                tr("Whisper (genauer)", "Whisper (more accurate)"),
            ),
        ],
        match vc.engine {
            VoiceEngine::Vosk => "vosk",
            VoiceEngine::Whisper => "whisper",
        },
    );
    let own_lang = vc.language.trim().to_lowercase();
    let mut lang_items: Vec<(&str, &str)> = vec![
        ("auto", tr("Wie Janus", "Same as Janus")),
        ("de", "Deutsch"),
        ("en", "English"),
    ];
    if !own_lang.is_empty() && own_lang != "de" && own_lang != "en" {
        lang_items.push((own_lang.as_str(), own_lang.as_str()));
    }
    app.w.vc_lang = app.combo(
        &lang_items,
        if own_lang.is_empty() {
            "auto"
        } else {
            own_lang.as_str()
        },
    );
    app.w.vc_vosk = app.entry(&vc.vosk_model);
    app.w.vc_wprog = app.entry(&vc.whisper_program);
    app.w.vc_wmodel = app.entry(&vc.whisper_model);
    app.w.vc_silence = app.check(
        tr(
            "Bei Sti_lle von selbst aufhören zuzuhören",
            "Stop listening by itself after a pause in speak_ing",
        ),
        vc.stop_on_silence,
    );
    app.w.vc_max = app.spin_range(5, 120, 5, vc.max_seconds as i32);
    // SAFETY: GTK ist initialisiert.
    app.w.vc_install = unsafe {
        (gtk.gtk_button_new_with_mnemonic)(
            c(tr(
                "Spracheingabe e_inrichten (Whisper oder Vosk) …",
                "S_et up voice input (Whisper or Vosk) …",
            ))
            .as_ptr(),
        )
    };

    // SAFETY: GTK initialisiert, alle Widgets frisch angelegt.
    let dialog = unsafe {
        let d = (g.gtk_dialog_new)();
        (g.gtk_window_set_title)(d, c(tr("Janus – Einstellungen", "Janus Settings")).as_ptr());
        (g.gtk_window_set_default_size)(d, 560, 420);
        (g.gtk_dialog_add_button)(d, c(tr("_Testen", "_Test")).as_ptr(), RESPONSE_TEST);
        (g.gtk_dialog_add_button)(d, c(tr("_Abbrechen", "_Cancel")).as_ptr(), RESPONSE_CANCEL);
        (g.gtk_dialog_add_button)(d, c(tr("Ü_bernehmen", "_Apply")).as_ptr(), RESPONSE_APPLY);
        (g.gtk_dialog_add_button)(d, c("_OK").as_ptr(), RESPONSE_OK);
        (g.gtk_dialog_set_default_response)(d, RESPONSE_OK);
        let content = (g.gtk_dialog_get_content_area)(d);
        let nb = (g.gtk_notebook_new)();
        app.notebook = nb;
        (g.gtk_box_pack_start)(content, nb, 1, 1, 0);

        let mut p = page(g);
        row(g, &mut p, tr("_Modul:", "_Module:"), app.w.module);
        row(g, &mut p, tr("_Sprache:", "_Language:"), app.w.language);
        row(
            g,
            &mut p,
            tr("St_imme:", "Synt_hesizer voice:"),
            app.w.voice,
        );
        row(g, &mut p, tr("T_empo:", "_Rate:"), app.w.rate);
        row(g, &mut p, tr("Ton_höhe:", "P_itch:"), app.w.pitch);
        row(g, &mut p, tr("_Lautstärke:", "Volum_e:"), app.w.volume);
        row(g, &mut p, tr("Satz_zeichen:", "Pu_nctuation:"), app.w.punct);
        if app.speech.is_none() {
            note(
                g,
                &mut p,
                tr(
                    "Speech Dispatcher ist nicht erreichbar, deshalb fehlen Module und Stimmen.",
                    "Speech Dispatcher is not reachable, so modules and voices are missing.",
                ),
            );
        }
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("S_prache", "S_peech")).as_ptr()),
        );

        let mut p = page(g);
        wide(g, &mut p, app.w.b_enabled);
        wide(g, &mut p, app.w.b_cursor);
        wide(g, &mut p, app.w.b_labels);
        note(
            g,
            &mut p,
            tr("Die Braillezeile selbst richtet BRLTTY ein. Ein- und Ausschalten gilt sofort.", "BRLTTY sets up the braille display itself. Turning it on or off applies immediately."),
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("B_raille", "_Braille")).as_ptr()),
        );

        let mut p = page(g);
        row(g, &mut p, tr("_Janus-Taste:", "_Janus key:"), app.w.key);
        wide(g, &mut p, app.w.alt_tab);
        row(g, &mut p, tr("Tastatur_echo:", "Typing _echo:"), app.w.echo);
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("Tastat_ur", "_Keyboard")).as_ptr()),
        );

        let mut p = page(g);
        row(g, &mut p, tr("Klangt_hema:", "Sound t_heme:"), app.w.theme);
        row(g, &mut p, tr("Ro_llentöne:", "_Role sounds:"), app.w.roles);
        row(
            g,
            &mut p,
            tr("Abspielprogra_mm:", "Playback progra_m:"),
            app.w.player,
        );
        note(
            g,
            &mut p,
            tr(
                "Ein anderes Klangthema oder Abspielprogramm gilt nach einem Neustart von Janus. „Testen“ spielt den Startton mit dem gewählten Programm. Geht ein Programm nicht, nimmt Janus von selbst das nächste.",
                "A different sound theme or playback program applies after restarting Janus. \"Test\" plays the start sound with the chosen program. If a program does not work, Janus takes the next one by itself.",
            ),
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("_Klang", "So_unds")).as_ptr()),
        );

        let mut p = page(g);
        wide(g, &mut p, app.w.titles);
        wide(g, &mut p, app.w.browse_open);
        wide(g, &mut p, app.w.follow_focus);
        wide(g, &mut p, app.w.upd_check);
        row(
            g,
            &mut p,
            tr(
                "Git_Hub-Repository für Aktualisierungen (besitzer/name; keins = nur Downloads):",
                "G_itHub repository for updates (owner/name; none = only Downloads):",
            ),
            app.w.upd_repo,
        );
        wide(g, &mut p, app.w.upd_now);
        (g.g_signal_connect_data)(
            app.w.upd_now,
            c("clicked").as_ptr(),
            on_update_now as *const c_void,
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
        );
        row(
            g,
            &mut p,
            tr("_Sprache von Janus:", "Janus _language:"),
            app.w.ui_lang,
        );
        note(
            g,
            &mut p,
            tr(
                "Janus spricht sofort in der neuen Sprache, dieses Fenster beim nächsten Öffnen.",
                "Janus speaks the new language right away, this window on its next opening.",
            ),
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("All_gemein", "_General")).as_ptr()),
        );

        let mut p = page(g);
        wide(g, &mut p, app.w.wine);
        note(g, &mut p, &wine_status());
        row(
            g,
            &mut p,
            tr(
                "Wine-Progra_mm (leer = automatisch):",
                "Wine progra_m (empty = automatic):",
            ),
            app.w.w_program,
        );
        row(
            g,
            &mut p,
            tr(
                "Eigene Brücken-_Datei (leer = installierte):",
                "Own bridge _file (empty = installed):",
            ),
            app.w.w_file,
        );
        wide(g, &mut p, app.w.w_log);
        wide(g, &mut p, app.w.w_offer);
        wide(g, &mut p, app.w.w_install);
        note(
            g,
            &mut p,
            tr(
                "Der Knopf öffnet ein Terminal und holt die fertige Brücke (Paket janus-wine-bridge oder aus dem GitHub-Release); gibt es keine, baut er sie aus dem Quellcode und installiert dafür rustup und mingw bei Bedarf. Janus findet die neue Brücke ohne Neustart.",
                "The button opens a terminal and fetches the ready bridge (package janus-wine-bridge or from the GitHub release); if there is none, it builds it from the source code and installs rustup and mingw if needed. Janus finds the new bridge without a restart.",
            ),
        );
        let clicked = c("clicked");
        (g.g_signal_connect_data)(
            app.w.w_install,
            clicked.as_ptr(),
            on_install_bridge as *const c_void,
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c("_Wine").as_ptr()),
        );

        let mut p = page(g);
        wide(g, &mut p, app.w.v_frame);
        row(
            g,
            &mut p,
            tr("Rahmen_farbe:", "Frame colo_r:"),
            app.w.v_color,
        );
        row(
            g,
            &mut p,
            tr("Rahmenbre_ite (Pixel):", "Frame wi_dth (pixels):"),
            app.w.v_width,
        );
        wide(g, &mut p, app.w.v_large);
        row(
            g,
            &mut p,
            tr("Schriftgr_öße (Punkt):", "Font si_ze (points):"),
            app.w.v_size,
        );
        row(g, &mut p, tr("Farb_en:", "Color sc_heme:"), app.w.v_colors);
        note(
            g,
            &mut p,
            tr(
                "Der Fokusrahmen geht unter X11 (zum Beispiel MATE, Cinnamon, Xfce), noch nicht unter Wayland.",
                "The focus frame works on X11 (for example MATE, Cinnamon, Xfce), not yet on Wayland.",
            ),
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("Sehe_n", "Vi_sion")).as_ptr()),
        );

        let mut p = page(g);
        note(
            g,
            &mut p,
            tr(
                "Janus plus V: Sprachbefehl, zum Beispiel „Wie spät ist es?“. Janus plus Umschalt plus V: diktieren. Janus plus Strg plus V: zwischen Vosk und Whisper wechseln.",
                "Janus plus V: voice command, for example \"What time is it?\". Janus plus Shift plus V: dictate. Janus plus Control plus V: switch between Vosk and Whisper.",
            ),
        );
        row(
            g,
            &mut p,
            tr("_Erkennung:", "Speech _recognition:"),
            app.w.vc_engine,
        );
        row(
            g,
            &mut p,
            tr("_Sprache der Erkennung:", "Recognition _language:"),
            app.w.vc_lang,
        );
        row(
            g,
            &mut p,
            tr(
                "Vosk-_Modell-Ordner (leer = suchen):",
                "Vosk _model folder (empty = search):",
            ),
            app.w.vc_vosk,
        );
        row(
            g,
            &mut p,
            tr(
                "W_hisper-Programm (leer = suchen):",
                "W_hisper program (empty = search):",
            ),
            app.w.vc_wprog,
        );
        row(
            g,
            &mut p,
            tr(
                "Whisper-Mo_dell-Datei (leer = suchen):",
                "Whisper mo_del file (empty = search):",
            ),
            app.w.vc_wmodel,
        );
        wide(g, &mut p, app.w.vc_silence);
        row(
            g,
            &mut p,
            tr(
                "_Zuhören höchstens (Sekunden):",
                "Ma_ximum listening time (seconds):",
            ),
            app.w.vc_max,
        );
        note(g, &mut p, &voice_status());
        wide(g, &mut p, app.w.vc_install);
        note(
            g,
            &mut p,
            tr(
                "Der Knopf fragt, ob Whisper, Vosk oder beides eingerichtet werden soll, und öffnet dann ein Terminal, das alles nach ~/.local/share/janus/voice lädt. Beides arbeitet ohne Internet auf diesem Rechner; nichts wird gespeichert. Dieselbe Frage kommt auch, wenn Janus+V noch keine Erkennung findet.",
                "The button asks whether to set up Whisper, Vosk or both, then opens a terminal that downloads everything to ~/.local/share/janus/voice. Both work offline on this computer; nothing is stored. The same question also comes when Janus+V finds no recognition yet.",
            ),
        );
        (g.g_signal_connect_data)(
            app.w.vc_install,
            clicked.as_ptr(),
            on_install_voice as *const c_void,
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
        );
        (g.gtk_notebook_append_page)(
            nb,
            p.grid,
            (g.gtk_label_new_with_mnemonic)(c(tr("Spra_cheingabe", "_Voice input")).as_ptr()),
        );

        let changed = c("changed");
        (g.g_signal_connect_data)(
            app.w.module,
            changed.as_ptr(),
            on_module_changed as *const c_void,
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
        );
        (g.g_signal_connect_data)(
            app.w.language,
            changed.as_ptr(),
            on_language_changed as *const c_void,
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
        );
        (g.gtk_widget_show_all)(d);
        d
    };
    app.loading = false;
    APP.with(|a| *a.borrow_mut() = Some(app));
    dialog
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(a.borrow_mut().as_mut().expect("Fenster ist aufgebaut")))
}

fn save(s: &Settings) -> bool {
    match s.save() {
        Ok(_) => true,
        Err(e) => {
            janus_core::eprintln_tr!(
                "Einstellungen konnten nicht gespeichert werden: {e}",
                "Settings could not be saved: {e}"
            );
            false
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Englische Optionen; die früheren deutschen gehen weiter.
    let selftest = args
        .iter()
        .any(|a| a == "--self-test" || a == "--selbsttest");
    let gtk: &'static Gtk = match Gtk::load() {
        Ok(g) => Box::leak(Box::new(g)),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    // SAFETY: GTK einmal im Hauptthread initialisieren.
    if unsafe { (gtk.gtk_init_check)(std::ptr::null_mut(), std::ptr::null_mut()) } == 0 {
        janus_core::eprintln_tr!(
            "GTK konnte nicht starten (kein Bildschirm? DISPLAY gesetzt?)",
            "GTK could not start (no screen? DISPLAY set?)"
        );
        std::process::exit(1);
    }
    if matches!(
        args.get(1).map(String::as_str),
        Some("--large-print" | "--grossschrift")
    ) {
        let size = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(36);
        let color = |i: usize, d: &'static str| {
            args.get(i)
                .filter(|v| {
                    v.len() == 7
                        && v.starts_with('#')
                        && v[1..].chars().all(|c| c.is_ascii_hexdigit())
                })
                .cloned()
                .unwrap_or_else(|| d.into())
        };
        janus_core::i18n::set_language(Settings::load().general.language.resolve());
        large_print_window(gtk, size, &color(3, "#ffff00"), &color(4, "#000000"));
        return;
    }
    if matches!(
        args.get(1).map(String::as_str),
        Some("--exercises" | "--uebungen")
    ) {
        janus_core::i18n::set_language(Settings::load().general.language.resolve());
        exercise_window(gtk, args.iter().any(|a| a == "--self-test"));
        return;
    }
    if args.iter().any(|a| a == "--offer-bridge") {
        janus_core::i18n::set_language(Settings::load().general.language.resolve());
        // Für Tests: --answer install|later|never statt der Frage.
        let answer = args
            .iter()
            .position(|a| a == "--answer")
            .and_then(|i| args.get(i + 1))
            .map(|a| match a.as_str() {
                "install" => OFFER_INSTALL,
                "never" => OFFER_NEVER,
                _ => OFFER_LATER,
            });
        std::process::exit(offer_bridge(gtk, selftest, answer));
    }
    if args.iter().any(|a| a == "--setup-voice") {
        janus_core::i18n::set_language(Settings::load().general.language.resolve());
        // Für Tests: --answer whisper|vosk|both|cancel und --large.
        let answer = args
            .iter()
            .position(|a| a == "--answer")
            .and_then(|i| args.get(i + 1))
            .map(|a| match a.as_str() {
                "whisper" => SETUP_WHISPER,
                "vosk" => SETUP_VOSK,
                "both" => SETUP_BOTH,
                _ => SETUP_CANCEL,
            });
        let large = args.iter().any(|a| a == "--large");
        std::process::exit(setup_voice(
            gtk,
            selftest || answer.is_some(),
            answer,
            large,
        ));
    }
    let start = Settings::load();
    janus_core::i18n::set_language(start.general.language.resolve());
    let dialog = build(gtk, &start);

    if args.iter().any(|a| a == "--voice") {
        // Gleich das Register Spracheingabe.
        let nb = with_app(|a| a.notebook);
        // SAFETY: Register leben, solange das Fenster lebt.
        unsafe { (gtk.gtk_notebook_set_current_page)(nb, VOICE_PAGE) };
    }
    if args.iter().any(|a| a == "--wine") {
        // Startmenü-Eintrag "Janus Wine-Brücke": gleich das Register Wine.
        let nb = with_app(|a| a.notebook);
        // SAFETY: Register leben, solange das Fenster lebt.
        unsafe { (gtk.gtk_notebook_set_current_page)(nb, WINE_PAGE) };
    }
    if selftest {
        let a11y = access_test(gtk, dialog);
        std::process::exit(if a11y != 0 {
            a11y
        } else {
            self_test(gtk, &start)
        });
    }

    loop {
        // SAFETY: Dialog lebt bis zum destroy unten.
        let r = unsafe { (gtk.gtk_dialog_run)(dialog) };
        match r {
            RESPONSE_TEST => with_app(|a| a.test_speech()),
            RESPONSE_APPLY => {
                save(&with_app(|a| a.collect()));
            }
            RESPONSE_OK => {
                if save(&with_app(|a| a.collect())) {
                    break;
                }
            }
            _ => break, // Abbrechen, Escape, Fenster geschlossen
        }
    }
    unsafe { (gtk.gtk_widget_destroy)(dialog) };
}

// ───────────────────────── Großschrift-Fenster ─────────────────────────

/// Was Janus geschickt hat: die letzten Zeilen und ob die Eingabe zu ist.
#[derive(Default)]
struct Feed {
    lines: std::collections::VecDeque<String>,
    changed: bool,
    closed: bool,
}

/// Nummer des Registers "Wine" (0 = Sprache).
const WINE_PAGE: c_int = 5;
const VOICE_PAGE: c_int = 7;

/// GTK, das Label und die Zeilen von Janus.
type LargeState = (&'static Gtk, W, std::sync::Arc<std::sync::Mutex<Feed>>);

thread_local! {
    static LARGE: RefCell<Option<LargeState>> = const { RefCell::new(None) };
}

/// Zeigt alles, was Janus spricht, groß und kontrastreich. Janus schreibt
/// jede Ansage als Zeile in die Standardeingabe; ist sie zu, schließt das
/// Fenster. Das Fenster nimmt nie den Fokus und steht nicht in der Taskleiste.
fn large_print_window(gtk: &'static Gtk, size: i32, fg: &str, bg: &str) {
    let feed = std::sync::Arc::new(std::sync::Mutex::new(Feed::default()));
    let reader = feed.clone();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(mut f) = reader.lock() {
                f.lines.push_back(line);
                while f.lines.len() > 3 {
                    f.lines.pop_front();
                }
                f.changed = true;
            }
        }
        if let Ok(mut f) = reader.lock() {
            f.closed = true;
        }
    });
    let css = format!(
        "window, label {{ background-color: {bg}; color: {fg}; }} \
         label {{ font-size: {size}pt; font-weight: bold; padding: 16px; }}"
    );
    // SAFETY: GTK läuft im Hauptthread; alle Zeiger stammen von GTK.
    unsafe {
        let win = (gtk.gtk_window_new)(0);
        (gtk.gtk_window_set_title)(
            win,
            c(tr("Janus – Großschrift", "Janus – large print")).as_ptr(),
        );
        (gtk.gtk_window_set_default_size)(win, 1000, 300);
        (gtk.gtk_window_set_keep_above)(win, 1);
        (gtk.gtk_window_set_accept_focus)(win, 0);
        (gtk.gtk_window_set_focus_on_map)(win, 0);
        (gtk.gtk_window_set_skip_taskbar_hint)(win, 1);
        (gtk.gtk_window_set_skip_pager_hint)(win, 1);
        let label = (gtk.gtk_label_new)(c("Janus").as_ptr());
        (gtk.gtk_label_set_line_wrap)(label, 1);
        (gtk.gtk_label_set_xalign)(label, 0.0);
        (gtk.gtk_container_add)(win, label);
        let provider = (gtk.gtk_css_provider_new)();
        let css = c(&css);
        (gtk.gtk_css_provider_load_from_data)(provider, css.as_ptr(), -1, std::ptr::null_mut());
        (gtk.gtk_style_context_add_provider_for_screen)(
            (gtk.gdk_screen_get_default)(),
            provider,
            800, // GTK_STYLE_PROVIDER_PRIORITY_USER
        );
        (gtk.gtk_widget_show_all)(win);
        LARGE.with(|l| *l.borrow_mut() = Some((gtk, label, feed)));
        (gtk.g_timeout_add)(100, large_print_tick as *const c_void, std::ptr::null_mut());
        (gtk.gtk_main)();
    }
}

extern "C" fn large_print_tick(_data: *mut c_void) -> c_int {
    LARGE.with(|l| {
        let l = l.borrow();
        let Some((gtk, label, feed)) = l.as_ref() else {
            return 0;
        };
        let Ok(mut f) = feed.lock() else { return 0 };
        if f.changed {
            f.changed = false;
            let text: Vec<&str> = f.lines.iter().map(String::as_str).collect();
            // SAFETY: Label lebt, solange die Hauptschleife läuft.
            unsafe { (gtk.gtk_label_set_text)(*label, c(&text.join("\n")).as_ptr()) };
        }
        if f.closed {
            // SAFETY: wir sind in der Hauptschleife.
            unsafe { (gtk.gtk_main_quit)() };
            return 0;
        }
        1
    })
}

/// Eine Zeile von Janus für das Übungsfenster (siehe `ExerciseView::to_line`).
#[derive(Debug, Default, Clone, PartialEq)]
struct ExerciseLine {
    step: usize,
    total: usize,
    keys: String,
    instruction: String,
    feedback: String,
    ok: Option<bool>,
}

fn parse_exercise_line(line: &str) -> Option<ExerciseLine> {
    let mut f = line.split('\t');
    Some(ExerciseLine {
        step: f.next()?.trim().parse().ok()?,
        total: f.next()?.trim().parse().ok()?,
        keys: f.next()?.to_string(),
        instruction: f.next()?.to_string(),
        feedback: f.next().unwrap_or("").to_string(),
        ok: match f.next().unwrap_or("-").trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        },
    })
}

/// Die Texte des Übungsfensters: Überschrift, Fortschritt, Tasten,
/// Anleitung, Rückmeldung.
fn exercise_texts(l: &ExerciseLine) -> (String, f64, String, String, String) {
    if l.step == 0 {
        return (
            janus_core::trf!(
                "Geschafft – alle {} Übungen erledigt",
                "Done – all {} exercises completed",
                l.total
            ),
            1.0,
            String::new(),
            l.instruction.clone(),
            l.feedback.clone(),
        );
    }
    let done_before = l.step.saturating_sub(1);
    (
        janus_core::trf!("Übung {} von {}", "Exercise {} of {}", l.step, l.total),
        done_before as f64 / l.total.max(1) as f64,
        if l.keys.is_empty() {
            String::new()
        } else {
            janus_core::trf!("Tasten: {}", "Keys: {}", l.keys)
        },
        l.instruction.clone(),
        l.feedback.clone(),
    )
}

#[derive(Default)]
struct ExerciseFeed {
    line: Option<ExerciseLine>,
    changed: bool,
    closed: bool,
}

type ExerciseState = (
    &'static Gtk,
    [W; 5],
    std::sync::Arc<std::sync::Mutex<ExerciseFeed>>,
    u32,
);

thread_local! {
    static EXERCISE: RefCell<Option<ExerciseState>> = const { RefCell::new(None) };
}

static EXERCISE_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Übungsfenster (`janus-settings --exercises`): zeigt Trainern und Lehrern,
/// welche Übung läuft, welche Tasten gesucht sind, die Anleitung und ob der
/// letzte Versuch richtig war. Janus schreibt pro Schritt eine Zeile auf
/// stdin. Das Fenster nimmt keinen Fokus, damit die Übung im Programm
/// weiterläuft; nach dem Ende schließt es sich nach zwei Minuten.
fn exercise_window(gtk: &'static Gtk, self_test: bool) {
    let feed = std::sync::Arc::new(std::sync::Mutex::new(ExerciseFeed::default()));
    let reader = feed.clone();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Some(l) = parse_exercise_line(&line) {
                if let Ok(mut f) = reader.lock() {
                    f.line = Some(l);
                    f.changed = true;
                }
            }
        }
        if let Ok(mut f) = reader.lock() {
            f.closed = true;
        }
    });
    let css = "window { background-color: #1e1e1e; } \
         label { color: #ffffff; padding: 8px 20px; } \
         #head { font-size: 20pt; font-weight: bold; } \
         #keys { font-size: 40pt; font-weight: bold; color: #ffd54f; } \
         #instr { font-size: 22pt; } \
         #feedback { font-size: 26pt; font-weight: bold; } \
         #feedback-ok { font-size: 26pt; font-weight: bold; color: #81c784; } \
         #feedback-bad { font-size: 26pt; font-weight: bold; color: #ef9a9a; } \
         progressbar { padding: 4px 20px; min-height: 18px; color: #ffffff; } \
         progressbar text { color: #ffffff; font-size: 14pt; } \
         progressbar trough, progressbar progress { min-height: 18px; }";
    // SAFETY: GTK läuft im Hauptthread; alle Zeiger stammen von GTK.
    unsafe {
        let win = (gtk.gtk_window_new)(0);
        (gtk.gtk_window_set_title)(win, c(tr("Janus – Übungen", "Janus – exercises")).as_ptr());
        (gtk.gtk_window_set_default_size)(win, 1000, 560);
        (gtk.gtk_window_set_keep_above)(win, 1);
        (gtk.gtk_window_set_accept_focus)(win, 0);
        (gtk.gtk_window_set_focus_on_map)(win, 0);
        let grid = (gtk.gtk_grid_new)();
        (gtk.gtk_grid_set_row_spacing)(grid, 6);
        let mk = |name: &str, text: &str| {
            let l = (gtk.gtk_label_new)(c(text).as_ptr());
            (gtk.gtk_widget_set_name)(l, c(name).as_ptr());
            (gtk.gtk_label_set_line_wrap)(l, 1);
            (gtk.gtk_label_set_xalign)(l, 0.0);
            (gtk.gtk_widget_set_hexpand)(l, 1);
            l
        };
        let head = mk("head", tr("Janus – Übungen", "Janus – exercises"));
        let bar = (gtk.gtk_progress_bar_new)();
        (gtk.gtk_progress_bar_set_show_text)(bar, 1);
        let keys = mk("keys", "");
        let instr = mk("instr", "");
        let feedback = mk("feedback", "");
        for (row, w) in [head, bar, keys, instr, feedback].into_iter().enumerate() {
            (gtk.gtk_grid_attach)(grid, w, 0, row as c_int, 1, 1);
        }
        (gtk.gtk_container_add)(win, grid);
        let provider = (gtk.gtk_css_provider_new)();
        let css = c(css);
        (gtk.gtk_css_provider_load_from_data)(provider, css.as_ptr(), -1, std::ptr::null_mut());
        (gtk.gtk_style_context_add_provider_for_screen)(
            (gtk.gdk_screen_get_default)(),
            provider,
            800,
        );
        (gtk.gtk_widget_show_all)(win);
        EXERCISE
            .with(|e| *e.borrow_mut() = Some((gtk, [head, bar, keys, instr, feedback], feed, 0)));
        if self_test {
            EXERCISE_TEST.store(true, std::sync::atomic::Ordering::Relaxed);
            // Eine Beispielzeile anzeigen und gleich wieder schließen.
            if let Some(l) = parse_exercise_line("3\t9\tJanus + P\tProbier es.\tRichtig.\t1") {
                EXERCISE.with(|e| {
                    if let Some((_, _, f, _)) = e.borrow().as_ref() {
                        if let Ok(mut f) = f.lock() {
                            f.line = Some(l);
                            f.changed = true;
                        }
                    }
                });
            }
            exercise_tick(std::ptr::null_mut());
            while (gtk.gtk_events_pending)() != 0 {
                (gtk.gtk_main_iteration_do)(0);
            }
            janus_core::println_tr!("Übungsfenster: in Ordnung.", "Exercise window: OK.");
            return;
        }
        (gtk.g_timeout_add)(100, exercise_tick as *const c_void, std::ptr::null_mut());
        (gtk.gtk_main)();
    }
}

extern "C" fn exercise_tick(_data: *mut c_void) -> c_int {
    EXERCISE.with(|e| {
        let mut e = e.borrow_mut();
        let Some((gtk, w, feed, done_ticks)) = e.as_mut() else {
            return 0;
        };
        let Ok(mut f) = feed.lock() else { return 0 };
        if f.changed {
            f.changed = false;
            *done_ticks = 0;
            if let Some(l) = &f.line {
                let (head, frac, keys, instr, fb) = exercise_texts(l);
                let name = match l.ok {
                    Some(true) => "feedback-ok",
                    Some(false) => "feedback-bad",
                    None => "feedback",
                };
                // SAFETY: die Widgets leben, solange die Hauptschleife läuft.
                unsafe {
                    (gtk.gtk_label_set_text)(w[0], c(&head).as_ptr());
                    (gtk.gtk_progress_bar_set_fraction)(w[1], frac);
                    (gtk.gtk_progress_bar_set_text)(
                        w[1],
                        c(&format!("{} %", (frac * 100.0).round() as i32)).as_ptr(),
                    );
                    (gtk.gtk_label_set_text)(w[2], c(&keys).as_ptr());
                    (gtk.gtk_label_set_text)(w[3], c(&instr).as_ptr());
                    (gtk.gtk_label_set_text)(w[4], c(&fb).as_ptr());
                    (gtk.gtk_widget_set_name)(w[4], c(name).as_ptr());
                }
            }
        }
        // Nach dem Ende noch zwei Minuten stehen lassen.
        if f.line.as_ref().is_some_and(|l| l.step == 0) {
            *done_ticks += 1;
        }
        let test = EXERCISE_TEST.load(std::sync::atomic::Ordering::Relaxed);
        if !test && (f.closed || *done_ticks > 1200) {
            // SAFETY: wir sind in der Hauptschleife.
            unsafe { (gtk.gtk_main_quit)() };
            return 0;
        }
        1
    })
}

/// Barrierefreiheit prüfen: Jedes Feld hat eine Beschriftung, die ein
/// Screenreader vorliest (Tastenkürzel-Beschriftung bzw. eigener Text), und
/// jedes Feld ist mit Tab erreichbar – Register für Register, wie ein
/// Benutzer mit der Tastatur.
fn access_test(gtk: &Gtk, dialog: W) -> i32 {
    let (pages, nb) = with_app(|a| {
        let w = &a.w;
        (
            vec![
                vec![
                    ("Modul", w.module),
                    ("Sprache", w.language),
                    ("Stimme", w.voice),
                    ("Tempo", w.rate),
                    ("Tonhöhe", w.pitch),
                    ("Lautstärke", w.volume),
                    ("Satzzeichen", w.punct),
                ],
                vec![
                    ("Braille verwenden", w.b_enabled),
                    ("Textcursor", w.b_cursor),
                    ("Beschriftung", w.b_labels),
                ],
                vec![
                    ("Janus-Taste", w.key),
                    ("Alt+Tab", w.alt_tab),
                    ("Tastaturecho", w.echo),
                ],
                vec![
                    ("Klangthema", w.theme),
                    ("Rollentöne", w.roles),
                    ("Abspielprogramm", w.player),
                ],
                vec![
                    ("Fenstertitel", w.titles),
                    ("Lesemodus beim Öffnen", w.browse_open),
                    ("Fokus folgt dem Lesecursor", w.follow_focus),
                    ("Nach Versionen sehen", w.upd_check),
                    ("GitHub-Repository", w.upd_repo),
                    ("Jetzt aktualisieren", w.upd_now),
                    ("Sprache von Janus", w.ui_lang),
                ],
                vec![
                    ("Wine-Brücke verwenden", w.wine),
                    ("Wine-Programm", w.w_program),
                    ("Brücken-Datei", w.w_file),
                    ("Protokoll", w.w_log),
                    ("Installation anbieten", w.w_offer),
                    ("Installieren", w.w_install),
                ],
                vec![
                    ("Fokusrahmen", w.v_frame),
                    ("Rahmenfarbe", w.v_color),
                    ("Rahmenbreite", w.v_width),
                    ("Großschrift", w.v_large),
                    ("Schriftgröße", w.v_size),
                    ("Farben", w.v_colors),
                ],
                vec![
                    ("Erkennung", w.vc_engine),
                    ("Sprache der Erkennung", w.vc_lang),
                    ("Vosk-Modell", w.vc_vosk),
                    ("Whisper-Programm", w.vc_wprog),
                    ("Whisper-Modell", w.vc_wmodel),
                    ("Bei Stille aufhören", w.vc_silence),
                    ("Zuhören höchstens", w.vc_max),
                    ("Installieren (Spracheingabe)", w.vc_install),
                ],
            ],
            a.notebook,
        )
    });
    let mut errors = 0;
    // SAFETY: Fenster und Widgets leben; GTK läuft im Hauptthread.
    unsafe {
        // Nicht nur die schon wartenden Ereignisse abarbeiten: Auf einem
        // langsamen X-Server kommen Abbilden und Größe erst etwas später.
        // Ohne Größe sortiert GTK die Tab-Reihenfolge falsch.
        let pump = || {
            for _ in 0..25 {
                while (gtk.gtk_events_pending)() != 0 {
                    (gtk.gtk_main_iteration_do)(0);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        // Ohne Fenstermanager bekommt das Fenster die Tastatur nur, wenn der
        // Mauszeiger darüber steht. Ohne Tastatur wandert Tab nicht weiter.
        // Darum holt der Test das Fenster selbst nach vorn.
        (gtk.gtk_window_present)(dialog);
        pump();
        // Tastenkürzel (Alt+Buchstabe), die immer gelten: Registerreiter und Knöpfe.
        let keyval = |label: W| -> c_uint {
            if label.is_null() {
                0
            } else {
                (gtk.gtk_label_get_mnemonic_keyval)(label)
            }
        };
        let lower = |k: c_uint| -> c_uint {
            if (0x41..=0x5a).contains(&k) || (0xc0..=0xde).contains(&k) {
                k + 0x20
            } else {
                k
            }
        };
        let mut global: Vec<(String, c_uint)> = Vec::new();
        for i in 0..pages.len() as c_int {
            let child = (gtk.gtk_notebook_get_nth_page)(nb, i);
            let k = keyval((gtk.gtk_notebook_get_tab_label)(nb, child));
            global.push((format!("Register {}", i + 1), lower(k)));
        }
        for r in [RESPONSE_TEST, RESPONSE_CANCEL, RESPONSE_APPLY, RESPONSE_OK] {
            let b = (gtk.gtk_dialog_get_widget_for_response)(dialog, r);
            let k = if b.is_null() {
                0
            } else {
                keyval((gtk.gtk_bin_get_child)(b))
            };
            global.push((format!("Knopf {r}"), lower(k)));
        }
        for (i, fields) in pages.iter().enumerate() {
            // Kürzel dieser Seite plus die immer geltenden: keins doppelt.
            let mut keys = global.clone();
            for (name, w) in fields {
                let list = (gtk.gtk_widget_list_mnemonic_labels)(*w);
                let label = if list.is_null() {
                    std::ptr::null_mut()
                } else {
                    (gtk.g_list_nth_data)(list, 0)
                };
                let k = lower(keyval(label));
                (gtk.g_list_free)(list);
                if k != 0 && k != 0xffffff {
                    keys.push(((*name).to_string(), k));
                }
            }
            for (a, (na, ka)) in keys.iter().enumerate() {
                for (nb_, kb) in keys.iter().skip(a + 1) {
                    if ka == kb && *ka != 0 && *ka != 0xffffff {
                        janus_core::eprintln_tr!(
                            "FEHLER: Tastenkürzel doppelt auf Register {}: {na} und {nb_}",
                            "ERROR: duplicate shortcut on tab {}: {na} and {nb_}",
                            i + 1
                        );
                        errors += 1;
                    }
                }
            }
        }
        for (i, fields) in pages.iter().enumerate() {
            for (name, w) in fields {
                let list = (gtk.gtk_widget_list_mnemonic_labels)(*w);
                let n = (gtk.g_list_length)(list);
                (gtk.g_list_free)(list);
                if n == 0 {
                    janus_core::eprintln_tr!(
                        "FEHLER: {name} hat keine Beschriftung für den Screenreader",
                        "ERROR: {name} has no label for the screen reader"
                    );
                    errors += 1;
                }
            }
            (gtk.gtk_notebook_set_current_page)(nb, i as c_int);
            pump();
            (gtk.gtk_widget_grab_focus)(nb);
            let mut reached = vec![false; fields.len()];
            for _ in 0..60 {
                if (gtk.gtk_widget_child_focus)(dialog, 0) == 0 {
                    break; // GTK_DIR_TAB_FORWARD
                }
                let f = (gtk.gtk_window_get_focus)(dialog);
                for (k, (_, w)) in fields.iter().enumerate() {
                    if !f.is_null() && (f == *w || (gtk.gtk_widget_is_ancestor)(f, *w) != 0) {
                        reached[k] = true;
                    }
                }
            }
            for (k, (name, _)) in fields.iter().enumerate() {
                if !reached[k] {
                    janus_core::eprintln_tr!(
                        "FEHLER: {name} (Register {}) ist mit Tab nicht erreichbar",
                        "ERROR: {name} (tab {}) cannot be reached with Tab",
                        i + 1
                    );
                    errors += 1;
                }
            }
        }
        (gtk.gtk_notebook_set_current_page)(nb, 0);
    }
    if errors == 0 {
        janus_core::println_tr!(
            "Barrierefreiheit: alle Felder beschriftet und mit Tab erreichbar.",
            "Accessibility: all fields labelled and reachable with Tab."
        );
        0
    } else {
        1
    }
}

/// Ändert Werte wie ein Benutzer, speichert und prüft die Datei.
fn self_test(gtk: &Gtk, start: &Settings) -> i32 {
    let unchanged = with_app(|a| a.collect());
    let mut expected = start.clone();
    // Modul/Sprache/Stimme hängen von Speech Dispatcher ab; was das Fenster
    // davon nicht kennt, steht trotzdem unverändert drin.
    expected.speech.module = unchanged.speech.module.clone();
    expected.speech.language = unchanged.speech.language.clone();
    expected.speech.voice = unchanged.speech.voice.clone();
    if unchanged != expected {
        janus_core::eprintln_tr!(
            "FEHLER: Fenster zeigt andere Werte als die Datei:\n{unchanged:?}\n{expected:?}",
            "ERROR: the window shows other values than the file:\n{unchanged:?}\n{expected:?}"
        );
        return 1;
    }
    with_app(|a| unsafe {
        (gtk.gtk_spin_button_set_value)(a.w.rate, 40.0);
        (gtk.gtk_combo_box_set_active_id)(a.w.punct, c("alle").as_ptr());
        (gtk.gtk_toggle_button_set_active)(a.w.b_labels, 0);
        (gtk.gtk_combo_box_set_active_id)(a.w.key, c("einfuegen").as_ptr());
        (gtk.gtk_combo_box_set_active_id)(a.w.echo, c("beides").as_ptr());
        (gtk.gtk_toggle_button_set_active)(a.w.alt_tab, 0);
        (gtk.gtk_combo_box_set_active_id)(a.w.roles, c("statt").as_ptr());
        (gtk.gtk_combo_box_set_active_id)(a.w.player, c("aplay").as_ptr());
        (gtk.gtk_combo_box_set_active_id)(a.w.vc_engine, c("whisper").as_ptr());
        (gtk.gtk_combo_box_set_active_id)(a.w.vc_lang, c("en").as_ptr());
        (gtk.gtk_spin_button_set_value)(a.w.vc_max, 45.0);
        (gtk.gtk_toggle_button_set_active)(a.w.vc_silence, 0);
        (gtk.gtk_toggle_button_set_active)(a.w.w_offer, 0);
        (gtk.gtk_toggle_button_set_active)(a.w.follow_focus, 0);
        (gtk.gtk_toggle_button_set_active)(a.w.upd_check, 0);
        (gtk.gtk_entry_set_text)(a.w.upd_repo, c("wolfram/janus").as_ptr());
    });
    let s = with_app(|a| a.collect());
    if !save(&s) {
        return 1;
    }
    let back = Settings::load();
    let ok = back.speech.rate == 40
        && back.speech.punctuation == Punctuation::All
        && !back.braille.labels
        && back.keyboard.janus_key == JanusKey::Insert
        && back.keyboard.echo == Echo::Both
        && !back.keyboard.alt_tab
        && back.sound.roles == RoleSounds::Instead
        && back.sound.player == "aplay"
        && back.voice.engine == VoiceEngine::Whisper
        && back.voice.language == "en"
        && back.voice.max_seconds == 45
        && !back.voice.stop_on_silence
        && !back.wine.offer_install
        && !back.general.focus_follows_browse
        && !back.update.check_on_start
        && back.update.repository == "wolfram/janus"
        && back == s;
    if ok {
        janus_core::println_tr!(
            "Selbsttest bestanden: {}",
            "Self-test passed: {}",
            janus_core::settings::path().unwrap().display()
        );
        0
    } else {
        janus_core::eprintln_tr!(
            "FEHLER: gespeichert {s:?}\ngelesen {back:?}",
            "ERROR: saved {s:?}\nread {back:?}"
        );
        1
    }
}
