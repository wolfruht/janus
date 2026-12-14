//! Erzeugt das Standard-Klangthema.
//!
//! ```sh
//! cargo run -p janus-sound --example standard-theme            # nach sounds/standard
//! cargo run -p janus-sound --example standard-theme -- ZIEL    # in einen anderen Ordner
//! ```

fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../sounds/standard").into());
    let n = janus_sound::synth::write_standard_theme(std::path::Path::new(&dir))?;
    println!("{n} Töne nach {dir} geschrieben.");
    Ok(())
}
