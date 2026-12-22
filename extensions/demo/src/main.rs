//! Erweiterung „Vorführung“ für Janus: Tasten für das Zusatzprogramm
//! `janus-demo`, das Mikrofon und Ton von Janus zusammen aufnimmt oder als
//! virtuelles Mikrofon an Videokonferenzen gibt.
//! / Extension "Demonstration": keys for the add-on program `janus-demo`.
//!
//! Tasten (extension.ini): Janus+F9 Aufnahme, Janus+Umschalt+F9 virtuelles
//! Mikrofon, Janus+Strg+F9 was gerade läuft.

use janus_extension::{Context, Extension};

struct Demo;

/// Befehl der Erweiterung → Befehl von janus-demo.
fn demo_command(name: &str) -> Option<&'static str> {
    match name {
        "toggle_recording" => Some("toggle-recording"),
        "toggle_mic" => Some("toggle-mic"),
        "status" => Some("status"),
        _ => None,
    }
}

impl Extension for Demo {
    fn command(&mut self, cx: &mut Context, name: &str) {
        let Some(cmd) = demo_command(name) else {
            cx.log(&format!("unknown command / unbekannter Befehl: {name}"));
            return;
        };
        let lang = if cx.ui_language().starts_with("de") {
            "de"
        } else {
            "en"
        };
        let out = std::process::Command::new("janus-demo")
            .args(["--kurz", "-l", lang, cmd])
            .stdin(std::process::Stdio::null())
            .output();
        let text = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(_) => cx
                .tr(
                    "Das Zusatzprogramm janus-demo fehlt. Bitte Janus neu installieren.",
                    "The add-on program janus-demo is missing. Please reinstall Janus.",
                )
                .to_string(),
        };
        cx.speak_now(&text);
    }
}

fn main() {
    janus_extension::run(Demo);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_commands() {
        assert_eq!(demo_command("toggle_recording"), Some("toggle-recording"));
        assert_eq!(demo_command("toggle_mic"), Some("toggle-mic"));
        assert_eq!(demo_command("status"), Some("status"));
        assert_eq!(demo_command("x"), None);
    }
}
