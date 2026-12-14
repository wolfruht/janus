//! Textkonsole ohne grafische Oberfläche (Strg+Alt+F1 … F6, Server, SSH-lose
//! Rechner): Janus liest den Bildschirm der gerade sichtbaren Konsole aus
//! `/dev/vcsa*` (Größe, Cursor) und `/dev/vcsu*` (Zeichen in Unicode), so wie
//! die Screenreader Fenrir und Speakup.
//!
//! Für den Kern sieht die Konsole aus wie ein Terminal in einem Fenster:
//! Anwendung „Konsole“ → Fenster „Konsole 3“ → Terminal mit dem Bildschirm
//! als Text. Neue Ausgabe kommt als `TextInserted`, Tippen als `Echo`,
//! Cursorbewegungen als `Caret` – genau wie bei einem Terminal im Desktop.
//! Darum funktionieren Lesemodus, Braillezeile, Fernsteuerung und Hilfen
//! ohne eigene Sonderwege.
//!
//! Rechte: `/dev/vcsa*` gehört root:tty. Die udev-Regel von Janus gibt dem
//! Benutzer, der gerade am Rechner sitzt (aktive Sitzung), Leserechte
//! (`TAG+="uaccess"`) – er sieht diese Konsole ja ohnehin auf dem Schirm.
//! Janus liest nur die sichtbare Konsole und schreibt nie hinein.

use janus_core::event::CaretUnit;
use janus_core::i18n::{language, Lang};
use janus_core::platform::{AccessibilityBackend, BoxError};
use janus_core::{Action, Event, Input, Node, NodeId, Role};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const APP_ID: &str = "console:app";
pub const WINDOW_ID: &str = "console:window";
pub const SCREEN_ID: &str = "console:screen";

/// Ein Bild der Konsole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Nummer der Konsole (tty3 → 3).
    pub vt: u32,
    /// Zeilen mit voller Breite (rechts mit Leerzeichen aufgefüllt).
    pub rows: Vec<Vec<char>>,
    /// Cursor: (Spalte, Zeile), ab 0.
    pub cursor: (usize, usize),
}

impl Screen {
    /// Eine Zeile ohne Leerzeichen am Ende.
    pub fn row(&self, y: usize) -> String {
        self.rows
            .get(y)
            .map(|r| r.iter().collect::<String>().trim_end().to_string())
            .unwrap_or_default()
    }

    /// Der ganze Bildschirm als Text (für den Lesemodus).
    pub fn text(&self) -> String {
        let mut lines: Vec<String> = (0..self.rows.len()).map(|y| self.row(y)).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Wo Zeile `y` im ganzen Text beginnt (in Zeichen).
    fn row_start(&self, y: usize) -> usize {
        (0..y).map(|i| self.row(i).chars().count() + 1).sum()
    }

    fn char_at(&self, x: usize, y: usize) -> char {
        self.rows
            .get(y)
            .and_then(|r| r.get(x))
            .copied()
            .unwrap_or(' ')
    }

    /// Das Wort, in dem (oder direkt vor dem) der Cursor steht.
    fn word_at(&self, x: usize, y: usize) -> String {
        let Some(r) = self.rows.get(y) else {
            return String::new();
        };
        let x = x.min(r.len().saturating_sub(1));
        let is_word = |c: char| !c.is_whitespace();
        let mut start = x;
        while start > 0 && is_word(r[start - 1]) {
            start -= 1;
        }
        let mut end = x;
        while end < r.len() && is_word(r[end]) {
            end += 1;
        }
        r[start..end].iter().collect()
    }
}

/// Inhalt von `/dev/vcsa`: (Zeilen, Spalten, Cursor, Zeichen-Bytes).
pub type Vcsa = (usize, usize, (usize, usize), Vec<u8>);

/// `/dev/vcsa`: 4 Byte Kopf (Zeilen, Spalten, Cursor x, Cursor y), dann je
/// Zelle Zeichen und Farbe.
pub fn parse_vcsa(bytes: &[u8]) -> Option<Vcsa> {
    if bytes.len() < 4 {
        return None;
    }
    let (lines, cols) = (bytes[0] as usize, bytes[1] as usize);
    let cursor = (bytes[2] as usize, bytes[3] as usize);
    let cells = lines * cols;
    if lines == 0 || cols == 0 || bytes.len() < 4 + cells * 2 {
        return None;
    }
    let chars = bytes[4..4 + cells * 2].iter().step_by(2).copied().collect();
    Some((lines, cols, cursor, chars))
}

/// `/dev/vcsu`: je Zelle ein Zeichen als UTF-32 (Linux 4.19 und neuer).
pub fn parse_vcsu(bytes: &[u8], cols: usize) -> Vec<Vec<char>> {
    let chars: Vec<char> = bytes
        .chunks_exact(4)
        .map(|b| {
            let c = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            match char::from_u32(c) {
                Some('\0') | None => ' ',
                Some(c) => c,
            }
        })
        .collect();
    chars.chunks(cols.max(1)).map(|r| r.to_vec()).collect()
}

/// Ohne vcsu: Bytes wie Latin-1 lesen (Umlaute stimmen dann oft nicht).
fn rows_from_bytes(chars: &[u8], cols: usize) -> Vec<Vec<char>> {
    chars
        .chunks(cols.max(1))
        .map(|r| {
            r.iter()
                .map(|&b| if b == 0 { ' ' } else { b as char })
                .collect()
        })
        .collect()
}

/// Liest die gerade sichtbare Konsole.
pub fn read_screen() -> Result<Screen, String> {
    let active = std::fs::read_to_string("/sys/class/tty/tty0/active")
        .map_err(|e| format!("/sys/class/tty/tty0/active: {e}"))?;
    let vt: u32 = active
        .trim()
        .strip_prefix("tty")
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("tty0/active: {active}"))?;
    let vcsa =
        std::fs::read(format!("/dev/vcsa{vt}")).map_err(|e| format!("/dev/vcsa{vt}: {e}"))?;
    let (lines, cols, cursor, raw) =
        parse_vcsa(&vcsa).ok_or_else(|| format!("/dev/vcsa{vt}: ?"))?;
    let rows = match std::fs::read(format!("/dev/vcsu{vt}")) {
        Ok(u) if u.len() >= lines * cols * 4 => parse_vcsu(&u[..lines * cols * 4], cols),
        _ => rows_from_bytes(&raw, cols),
    };
    Ok(Screen { vt, rows, cursor })
}

fn console_name(vt: u32) -> String {
    match language() {
        Lang::De => format!("Konsole {vt}"),
        Lang::En => format!("Console {vt}"),
    }
}

fn app_name() -> &'static str {
    janus_core::i18n::tr("Konsole", "Console")
}

/// Baum für eine Konsole: Anwendung → Fenster → Terminal (Bildschirm).
pub fn tree_events(s: &Screen) -> Vec<Event> {
    // Die Anwendung bleibt ohne Namen: Angesagt wird "Konsole 3", nicht
    // "Konsole, Konsole 3".
    let app = Node::new(APP_ID, Role::Application, "");
    let win = Node::new(WINDOW_ID, Role::Window, console_name(s.vt));
    let screen = Node::new(SCREEN_ID, Role::Terminal, "").with_text(s.text());
    vec![
        Event::NodeAdded {
            node: app,
            parent: None,
        },
        Event::NodeAdded {
            node: win,
            parent: Some(NodeId::new(APP_ID)),
        },
        Event::NodeAdded {
            node: screen,
            parent: Some(NodeId::new(WINDOW_ID)),
        },
    ]
}

/// Merkt sich das letzte Bild und macht aus jedem neuen Bild Ereignisse.
#[derive(Debug, Default)]
pub struct Tracker {
    last: Option<Screen>,
}

impl Tracker {
    pub fn update(&mut self, new: Screen) -> Vec<Event> {
        let id = NodeId::new(SCREEN_ID);
        let Some(old) = self.last.replace(new.clone()) else {
            return self.switched(&new);
        };
        if old.vt != new.vt || old.rows.len() != new.rows.len() {
            return self.switched(&new);
        }
        if old == new {
            return vec![];
        }
        let (ox, oy) = old.cursor;
        let (nx, ny) = new.cursor;
        let changed: Vec<usize> = (0..new.rows.len())
            .filter(|&y| old.rows[y] != new.rows[y])
            .collect();
        let mut ev = Vec::new();
        if changed.is_empty() {
            // Nur der Cursor hat sich bewegt.
            let (unit, text) = if ny == oy && nx.abs_diff(ox) == 1 {
                (CaretUnit::Char, new.char_at(nx, ny).to_string())
            } else if ny == oy {
                (CaretUnit::Word, new.word_at(nx, ny))
            } else {
                (CaretUnit::Line, new.row(ny))
            };
            ev.push(Event::Caret {
                id: id.clone(),
                unit,
                text,
            });
        } else {
            ev.push(Event::NodeUpdated(
                Node::new(SCREEN_ID, Role::Terminal, "").with_text(new.text()),
            ));
            if changed == [ny] && oy == ny {
                // Nur die Zeile am Cursor: Tippen, Löschen oder Ergänzen (Tab).
                let (ins, del) = row_change(&old.rows[ny], &new.rows[ny]);
                let ins_n = ins.chars().count();
                if (1..=3).contains(&ins_n) {
                    ev.push(Event::Echo {
                        id: id.clone(),
                        text: ins,
                    });
                } else if ins_n == 0 && (1..=3).contains(&del.chars().count()) {
                    ev.push(Event::Echo {
                        id: id.clone(),
                        text: del,
                    });
                } else if !ins.trim().is_empty() {
                    ev.push(Event::TextInserted {
                        id: id.clone(),
                        text: ins,
                    });
                }
            } else {
                let text = new_output(&old, &new);
                if !text.is_empty() {
                    ev.push(Event::TextInserted {
                        id: id.clone(),
                        text,
                    });
                }
            }
        }
        ev.push(braille_line(&new));
        ev
    }

    /// Andere Konsole (oder erstes Bild): Fenster neu benennen, Fokus setzen.
    fn switched(&mut self, s: &Screen) -> Vec<Event> {
        // Erst ohne Text fokussieren (sonst käme der ganze Bildschirm als
        // Ansage), dann den Text nachreichen.
        let mut ev = tree_events(s);
        if let Some(Event::NodeAdded { node, .. }) = ev.last_mut() {
            node.text = None;
        }
        ev.push(Event::ForegroundChanged {
            title: console_name(s.vt),
            app: app_name().to_string(),
            wine: false,
        });
        ev.push(Event::FocusChanged(NodeId::new(SCREEN_ID)));
        ev.push(Event::NodeUpdated(
            Node::new(SCREEN_ID, Role::Terminal, "").with_text(s.text()),
        ));
        // Die Zeile am Cursor, damit man weiß, wo man ist (z. B. "login:").
        let line = s.row(s.cursor.1);
        if !line.is_empty() {
            ev.push(Event::Announcement {
                text: line,
                important: false,
            });
        }
        ev.push(braille_line(s));
        ev
    }
}

fn braille_line(s: &Screen) -> Event {
    Event::BrailleLine {
        id: NodeId::new(SCREEN_ID),
        line: s.row(s.cursor.1),
        cursor: s.cursor.0,
        start: s.row_start(s.cursor.1),
    }
}

/// Was in einer Zeile dazukam bzw. wegfiel (gemeinsamer Anfang und Ende weg).
fn row_change(old: &[char], new: &[char]) -> (String, String) {
    let p = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let max_s = old.len().min(new.len()) - p;
    let s = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_s)
        .take_while(|(a, b)| a == b)
        .count();
    let ins: String = new[p..new.len() - s].iter().collect();
    let del: String = old[p..old.len() - s].iter().collect();
    (ins.trim_end().to_string(), del.trim_end().to_string())
}

/// Neue Ausgabe: um wie viele Zeilen ist der Bildschirm gerollt, und welche
/// Zeilen sind danach neu oder anders?
pub fn new_output(old: &Screen, new: &Screen) -> String {
    let n = new.rows.len();
    let old_rows: Vec<String> = (0..n).map(|y| old.row(y)).collect();
    let new_rows: Vec<String> = (0..n).map(|y| new.row(y)).collect();
    // Gerollt um k Zeilen: alte Zeile y+k steht jetzt in Zeile y.
    let mut best = (0usize, 0usize); // (k, Treffer)
    for k in 0..n {
        let hits = (0..n - k)
            .filter(|&y| !new_rows[y].is_empty() && old_rows[y + k] == new_rows[y])
            .count();
        if hits > best.1 {
            best = (k, hits);
        }
    }
    let k = best.0;
    let lines: Vec<&str> = (0..n)
        .filter(|&y| y + k >= n || old_rows[y + k] != new_rows[y])
        .map(|y| new_rows[y].as_str())
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n")
}

/// Das Backend: ein Thread schaut alle 30 ms auf die Konsole und meldet
/// Änderungen, sobald das Bild kurz ruhig ist (eine Ausgabe nicht in Stücken).
#[derive(Default)]
pub struct ConsoleBackend {
    tx: Option<Sender<Input>>,
    last: Arc<Mutex<Option<Screen>>>,
    stop: Arc<AtomicBool>,
}

impl ConsoleBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Läuft hier überhaupt eine Textkonsole (und darf Janus sie lesen)?
    pub fn available() -> Result<(), String> {
        read_screen().map(|_| ())
    }
}

impl Drop for ConsoleBackend {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl AccessibilityBackend for ConsoleBackend {
    fn name(&self) -> &str {
        "console"
    }

    fn start(&mut self, tx: Sender<Input>) -> Result<(), BoxError> {
        let first = read_screen().map_err(|e| {
            format!(
                "{e}\n{}",
                janus_core::i18n::tr(
                    "Die Textkonsole ist nicht lesbar. Rechte fehlen? Siehe README, Abschnitt Textkonsole.",
                    "The text console cannot be read. Missing permissions? See README, section Text console.",
                )
            )
        })?;
        self.tx = Some(tx.clone());
        let last = self.last.clone();
        let stop = self.stop.clone();
        let mut tracker = Tracker::default();
        for e in tracker.update(first.clone()) {
            tx.send(Input::Event(e))?;
        }
        *last.lock().map_err(|_| "console")? = Some(first);
        std::thread::Builder::new()
            .name("konsole".into())
            .spawn(move || {
                let mut pending: Option<Screen> = None;
                let mut waited = 0u32;
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(30));
                    let Ok(s) = read_screen() else {
                        // Z. B. grafische Konsole ohne Rechte: still warten.
                        continue;
                    };
                    let reported = last.lock().ok().and_then(|l| l.clone());
                    if reported.as_ref() == Some(&s) {
                        pending = None;
                        continue;
                    }
                    // Erst melden, wenn zwei Bilder gleich sind (höchstens
                    // 300 ms warten, damit lange Ausgaben nicht stumm bleiben).
                    let settle = pending.as_ref() == Some(&s) || waited >= 10;
                    // Nur Cursor bewegt oder ein Zeichen getippt: sofort.
                    let quick = reported.as_ref().is_some_and(|r| {
                        r.vt == s.vt
                            && r.rows.len() == s.rows.len()
                            && (0..s.rows.len())
                                .filter(|&y| r.rows[y] != s.rows[y])
                                .all(|y| y == s.cursor.1)
                    });
                    if !(settle || quick) {
                        pending = Some(s);
                        waited += 1;
                        continue;
                    }
                    pending = None;
                    waited = 0;
                    for e in tracker.update(s.clone()) {
                        if tx.send(Input::Event(e)).is_err() {
                            return;
                        }
                    }
                    if let Ok(mut l) = last.lock() {
                        *l = Some(s);
                    }
                }
            })?;
        Ok(())
    }

    fn perform(&mut self, action: &Action) -> Result<(), BoxError> {
        match action {
            // Lesemodus: der ganze Bildschirm ist ein Terminal-Knoten.
            Action::LoadSubtree(id) | Action::ReloadSubtree(id) | Action::LoadChildren(id) => {
                if let (Some(tx), Some(s)) =
                    (&self.tx, self.last.lock().ok().and_then(|l| l.clone()))
                {
                    tx.send(Input::Event(Event::NodeUpdated(
                        Node::new(SCREEN_ID, Role::Terminal, "").with_text(s.text()),
                    )))?;
                    tx.send(Input::Event(Event::SubtreeLoaded(id.clone())))?;
                }
                Ok(())
            }
            Action::TypeText(_) => Err(janus_core::i18n::tr(
                "Diktieren geht in der Textkonsole noch nicht.",
                "Dictation does not work on the text console yet.",
            )
            .into()),
            // Fokus, Aktivieren, Cursor setzen, Lage: gibt es hier nicht.
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(vt: u32, rows: &[&str], cursor: (usize, usize)) -> Screen {
        let cols = 20;
        let mut rows: Vec<Vec<char>> = rows
            .iter()
            .map(|r| {
                let mut v: Vec<char> = r.chars().collect();
                v.resize(cols, ' ');
                v
            })
            .collect();
        // Eine Konsole hat immer gleich viele Zeilen.
        rows.resize(4, vec![' '; cols]);
        Screen { vt, rows, cursor }
    }

    #[test]
    fn vcsa_and_vcsu() {
        // 2 Zeilen, 3 Spalten, Cursor (1,1)
        let mut a = vec![2, 3, 1, 1];
        for c in b"ab cd " {
            a.push(*c);
            a.push(7);
        }
        let (l, c, cur, chars) = parse_vcsa(&a).unwrap();
        assert_eq!((l, c, cur), (2, 3, (1, 1)));
        assert_eq!(chars, b"ab cd ");
        let u: Vec<u8> = "äöü€ x"
            .chars()
            .flat_map(|c| (c as u32).to_le_bytes())
            .collect();
        let rows = parse_vcsu(&u, 3);
        assert_eq!(rows, vec![vec!['ä', 'ö', 'ü'], vec!['€', ' ', 'x']]);
        assert!(parse_vcsa(&[1, 1]).is_none());
    }

    #[test]
    fn first_screen_builds_the_tree() {
        let mut t = Tracker::default();
        let ev = t.update(screen(3, &["Ubuntu 24.04 tty3", "", "login: "], (7, 2)));
        assert!(ev.contains(&Event::FocusChanged(NodeId::new(SCREEN_ID))));
        assert!(ev.iter().any(|e| matches!(e,
            Event::ForegroundChanged { title, .. } if title.ends_with('3'))));
        assert!(ev.iter().any(|e| matches!(e,
            Event::Announcement { text, .. } if text == "login:")));
    }

    #[test]
    fn typing_is_echo_and_output_is_text() {
        let mut t = Tracker::default();
        t.update(screen(2, &["$ "], (2, 0)));
        // Tippen: ein Zeichen kommt dazu.
        let ev = t.update(screen(2, &["$ l"], (3, 0)));
        assert!(ev.contains(&Event::Echo {
            id: NodeId::new(SCREEN_ID),
            text: "l".into()
        }));
        t.update(screen(2, &["$ ls"], (4, 0)));
        // Rücktaste: ein Zeichen fällt weg.
        let ev = t.update(screen(2, &["$ l"], (3, 0)));
        assert!(ev.contains(&Event::Echo {
            id: NodeId::new(SCREEN_ID),
            text: "s".into()
        }));
        t.update(screen(2, &["$ ls"], (4, 0)));
        // Eingabetaste: Ausgabe und neue Eingabeaufforderung.
        let ev = t.update(screen(2, &["$ ls", "brief.txt  musik", "$ "], (2, 2)));
        assert!(ev.contains(&Event::TextInserted {
            id: NodeId::new(SCREEN_ID),
            text: "brief.txt  musik\n$".into()
        }));
        // Tab-Ergänzung: mehrere Zeichen auf einmal.
        let ev = t.update(screen(
            2,
            &["$ ls", "brief.txt  musik", "$ cat brief.txt"],
            (15, 2),
        ));
        assert!(ev
            .iter()
            .any(|e| matches!(e, Event::TextInserted { text, .. } if text == "cat brief.txt")));
    }

    #[test]
    fn scrolling_reads_only_new_lines() {
        let old = screen(1, &["a", "b", "c", "$ seq"], (5, 3));
        let new = screen(1, &["c", "$ seq", "1", "2"], (0, 3));
        assert_eq!(new_output(&old, &new), "1\n2");
    }

    #[test]
    fn cursor_moves_read_char_word_or_line() {
        let mut t = Tracker::default();
        t.update(screen(1, &["eins zwei", "drei"], (0, 0)));
        let caret = |ev: Vec<Event>| {
            ev.into_iter().find_map(|e| match e {
                Event::Caret { unit, text, .. } => Some((unit, text)),
                _ => None,
            })
        };
        assert_eq!(
            caret(t.update(screen(1, &["eins zwei", "drei"], (1, 0)))),
            Some((CaretUnit::Char, "i".into()))
        );
        assert_eq!(
            caret(t.update(screen(1, &["eins zwei", "drei"], (6, 0)))),
            Some((CaretUnit::Word, "zwei".into()))
        );
        assert_eq!(
            caret(t.update(screen(1, &["eins zwei", "drei"], (0, 1)))),
            Some((CaretUnit::Line, "drei".into()))
        );
    }

    #[test]
    fn switching_consoles_announces_the_new_one() {
        let mut t = Tracker::default();
        t.update(screen(1, &["a"], (0, 0)));
        let ev = t.update(screen(4, &["b"], (0, 0)));
        assert!(ev
            .iter()
            .any(|e| matches!(e, Event::ForegroundChanged { title, .. } if title.ends_with('4'))));
    }

    #[test]
    fn braille_line_has_the_cursor() {
        let mut t = Tracker::default();
        t.update(screen(1, &["eins", "$ ls"], (0, 0)));
        let ev = t.update(screen(1, &["eins", "$ ls"], (4, 1)));
        assert!(ev.contains(&Event::BrailleLine {
            id: NodeId::new(SCREEN_ID),
            line: "$ ls".into(),
            cursor: 4,
            start: 5
        }));
    }
}

#[cfg(test)]
mod spoken {
    use super::*;
    use janus_core::{reduce, Effect, State};

    fn screen(rows: &[&str], cursor: (usize, usize)) -> Screen {
        let mut rows: Vec<Vec<char>> = rows
            .iter()
            .map(|r| {
                let mut v: Vec<char> = r.chars().collect();
                v.resize(30, ' ');
                v
            })
            .collect();
        rows.resize(5, vec![' '; 30]);
        Screen {
            vt: 3,
            rows,
            cursor,
        }
    }

    fn say(state: &mut State, t: &mut Tracker, s: Screen) -> Vec<String> {
        t.update(s)
            .into_iter()
            .flat_map(|e| reduce(state, Input::Event(e)))
            .filter_map(|f| match f {
                Effect::Speak { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_janus_says_on_the_console() {
        janus_core::i18n::set_thread_language(Some(Lang::De));
        let mut st = State::new();
        let mut t = Tracker::default();
        let first = say(
            &mut st,
            &mut t,
            screen(&["Ubuntu 24.04 tty3", "", "login: "], (7, 2)),
        );
        eprintln!("Start: {first:?}");
        assert!(first.iter().any(|x| x.contains("Konsole 3")), "{first:?}");
        assert!(first.iter().any(|x| x.contains("login:")), "{first:?}");
        // Terminal = Fokusmodus, damit Tippen ankommt.
        assert!(st.browse.as_ref().map_or(true, |b| b.focus_mode));
        let typed = say(
            &mut st,
            &mut t,
            screen(&["Ubuntu 24.04 tty3", "", "login: w"], (8, 2)),
        );
        eprintln!("Tippen: {typed:?}");
        let out = say(
            &mut st,
            &mut t,
            screen(
                &["Ubuntu 24.04 tty3", "", "login: w", "Password: "],
                (10, 3),
            ),
        );
        eprintln!("Ausgabe: {out:?}");
        assert!(out.iter().any(|x| x.contains("Password:")), "{out:?}");

        // Janus+Strg+Leertaste: ganzer Bildschirm im Lesemodus, vorlesen.
        let mut fx = reduce(&mut st, janus_core::Command::ForceBrowseMode.into());
        let mut spoken = Vec::new();
        for _ in 0..5 {
            let mut next = Vec::new();
            for f in fx {
                match f {
                    Effect::Speak { text, .. } => spoken.push(text),
                    Effect::Platform(Action::LoadSubtree(id) | Action::ReloadSubtree(id)) => {
                        let sc = t.last.clone().unwrap();
                        next.extend(reduce(
                            &mut st,
                            Input::Event(Event::NodeUpdated(
                                Node::new(SCREEN_ID, Role::Terminal, "").with_text(sc.text()),
                            )),
                        ));
                        next.extend(reduce(&mut st, Input::Event(Event::SubtreeLoaded(id))));
                    }
                    _ => {}
                }
            }
            fx = next;
        }
        eprintln!("Alles lesen: {spoken:?}");
        let all = spoken.join(" ");
        assert!(
            all.contains("Ubuntu 24.04 tty3") && all.contains("Password:"),
            "{spoken:?}"
        );
        janus_core::i18n::set_thread_language(None);
    }
}
