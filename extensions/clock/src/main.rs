//! Beispiel-Erweiterung "Uhr" für Janus.
//! Example extension "Clock" for Janus.
//!
//! Tasten und Namen stehen in extension.ini; hier steht nur, was bei einem
//! Befehl passiert. Bauen und installieren: `janus-ext build extensions/clock`.

use janus_extension::{Context, Extension, LocalTime};

struct Clock;

/// Uhrzeit mit Sekunden, deutsch oder englisch.
fn time_text(t: &LocalTime, german: bool) -> String {
    if german {
        format!(
            "{}:{:02} Uhr und {} {}",
            t.hour,
            t.minute,
            t.second,
            if t.second == 1 { "Sekunde" } else { "Sekunden" }
        )
    } else {
        let h = match t.hour % 12 {
            0 => 12,
            h => h,
        };
        let ampm = if t.hour < 12 { "AM" } else { "PM" };
        format!(
            "{h}:{:02} {ampm} and {} {}",
            t.minute,
            t.second,
            if t.second == 1 { "second" } else { "seconds" }
        )
    }
}

fn week_text(t: &LocalTime, german: bool) -> String {
    if german {
        format!(
            "Kalenderwoche {}, Tag {} im Jahr",
            t.iso_week(),
            t.day_of_year
        )
    } else {
        format!(
            "Calendar week {}, day {} of the year",
            t.iso_week(),
            t.day_of_year
        )
    }
}

impl Extension for Clock {
    fn command(&mut self, cx: &mut Context, name: &str) {
        let now = cx.local_time();
        let german = cx.ui_language().starts_with("de");
        match name {
            "announce_seconds" => cx.speak_now(&time_text(&now, german)),
            "announce_week" => cx.speak_now(&week_text(&now, german)),
            _ => cx.log(&format!("unbekannter Befehl: {name}")),
        }
    }
}

fn main() {
    janus_extension::run(Clock);
}

#[cfg(test)]
mod tests {
    use super::*;
    use janus_extension::{command, simulate};

    #[test]
    fn texts() {
        let t = LocalTime {
            year: 2026,
            month: 12,
            day: 13,
            weekday: 0,
            hour: 23,
            minute: 48,
            second: 1,
            day_of_year: 347,
        };
        assert_eq!(time_text(&t, true), "23:48 Uhr und 1 Sekunde");
        assert_eq!(time_text(&t, false), "11:48 PM and 1 second");
        assert_eq!(week_text(&t, true), "Kalenderwoche 50, Tag 347 im Jahr");
    }

    #[test]
    fn answers_both_keys() {
        let out = simulate(
            &mut Clock,
            "de",
            &[command("announce_seconds"), command("announce_week")],
        );
        assert_eq!(out.len(), 2);
        assert!(out[0].text("text").contains("Uhr und"));
        assert!(out[1].text("text").starts_with("Kalenderwoche"));
        assert_eq!(out[1].text("priority"), "interrupt");
    }
}
