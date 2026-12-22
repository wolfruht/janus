//! Fokusrahmen für Sehbehinderte (X11): vier schmale, farbige Fenster um
//! das Element mit dem Fokus. Sie gehen am Fenstermanager vorbei
//! (override-redirect), tauchen also weder in der Taskleiste noch beim
//! Fensterwechsel auf und nehmen keinen Fokus.
//!
//! Unter Wayland dürfen Programme keine Fenster frei auf den Bildschirm
//! legen; dort gibt es den Rahmen (noch) nicht.

use crate::x11::X11;
use janus_core::{HighlightFrame, Rect};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub struct FocusFrame {
    x: X11,
    bars: [u32; 4],
    color: u32,
    shown: bool,
}

/// Die vier Balken (oben, unten, links, rechts) außen um das Rechteck.
pub fn bars(r: Rect, width: i32) -> [(i32, i32, u32, u32); 4] {
    let w = width.max(1);
    let full_w = (r.w + 2 * w).max(1) as u32;
    [
        (r.x - w, r.y - w, full_w, w as u32),
        (r.x - w, r.y + r.h, full_w, w as u32),
        (r.x - w, r.y, w as u32, r.h.max(1) as u32),
        (r.x + r.w, r.y, w as u32, r.h.max(1) as u32),
    ]
}

impl FocusFrame {
    pub fn new() -> Result<Self, Error> {
        if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") {
            return Err(janus_core::i18n::tr(
                "Fokusrahmen gibt es unter Wayland noch nicht",
                "The focus frame is not available under Wayland yet",
            )
            .into());
        }
        let mut x = X11::connect().map_err(|e| e.to_string())?;
        let color = 0xFF8000;
        let mut b = [0u32; 4];
        for slot in b.iter_mut() {
            *slot = x.create_overlay(color).map_err(|e| e.to_string())?;
        }
        x.sync().map_err(|e| e.to_string())?;
        Ok(FocusFrame {
            x,
            bars: b,
            color,
            shown: false,
        })
    }

    pub fn show(&mut self, f: &HighlightFrame) -> Result<(), Error> {
        if f.color != self.color {
            for b in self.bars {
                self.x
                    .set_background(b, f.color)
                    .map_err(|e| e.to_string())?;
            }
            self.color = f.color;
        }
        for (b, (x, y, w, h)) in self.bars.iter().zip(bars(f.rect, f.width)) {
            self.x.place(*b, x, y, w, h).map_err(|e| e.to_string())?;
            self.x.map(*b).map_err(|e| e.to_string())?;
        }
        self.shown = true;
        self.x.sync().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn hide(&mut self) -> Result<(), Error> {
        if !self.shown {
            return Ok(());
        }
        for b in self.bars {
            self.x.unmap(b).map_err(|e| e.to_string())?;
        }
        self.shown = false;
        self.x.sync().map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_surround_the_rectangle() {
        let r = Rect {
            x: 100,
            y: 50,
            w: 200,
            h: 40,
        };
        let b = bars(r, 5);
        assert_eq!(b[0], (95, 45, 210, 5)); // oben
        assert_eq!(b[1], (95, 90, 210, 5)); // unten
        assert_eq!(b[2], (95, 50, 5, 40)); // links
        assert_eq!(b[3], (300, 50, 5, 40)); // rechts
    }
}
