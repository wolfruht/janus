//! `janus-wine-bridge.exe` – wird von Janus automatisch in Wine gestartet.
//!
//! Von Hand: `wine janus-wine-bridge.exe` (in derselben Wine-Umgebung wie das
//! Programm, das gelesen werden soll; Janus muss unter Linux laufen).

#[cfg(windows)]
fn main() {
    set_language();
    let version = janus_wine_bridge::win32::wine_version()
        .unwrap_or_else(|| janus_core::i18n::tr("kein Wine", "no Wine").into());
    janus_core::eprintln_tr!(
        "Janus-Wine-Brücke {} (Wine {version})",
        "Janus Wine bridge {} (Wine {version})",
        env!("CARGO_PKG_VERSION")
    );
    janus_wine_bridge::run(janus_wine_bridge::win32::Win32Api::new(), &version, |m| {
        eprintln!("{m}")
    });
}

/// Sprache: von Janus mitgegeben (JANUS_LANGUAGE), sonst die des Systems.
fn set_language() {
    use janus_core::i18n::{set_language, system_language, Lang};
    set_language(match std::env::var("JANUS_LANGUAGE").as_deref() {
        Ok("de") => Lang::De,
        Ok("en") => Lang::En,
        _ => system_language(),
    });
}

#[cfg(not(windows))]
fn main() {
    set_language();
    janus_core::eprintln_tr!(
        "Die Wine-Brücke ist ein Windows-Programm und läuft in Wine.\n\
         Bauen: cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge\n\
         Zum Ausprobieren unter Linux: cargo run -p janus-wine-bridge --example nachgebaut",
        "The Wine bridge is a Windows program and runs in Wine.\n\
         Build: cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge\n\
         To try it on Linux: cargo run -p janus-wine-bridge --example nachgebaut"
    );
    std::process::exit(2);
}
