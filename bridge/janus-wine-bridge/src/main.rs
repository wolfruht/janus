//! `janus-wine-bridge.exe` – wird von Janus automatisch in Wine gestartet.
//!
//! Von Hand: `wine janus-wine-bridge.exe` (in derselben Wine-Umgebung wie das
//! Programm, das gelesen werden soll; Janus muss unter Linux laufen).

#[cfg(windows)]
fn main() {
    let version = janus_wine_bridge::win32::wine_version().unwrap_or_else(|| "kein Wine".into());
    eprintln!(
        "Janus-Wine-Brücke {} (Wine {version})",
        env!("CARGO_PKG_VERSION")
    );
    janus_wine_bridge::run(janus_wine_bridge::win32::Win32Api::new(), &version, |m| {
        eprintln!("{m}")
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "Die Wine-Brücke ist ein Windows-Programm und läuft in Wine.\n\
         Bauen: cargo build --release --target x86_64-pc-windows-gnu -p janus-wine-bridge\n\
         Zum Ausprobieren unter Linux: cargo run -p janus-wine-bridge --example nachgebaut"
    );
    std::process::exit(2);
}
