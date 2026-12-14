# Mitmachen bei Janus / Contributing to Janus

*English below.*

Danke, dass du Janus verbessern willst! Janus ist ein Screenreader für
blinde und sehbehinderte Menschen. Jede Änderung muss deshalb mit
Sprachausgabe und Braillezeile bedienbar bleiben.

## Bauen und prüfen

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Dieselben Prüfungen laufen bei jedem Pull Request automatisch.

## Regeln

- **Alles in Rust, keine fremden Pakete.** Janus kommt ohne externe Crates
  aus (D-Bus, X11, BrlAPI, JSON und Sprachdateien sind selbst geschrieben).
  Eine neue Abhängigkeit bitte vorher in einem Issue besprechen.
- **Funktionaler Kern.** Logik gehört in `janus-core` als
  `reduce(&mut State, Input) -> Vec<Effect>`, mit Tests. Zugriffe aufs System
  (D-Bus, Dateien, Geräte) gehören in die Backends.
- **Texte.** Quellsprache im Code ist Englisch; Übersetzungen kommen in die
  Sprachdateien (siehe Konzept für Übersetzungen). Ganze Sätze, benannte
  Platzhalter, nie Sätze aus Bruchstücken zusammensetzen.
- **Ausgaben ohne Farben und Symbole**, schlicht und gut vorlesbar.
- **Datenschutz.** Nie Tastenanschläge oder Passwortinhalte protokollieren,
  speichern oder weitergeben.
- **Tests.** Jede Fehlerbehebung bekommt einen Test, der den Fehler zeigt.

## Lizenz

Janus steht unter der GPL-3.0-or-later (`LICENSE`). Mit einem Beitrag
stimmst du zu, dass er unter dieser Lizenz veröffentlicht wird.

---

## English

Thank you for helping! Janus is a screen reader for blind and visually
impaired people, so every change must stay usable with speech and braille.

Build and check with the four commands above; CI runs them on every pull
request.

Rules: everything in Rust without external crates (discuss new dependencies
in an issue first); logic in `janus-core` as a pure reducer with tests, system
access in the backends; source strings in English, translations in the
language files; whole sentences with named placeholders; plain output without
colours; never log or forward keystrokes or password contents; every bug fix
gets a test.

License: GPL-3.0-or-later. By contributing you agree to publish your
contribution under this license.
