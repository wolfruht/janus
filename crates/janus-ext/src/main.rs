//! janus-ext: Erweiterungen für Janus anlegen, bauen, ausprobieren,
//! installieren und verwalten – ähnlich dem Script Manager von NVDA, aber im
//! Terminal und damit für jeden Screenreader lesbar.
//!
//! janus-ext: create, build, try, install and manage Janus extensions.

use janus_core::extension::{self, janus_owns, key_text, parse_key, valid_id, KeyCombo, Manifest};
use janus_core::i18n::{language, set_language, tr, Lang};
use janus_core::json::Json;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;

// ───────────────────────────── Eingabe ─────────────────────────────

struct Ui {
    yes: bool,
    lines: Box<dyn Iterator<Item = String>>,
}

impl Ui {
    fn ask(&mut self, question: &str, default: &str) -> String {
        if default.is_empty() {
            print!("{question} ");
        } else {
            print!("{question} [{default}] ");
        }
        let _ = std::io::stdout().flush();
        let answer = self.lines.next().unwrap_or_default();
        println!();
        let a = answer.trim();
        if a.is_empty() {
            default.to_string()
        } else {
            a.to_string()
        }
    }

    fn yes_no(&mut self, question: &str, default_yes: bool) -> bool {
        if self.yes {
            return true;
        }
        let hint = match (language(), default_yes) {
            (Lang::De, true) => "J/n",
            (Lang::De, false) => "j/N",
            (Lang::En, true) => "Y/n",
            (Lang::En, false) => "y/N",
        };
        let a = self.ask(&format!("{question} ({hint})"), "").to_lowercase();
        if a.is_empty() {
            return default_yes;
        }
        matches!(a.as_str(), "j" | "ja" | "y" | "yes")
    }
}

fn de_en(de: String, en: String) -> String {
    match language() {
        Lang::De => de,
        Lang::En => en,
    }
}

// ───────────────────────────── Orte ─────────────────────────────

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Hier legt `janus-ext new` die Projekte an.
fn projects_dir() -> PathBuf {
    std::env::var_os("JANUS_EXT_PROJECTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("janus-extensions"))
}

/// Der Quellcode von Janus mit dem Hilfspaket janus-extension (Paket:
/// /usr/share/janus/source, Projektordner beim Entwickeln).
fn janus_source() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(s) = std::env::var_os("JANUS_SOURCE") {
        c.push(PathBuf::from(s));
    }
    if let Ok(exe) = std::env::current_exe() {
        // target/release/janus-ext → Projektordner; /usr/bin → /usr/share/janus/source
        for a in exe.ancestors().skip(1).take(4) {
            c.push(a.to_path_buf());
            c.push(a.join("share/janus/source"));
        }
    }
    c.push(home().join("rust-screenreader/janus"));
    c.push(PathBuf::from("/usr/local/share/janus/source"));
    c.push(PathBuf::from("/usr/share/janus/source"));
    c.into_iter()
        .find(|d| d.join("crates/janus-extension/Cargo.toml").is_file())
        .and_then(|d| d.canonicalize().ok())
}

fn find_cargo() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|d| d.join("cargo"))
        .chain(std::iter::once(home().join(".cargo/bin/cargo")))
        .find(|p| p.is_file())
}

/// Ordner zu einer Angabe: Pfad, oder Kennung (Projekt, dann installiert).
fn resolve(spec: &str) -> Res<PathBuf> {
    let p = PathBuf::from(spec);
    if p.join("extension.ini").is_file() {
        return Ok(p);
    }
    let proj = projects_dir().join(spec);
    if proj.join("extension.ini").is_file() {
        return Ok(proj);
    }
    for (dir, m) in extension::discover() {
        if m.as_ref().map(|m| m.id == spec).unwrap_or(false) {
            return Ok(dir);
        }
    }
    Err(de_en(
        format!("Keine Erweiterung gefunden: {spec}"),
        format!("No extension found: {spec}"),
    ))
}

fn manifest(dir: &Path) -> Res<Manifest> {
    let t = std::fs::read_to_string(dir.join("extension.ini"))
        .map_err(|e| format!("{}: {e}", dir.join("extension.ini").display()))?;
    Manifest::parse(&t).map_err(|e| format!("extension.ini: {e}"))
}

/// Janus (falls es läuft) die Erweiterungen neu laden lassen.
fn reload_janus() {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("janus")))
        .filter(|p| p.is_file());
    let janus = sibling.unwrap_or_else(|| PathBuf::from("janus"));
    let ok = Command::new(janus)
        .args(["--send", "reload-extensions"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!(
            "{}",
            tr(
                "Janus lädt die Erweiterungen neu.",
                "Janus reloads the extensions."
            )
        );
    } else {
        println!(
            "{}",
            tr(
                "Janus läuft gerade nicht; beim nächsten Start ist die Erweiterung dabei.",
                "Janus is not running; the extension is there with the next start.",
            )
        );
    }
}

// ───────────────────────────── Tasten ─────────────────────────────

/// Tasten, die installierte Erweiterungen schon haben: (Taste, Erweiterung).
fn used_keys(except: &str) -> Vec<(KeyCombo, String)> {
    let choices = extension::load_choices();
    let mut v = Vec::new();
    for (_, m) in extension::discover() {
        let Ok(m) = m else { continue };
        if m.id == except {
            continue;
        }
        let own = choices
            .get(&m.id)
            .map(|c| c.keys.clone())
            .unwrap_or_default();
        for c in m.ext_commands(&own) {
            if let Some(k) = c.key {
                v.push((k, m.name().to_string()));
            }
        }
    }
    v
}

/// Warum diese Taste nicht geht (oder None, wenn sie frei ist).
fn key_problem(spec: &str, taken: &[(KeyCombo, String)]) -> Option<String> {
    let Some(k) = parse_key(spec) else {
        return Some(
            tr(
                "Das ist keine Janus-Taste. Beispiele: janus+f11, janus+shift+f11, janus+ctrl+u.",
                "That is not a Janus key. Examples: janus+f11, janus+shift+f11, janus+ctrl+u.",
            )
            .into(),
        );
    };
    if janus_owns(&k).is_some() {
        return Some(de_en(
            format!("{} gehört schon Janus.", key_text(&k)),
            format!("{} already belongs to Janus.", key_text(&k)),
        ));
    }
    if let Some((_, who)) = taken.iter().find(|(t, _)| *t == k) {
        return Some(de_en(
            format!("{} gehört schon der Erweiterung {who}.", key_text(&k)),
            format!("{} already belongs to the extension {who}.", key_text(&k)),
        ));
    }
    None
}

fn suggest_key(taken: &[(KeyCombo, String)]) -> String {
    let mut list = Vec::new();
    for f in ["f11", "f10", "f9", "f8", "f7", "f6"] {
        for m in ["", "shift+", "ctrl+"] {
            list.push(format!("janus+{m}{f}"));
        }
    }
    list.into_iter()
        .find(|k| key_problem(k, taken).is_none())
        .unwrap_or_default()
}

// ───────────────────────────── Befehle ─────────────────────────────

fn cmd_list() -> Res<()> {
    let choices = extension::load_choices();
    let found = extension::discover();
    if found.is_empty() {
        println!(
            "{}",
            tr(
                "Keine Erweiterungen installiert. Eine neue anlegen: janus-ext new",
                "No extensions installed. Create a new one: janus-ext new",
            )
        );
    }
    for (dir, m) in found {
        match m {
            Ok(m) => {
                let on = choices.get(&m.id).is_some_and(|c| c.enabled);
                let own = choices
                    .get(&m.id)
                    .map(|c| c.keys.clone())
                    .unwrap_or_default();
                let keys: Vec<String> = m
                    .ext_commands(&own)
                    .iter()
                    .map(|c| match c.key {
                        Some(k) => format!("{}: {}", key_text(&k), c.description),
                        None => format!("{} ({})", c.description, tr("ohne Taste", "no key")),
                    })
                    .collect();
                println!(
                    "{} {} – {} – {}{}",
                    m.id,
                    m.version,
                    m.name(),
                    if on { tr("an", "on") } else { tr("aus", "off") },
                    if keys.is_empty() {
                        String::new()
                    } else {
                        format!(" – {}", keys.join(", "))
                    }
                );
                println!("    {}", dir.display());
            }
            Err(e) => println!("{}: {e}", dir.display()),
        }
    }
    Ok(())
}

/// Einschalten mit Rückfrage zu den Rechten.
fn enable(ui: &mut Ui, m: &Manifest) -> Res<bool> {
    println!();
    println!(
        "{} {} {}{}",
        m.name(),
        m.version,
        if m.author.is_empty() {
            ""
        } else {
            tr("von ", "by ")
        },
        m.author
    );
    if !m.description().is_empty() {
        println!("{}", m.description());
    }
    println!("{}", m.permission_text());
    println!(
        "{}",
        tr(
            "Hinweis: Eine Erweiterung ist ein Programm mit deinen Rechten. Nur aus vertrauenswürdiger Quelle einschalten.",
            "Note: an extension is a program with your rights. Only switch on extensions from a trustworthy source.",
        )
    );
    if !ui.yes_no(tr("Einschalten?", "Switch on?"), true) {
        return Ok(false);
    }
    let mut c = extension::load_choices();
    let x = c.get_mut(&m.id);
    x.enabled = true;
    x.granted = m.events.clone();
    extension::save_choices(&c).map_err(|e| e.to_string())?;
    Ok(true)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else {
            std::fs::copy(&p, &t)?;
        }
    }
    Ok(())
}

/// In den eigenen Erweiterungs-Ordner kopieren: extension.ini, das
/// Programm, locale/ und sounds/ (keinen Quellcode).
fn install_files(src: &Path, program: &Path, m: &Manifest) -> Res<PathBuf> {
    let target = extension::user_dir().ok_or("HOME?")?.join(&m.id);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    std::fs::copy(src.join("extension.ini"), target.join("extension.ini"))
        .map_err(|e| e.to_string())?;
    let dest = target.join(&m.run);
    std::fs::copy(program, &dest).map_err(|e| format!("{}: {e}", program.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
    }
    for sub in ["locale", "sounds"] {
        if src.join(sub).is_dir() {
            copy_dir(&src.join(sub), &target.join(sub)).map_err(|e| e.to_string())?;
        }
    }
    Ok(target)
}

/// Fertiges Programm im Ordner (installiert) oder im Projekt (gebaut).
fn program_in(dir: &Path, m: &Manifest) -> Option<PathBuf> {
    [
        dir.join(&m.run),
        dir.join("target/release").join(&m.run),
        dir.join("target/debug").join(&m.run),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn finish_install(ui: &mut Ui, src: &Path, program: &Path, m: &Manifest) -> Res<()> {
    let target = install_files(src, program, m)?;
    println!(
        "{} {}",
        tr("Installiert in", "Installed in"),
        target.display()
    );
    let already = extension::load_choices()
        .get(&m.id)
        .is_some_and(|c| c.enabled);
    // Wünscht sie neue Rechte, erneut fragen.
    let granted = extension::load_choices()
        .get(&m.id)
        .map(|c| c.granted.clone())
        .unwrap_or_default();
    let new_rights = m.events.iter().any(|e| !granted.contains(e));
    if (!already || new_rights) && !enable(ui, m)? {
        println!(
            "{}{}",
            tr(
                "Bleibt aus. Später: janus-ext enable ",
                "Stays off. Later: janus-ext enable "
            ),
            m.id
        );
        return Ok(());
    }
    reload_janus();
    Ok(())
}

fn cmd_install(ui: &mut Ui, spec: &str) -> Res<()> {
    let path = PathBuf::from(spec);
    let mut _tmp = None;
    let dir = if spec.ends_with(".janus-extension") && path.is_file() {
        let t = std::env::temp_dir().join(format!("janus-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).map_err(|e| e.to_string())?;
        let ok = Command::new("tar")
            .arg("-xzf")
            .arg(&path)
            .arg("-C")
            .arg(&t)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(format!("tar: {spec}"));
        }
        let inner = std::fs::read_dir(&t)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.join("extension.ini").is_file())
            .ok_or("extension.ini?")?;
        _tmp = Some(t);
        inner
    } else {
        resolve(spec)?
    };
    let m = manifest(&dir)?;
    let Some(program) = program_in(&dir, &m) else {
        return Err(de_en(
            format!(
                "Das Programm {} fehlt. Erst bauen: janus-ext build {}",
                m.run,
                dir.display()
            ),
            format!(
                "The program {} is missing. Build it first: janus-ext build {}",
                m.run,
                dir.display()
            ),
        ));
    };
    let r = finish_install(ui, &dir, &program, &m);
    if let Some(t) = _tmp {
        let _ = std::fs::remove_dir_all(t);
    }
    r
}

fn cmd_build(ui: &mut Ui, spec: &str) -> Res<()> {
    let dir = resolve(spec)?;
    let dir = dir.canonicalize().unwrap_or(dir);
    if !dir.join("Cargo.toml").is_file() {
        return Err(de_en(
            format!("Kein Rust-Projekt (Cargo.toml fehlt) in {}", dir.display()),
            format!("No Rust project (Cargo.toml missing) in {}", dir.display()),
        ));
    }
    let m = manifest(&dir)?;
    let cargo = find_cargo().ok_or_else(|| {
        tr(
            "Rust (cargo) ist nicht installiert. Installieren: https://rustup.rs oder sudo apt install cargo",
            "Rust (cargo) is not installed. Install it: https://rustup.rs or sudo apt install cargo",
        )
        .to_string()
    })?;
    println!("{} {} …", tr("Baue", "Building"), m.name());
    let target = dir.join("target");
    let ok = Command::new(cargo)
        .args(["build", "--release", "--quiet"])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &target)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return Err(tr(
            "Bauen fehlgeschlagen (Meldungen siehe oben). Nach dem Ändern: janus-ext build",
            "Building failed (see the messages above). After fixing: janus-ext build",
        )
        .into());
    }
    let program = target.join("release").join(&m.run);
    if !program.is_file() {
        return Err(de_en(
            format!(
                "{} fehlt nach dem Bauen ([[bin]] name in Cargo.toml = run in extension.ini?)",
                program.display()
            ),
            format!(
                "{} is missing after building ([[bin]] name in Cargo.toml = run in extension.ini?)",
                program.display()
            ),
        ));
    }
    println!("{}", tr("Gebaut.", "Built."));
    finish_install(ui, &dir, &program, &m)
}

/// Ohne Janus ausprobieren: Hallo schicken, Befehle schicken, Antworten zeigen.
fn cmd_try(spec: &str, commands: &[String]) -> Res<()> {
    let dir = resolve(spec)?;
    let m = manifest(&dir)?;
    let program = program_in(&dir, &m).ok_or_else(|| {
        de_en(
            format!("Das Programm {} fehlt. Erst bauen: janus-ext build", m.run),
            format!(
                "The program {} is missing. Build it first: janus-ext build",
                m.run
            ),
        )
    })?;
    let names: Vec<String> = if commands.is_empty() {
        m.commands.iter().map(|c| c.name.clone()).collect()
    } else {
        commands.to_vec()
    };
    let mut child = Command::new(&program)
        .current_dir(&dir)
        .env("JANUS_EXTENSION_DIR", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    let mut input = child.stdin.take().expect("piped");
    let out = child.stdout.take().expect("piped");
    let lang = match language() {
        Lang::De => "de",
        Lang::En => "en",
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let send = |input: &mut std::process::ChildStdin, j: Json| {
        let _ = writeln!(input, "{}", j.to_line());
        let _ = input.flush();
    };
    send(
        &mut input,
        Json::obj([
            ("type", Json::str("hello")),
            ("api", Json::Num(1.0)),
            ("ui_language", Json::str(lang)),
        ]),
    );
    let show = |rx: &std::sync::mpsc::Receiver<String>, wait: Duration| {
        let end = Instant::now() + wait;
        while let Ok(l) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            let Ok(j) = Json::parse(&l) else {
                println!(
                    "  {} {l}",
                    tr(
                        "(kein JSON – nie println! benutzen):",
                        "(not JSON – never use println!):"
                    )
                );
                continue;
            };
            match j.text("type") {
                "speak" => println!("  {} {}", tr("sagt:", "says:"), j.text("text")),
                "braille" => println!("  Braille: {}", j.text("text")),
                "sound" => println!("  {} {}", tr("Ton:", "sound:"), j.text("name")),
                "log" => println!("  {} {}", tr("Protokoll:", "log:"), j.text("text")),
                _ => {}
            }
        }
    };
    show(&rx, Duration::from_millis(500));
    for n in &names {
        let c = m.commands.iter().find(|c| c.name == *n);
        let key = c
            .and_then(|c| parse_key(&c.key))
            .map(|k| key_text(&k))
            .unwrap_or_default();
        println!("{} {n} {key}", tr("Befehl", "Command"));
        send(
            &mut input,
            Json::obj([
                ("type", Json::str("command")),
                ("name", Json::str(n.as_str())),
            ]),
        );
        show(&rx, Duration::from_millis(1500));
    }
    send(&mut input, Json::obj([("type", Json::str("shutdown"))]));
    drop(input);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

fn cmd_set(ui: &mut Ui, id: &str, on: bool) -> Res<()> {
    let dir = resolve(id)?;
    let m = manifest(&dir)?;
    if on {
        if enable(ui, &m)? {
            reload_janus();
        }
    } else {
        let mut c = extension::load_choices();
        c.get_mut(&m.id).enabled = false;
        extension::save_choices(&c).map_err(|e| e.to_string())?;
        println!("{} {}", m.name(), tr("ist aus.", "is off."));
        reload_janus();
    }
    Ok(())
}

fn cmd_remove(ui: &mut Ui, id: &str) -> Res<()> {
    let dir = extension::user_dir().ok_or("HOME?")?.join(id);
    if !dir.join("extension.ini").is_file() || !valid_id(id) {
        return Err(de_en(
            format!("Keine eigene Erweiterung {id} installiert (Erweiterungen für alle entfernt der Administrator)."),
            format!("No own extension {id} installed (extensions for all users are removed by the administrator)."),
        ));
    }
    if !ui.yes_no(
        &de_en(format!("{id} entfernen?"), format!("Remove {id}?")),
        false,
    ) {
        return Ok(());
    }
    std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut c = extension::load_choices();
    c.remove(id);
    extension::save_choices(&c).map_err(|e| e.to_string())?;
    println!(
        "{}",
        tr(
            "Entfernt. Der Quellcode in ~/janus-extensions bleibt.",
            "Removed. The source code in ~/janus-extensions stays."
        )
    );
    reload_janus();
    Ok(())
}

fn cmd_edit(ui: &mut Ui, spec: &str) -> Res<()> {
    let dir = resolve(spec)?;
    let main = dir.join("src/main.rs");
    if !main.is_file() {
        return Err(de_en(
            format!(
                "Kein Quellcode in {} – nur Projekte aus janus-ext new lassen sich bearbeiten.",
                dir.display()
            ),
            format!(
                "No source code in {} – only projects from janus-ext new can be edited.",
                dir.display()
            ),
        ));
    }
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "nano".into());
    println!(
        "{} {} {}",
        tr("Öffne", "Opening"),
        main.display(),
        tr(
            "(Tasten und Beschreibungen stehen in extension.ini)",
            "(keys and descriptions are in extension.ini)"
        )
    );
    let _ = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(&main)
        .status();
    if ui.yes_no(
        tr("Jetzt bauen und neu laden?", "Build and reload now?"),
        true,
    ) {
        cmd_build(ui, &dir.to_string_lossy())?;
    }
    Ok(())
}

fn cmd_pack(spec: &str) -> Res<()> {
    let dir = resolve(spec)?;
    let m = manifest(&dir)?;
    let program = program_in(&dir, &m).ok_or("build?")?;
    let stage = std::env::temp_dir().join(format!("janus-pack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    let inner = stage.join(&m.id);
    std::fs::create_dir_all(&inner).map_err(|e| e.to_string())?;
    std::fs::copy(dir.join("extension.ini"), inner.join("extension.ini"))
        .map_err(|e| e.to_string())?;
    std::fs::copy(&program, inner.join(&m.run)).map_err(|e| e.to_string())?;
    for sub in ["locale", "sounds"] {
        if dir.join(sub).is_dir() {
            copy_dir(&dir.join(sub), &inner.join(sub)).map_err(|e| e.to_string())?;
        }
    }
    let file = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join(format!("{}-{}.janus-extension", m.id, m.version));
    let ok = Command::new("tar")
        .arg("-czf")
        .arg(&file)
        .arg("-C")
        .arg(&stage)
        .arg(&m.id)
        .status()
        .is_ok_and(|s| s.success());
    let _ = std::fs::remove_dir_all(&stage);
    if !ok {
        return Err("tar".into());
    }
    println!("{} {}", tr("Gepackt:", "Packed:"), file.display());
    println!(
        "{}",
        tr(
            "Installieren mit: janus-ext install DATEI",
            "Install with: janus-ext install FILE"
        )
    );
    Ok(())
}

// ───────────────────────────── Neu anlegen ─────────────────────────────

/// Was ein Befehl tun soll (Auswahl im Assistenten).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Say(String),
    Shell(String),
    TimeSeconds,
    Week,
    Own,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCommand {
    pub name: String,
    pub description: String,
    pub key: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewExtension {
    pub id: String,
    pub name: String,
    pub description: String,
    pub author: String,
    pub commands: Vec<NewCommand>,
}

/// "Uhrzeit mit Sekunden" → "uhrzeit_mit_sekunden"
pub fn slug(text: &str, sep: char) -> String {
    let mut s = String::new();
    for c in text.to_lowercase().chars() {
        let c = match c {
            'ä' => "ae".to_string(),
            'ö' => "oe".to_string(),
            'ü' => "ue".to_string(),
            'ß' => "ss".to_string(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            _ => sep.to_string(),
        };
        s.push_str(&c);
    }
    let mut out = String::new();
    for c in s.chars() {
        if c == sep && (out.is_empty() || out.ends_with(sep)) {
            continue;
        }
        out.push(c);
    }
    out.trim_end_matches(sep).chars().take(40).collect()
}

fn action_code(a: &Action) -> String {
    match a {
        Action::Say(t) => format!("cx.speak_now({t:?});"),
        Action::Shell(cmd) => format!(
            "let out = cx.run_command({cmd:?});\n                if out.is_empty() {{\n                    let t = cx.tr(\"Keine Ausgabe\", \"No output\");\n                    cx.speak_now(t);\n                }} else {{\n                    cx.speak_now(&out);\n                }}"
        ),
        Action::TimeSeconds => "let t = cx.local_time();\n                let text = format!(\"{}:{:02}:{:02}\", t.hour, t.minute, t.second);\n                cx.speak_now(&text);".into(),
        Action::Week => "let t = cx.local_time();\n                let text = format!(\"{} {}\", cx.tr(\"Kalenderwoche\", \"Calendar week\"), t.iso_week());\n                cx.speak_now(&text);".into(),
        Action::Own => "// Hier eigenen Code schreiben. / Write your own code here.\n                // Beispiele / examples: cx.speak_now(\"…\"); cx.sound(\"edge\");\n                //   let out = cx.run_command(\"date\"); cx.braille(\"…\");\n                let t = cx.tr(\"Noch nicht programmiert\", \"Not programmed yet\");\n                cx.speak_now(t);".into(),
    }
}

/// Die Dateien eines neuen Projekts: (Pfad relativ, Inhalt).
pub fn project_files(x: &NewExtension, source: Option<&Path>) -> Vec<(String, String)> {
    let dep = match source {
        Some(s) => format!(
            "janus-extension = {{ path = {:?} }}",
            s.join("crates/janus-extension").to_string_lossy()
        ),
        None => "# Janus-Quellcode nicht gefunden: Pfad zu crates/janus-extension eintragen.\n# Janus source not found: put the path to crates/janus-extension here.\njanus-extension = { path = \"../janus/crates/janus-extension\" }".into(),
    };
    let cargo = format!(
        "[package]\nname = \"janus-ext-{id}\"\nversion = \"1.0.0\"\nedition = \"2021\"\npublish = false\n\n[[bin]]\nname = \"{id}\"\npath = \"src/main.rs\"\n\n[dependencies]\n{dep}\n\n# Eigenständiges Projekt / standalone project\n[workspace]\n",
        id = x.id
    );
    let mut ini = format!(
        "# {name} – Erweiterung für Janus / extension for Janus (janus-ext new)\n[extension]\nid = {id}\nversion = 1.0.0\napi = 1\nkind = extension\nrun = {id}\nauthor = {author}\nlicense = GPL-3.0-or-later\n\n[name]\nen = {name}\nde = {name}\n\n[description]\nen = {desc}\nde = {desc}\n\n[permissions]\n# focus, foreground – nur, wenn nötig / only if needed\nevents =\n\n[keys]\n",
        id = x.id,
        name = x.name,
        author = x.author,
        desc = x.description
    );
    for c in &x.commands {
        ini.push_str(&format!("{} = {}\n", c.name, c.key));
    }
    ini.push_str("\n[commands]\n");
    for c in &x.commands {
        ini.push_str(&format!(
            "{n}.en = {d}\n{n}.de = {d}\n",
            n = c.name,
            d = c.description
        ));
    }
    let mut arms = String::new();
    for c in &x.commands {
        arms.push_str(&format!(
            "            // {desc} ({key})\n            {name:?} => {{\n                {code}\n            }}\n",
            desc = c.description,
            key = c.key,
            name = c.name,
            code = action_code(&c.action)
        ));
    }
    let main = format!(
        "//! {name} – Erweiterung für Janus, angelegt mit janus-ext new.\n\
         //! {name} – extension for Janus, created with janus-ext new.\n\
         //!\n\
         //! Ändern / change:  janus-ext edit {id}   (danach bauen und neu laden / then build and reload)\n\
         //! Bauen / build:    janus-ext build {id}\n\
         //! Ausprobieren / try without Janus:  janus-ext try {id}\n\
         //! Tasten und Beschreibungen / keys and descriptions: extension.ini\n\
         //!\n\
         //! Wichtig / important: nie println! benutzen (das ist der Draht zu Janus);\n\
         //! eigene Meldungen mit cx.log(\"…\").\n\
         \n\
         use janus_extension::{{Context, Extension}};\n\
         \n\
         struct Ext;\n\
         \n\
         impl Extension for Ext {{\n    \
             fn command(&mut self, cx: &mut Context, name: &str) {{\n        \
                 match name {{\n\
         {arms}            \
                     _ => cx.log(&format!(\"unbekannter Befehl / unknown command: {{name}}\")),\n        \
                 }}\n    \
             }}\n\
         }}\n\
         \n\
         fn main() {{\n    \
             janus_extension::run(Ext);\n\
         }}\n",
        name = x.name,
        id = x.id
    );
    let readme = format!(
        "# {name}\n\n{desc}\n\nErweiterung für Janus / extension for Janus.\n\n\
         * `janus-ext build {id}` – bauen, installieren, Janus lädt neu / build, install, Janus reloads\n\
         * `janus-ext try {id}` – ohne Janus ausprobieren / try without Janus\n\
         * `janus-ext edit {id}` – src/main.rs bearbeiten / edit src/main.rs\n\
         * `janus-ext pack {id}` – als Datei zum Weitergeben / as a file to share\n\n\
         Tasten / keys: `extension.ini`, Abschnitt `[keys]`.\n",
        name = x.name,
        desc = x.description,
        id = x.id
    );
    vec![
        ("Cargo.toml".into(), cargo),
        ("extension.ini".into(), ini),
        ("src/main.rs".into(), main),
        ("README.md".into(), readme),
    ]
}

fn cmd_new(ui: &mut Ui, given: Option<&str>) -> Res<()> {
    println!(
        "{}",
        tr(
            "Neue Erweiterung für Janus. Ich frage Schritt für Schritt; Eingabetaste nimmt den Vorschlag in Klammern.",
            "New extension for Janus. I ask step by step; Enter takes the suggestion in brackets.",
        )
    );
    let name = loop {
        let n = ui.ask(
            tr(
                "Name der Erweiterung (z. B. Wetter):",
                "Name of the extension (e.g. Weather):",
            ),
            given.unwrap_or(""),
        );
        if !n.trim().is_empty() {
            break n;
        }
    };
    let id = loop {
        let id = ui.ask(
            tr(
                "Kennung (klein, ohne Leerzeichen):",
                "Identifier (lower case, no spaces):",
            ),
            &slug(&name, '-'),
        );
        if valid_id(&id) {
            break id;
        }
        println!(
            "{}",
            tr(
                "Nur a bis z, 0 bis 9 und Bindestrich.",
                "Only a to z, 0 to 9 and hyphen."
            )
        );
    };
    let description = ui.ask(
        tr(
            "Was macht sie, in einem Satz?",
            "What does it do, in one sentence?",
        ),
        &name,
    );
    let author = ui.ask(
        tr("Dein Name:", "Your name:"),
        &std::env::var("USER").unwrap_or_default(),
    );
    let mut taken = used_keys(&id);
    let mut commands: Vec<NewCommand> = Vec::new();
    loop {
        println!();
        println!("{} {}", tr("Befehl", "Command"), commands.len() + 1);
        println!(
            "{}",
            tr("Was soll der Befehl tun?", "What should the command do?")
        );
        println!("  1) {}", tr("einen festen Text sagen", "say a fixed text"));
        println!(
            "  2) {}",
            tr(
                "sagen, was ein Terminal-Befehl ausgibt (z. B. date, acpi -b, uptime -p)",
                "say what a terminal command prints (e.g. date, acpi -b, uptime -p)"
            )
        );
        println!(
            "  3) {}",
            tr(
                "die Uhrzeit mit Sekunden sagen",
                "say the time with seconds"
            )
        );
        println!(
            "  4) {}",
            tr("die Kalenderwoche sagen", "say the calendar week")
        );
        println!(
            "  5) {}",
            tr(
                "nichts – ich programmiere es selbst in Rust",
                "nothing – I program it myself in Rust"
            )
        );
        let (action, default_desc) = match ui.ask(tr("Auswahl:", "Choice:"), "1").as_str() {
            "2" => {
                let c = ui.ask(tr("Terminal-Befehl:", "Terminal command:"), "date");
                (Action::Shell(c.clone()), c)
            }
            "3" => (
                Action::TimeSeconds,
                tr("Uhrzeit mit Sekunden", "Time with seconds").to_string(),
            ),
            "4" => (
                Action::Week,
                tr("Kalenderwoche", "Calendar week").to_string(),
            ),
            "5" => (Action::Own, String::new()),
            _ => {
                let t = ui.ask(tr("Text:", "Text:"), &name);
                (Action::Say(t.clone()), t)
            }
        };
        let desc = loop {
            let d = ui.ask(
                tr(
                    "Beschreibung für die Tastaturhilfe:",
                    "Description for the keyboard help:",
                ),
                &default_desc,
            );
            if !d.trim().is_empty() {
                break d;
            }
        };
        let mut cname = slug(&desc, '_');
        if cname.is_empty() || cname.starts_with(|c: char| c.is_ascii_digit()) {
            cname = format!("command_{}", commands.len() + 1);
        }
        while commands.iter().any(|c| c.name == cname) {
            cname.push('2');
        }
        let key = loop {
            let k = ui
                .ask(
                    tr("Taste (z. B. janus+f11):", "Key (e.g. janus+f11):"),
                    &suggest_key(&taken),
                )
                .to_lowercase();
            match key_problem(&k, &taken) {
                None => break k,
                Some(p) => println!("{p}"),
            }
            if ui.yes {
                return Err(tr("Keine freie Taste.", "No free key.").into());
            }
        };
        if let Some(k) = parse_key(&key) {
            taken.push((k, name.clone()));
        }
        commands.push(NewCommand {
            name: cname,
            description: desc,
            key,
            action,
        });
        if !ui.yes_no(
            tr("Noch einen Befehl anlegen?", "Create another command?"),
            false,
        ) {
            break;
        }
    }
    let x = NewExtension {
        id: id.clone(),
        name,
        description,
        author,
        commands,
    };
    let dir = projects_dir().join(&id);
    if dir.exists()
        && !ui.yes_no(
            &de_en(
                format!("{} gibt es schon. Überschreiben?", dir.display()),
                format!("{} already exists. Overwrite?", dir.display()),
            ),
            false,
        )
    {
        return Ok(());
    }
    let source = janus_source();
    for (rel, content) in project_files(&x, source.as_deref()) {
        let p = dir.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, content).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    println!();
    println!("{} {}", tr("Angelegt in", "Created in"), dir.display());
    if source.is_none() {
        println!("{}", tr("Hinweis: Janus-Quellcode nicht gefunden; in Cargo.toml den Pfad zu crates/janus-extension eintragen.", "Note: Janus source not found; put the path to crates/janus-extension into Cargo.toml."));
    }
    println!(
        "{}",
        tr(
            "Den Code ändern: janus-ext edit ",
            "Change the code: janus-ext edit "
        )
        .to_string()
            + &id
    );
    if ui.yes_no(
        tr(
            "Jetzt bauen, einschalten und in Janus laden?",
            "Build, switch on and load into Janus now?",
        ),
        true,
    ) {
        cmd_build(ui, &dir.to_string_lossy())?;
    }
    Ok(())
}

// ───────────────────────────── Start ─────────────────────────────

fn usage() -> &'static str {
    tr(
        "janus-ext – Erweiterungen für Janus

  janus-ext new [NAME]        neue Erweiterung anlegen (fragt Schritt für Schritt)
  janus-ext build [ORDNER|ID] bauen, installieren, Janus lädt neu
  janus-ext try ORDNER|ID [BEFEHL …]  ohne Janus ausprobieren
  janus-ext edit ID           Quellcode bearbeiten, danach bauen
  janus-ext list              installierte Erweiterungen
  janus-ext install ORDNER|DATEI   installieren (.janus-extension oder Ordner)
  janus-ext enable ID         einschalten (fragt nach den Rechten)
  janus-ext disable ID        ausschalten
  janus-ext remove ID         entfernen
  janus-ext pack ORDNER|ID    als Datei zum Weitergeben packen
  -y, --yes                   keine Rückfragen
  -l, --language de|en        Sprache

Deutsche Wörter gehen auch: neu, bauen, testen, bearbeiten, liste,
installieren, einschalten, ausschalten, entfernen, packen.
Projekte liegen in ~/janus-extensions, installierte Erweiterungen in
~/.local/share/janus/extensions.",
        "janus-ext – extensions for Janus

  janus-ext new [NAME]        create a new extension (asks step by step)
  janus-ext build [FOLDER|ID] build, install, Janus reloads
  janus-ext try FOLDER|ID [COMMAND …]  try without Janus
  janus-ext edit ID           edit the source code, then build
  janus-ext list              installed extensions
  janus-ext install FOLDER|FILE    install (.janus-extension or folder)
  janus-ext enable ID         switch on (asks about permissions)
  janus-ext disable ID        switch off
  janus-ext remove ID         remove
  janus-ext pack FOLDER|ID    pack as a file to share
  -y, --yes                   no questions
  -l, --language de|en        language

Projects are in ~/janus-extensions, installed extensions in
~/.local/share/janus/extensions.",
    )
}

fn main() {
    let settings = janus_core::Settings::load();
    set_language(settings.general.language.resolve());
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut yes = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-y" | "--yes" | "--ja" => {
                yes = true;
                args.remove(i);
            }
            "-l" | "--language" | "--sprache" if i + 1 < args.len() => {
                set_language(if args[i + 1].starts_with("de") {
                    Lang::De
                } else {
                    Lang::En
                });
                args.drain(i..i + 2);
            }
            _ => i += 1,
        }
    }
    let stdin = std::io::stdin();
    let mut ui = Ui {
        yes,
        lines: Box::new(
            stdin
                .lock()
                .lines()
                .map_while(Result::ok)
                .collect::<Vec<_>>()
                .into_iter(),
        ),
    };
    // Nicht alles vorab lesen, wenn interaktiv: zeilenweise.
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        ui.lines = Box::new(std::iter::from_fn(|| {
            let mut l = String::new();
            match std::io::stdin().read_line(&mut l) {
                Ok(0) | Err(_) => None,
                Ok(_) => Some(l),
            }
        }));
    }
    let arg = |n: usize| args.get(n).map(String::as_str);
    let res = match arg(0) {
        None | Some("-h" | "--help" | "help" | "hilfe") => {
            println!("{}", usage());
            Ok(())
        }
        Some("new" | "neu") => cmd_new(&mut ui, arg(1)),
        Some("build" | "bauen") => cmd_build(&mut ui, arg(1).unwrap_or(".")),
        Some("try" | "testen") => match arg(1) {
            Some(s) => cmd_try(s, &args[2..]),
            None => Err(usage().into()),
        },
        Some("edit" | "bearbeiten") => match arg(1) {
            Some(s) => cmd_edit(&mut ui, s),
            None => Err(usage().into()),
        },
        Some("list" | "liste" | "ls") => cmd_list(),
        Some("install" | "installieren") => match arg(1) {
            Some(s) => cmd_install(&mut ui, s),
            None => Err(usage().into()),
        },
        Some("enable" | "einschalten" | "an") => match arg(1) {
            Some(s) => cmd_set(&mut ui, s, true),
            None => Err(usage().into()),
        },
        Some("disable" | "ausschalten" | "aus") => match arg(1) {
            Some(s) => cmd_set(&mut ui, s, false),
            None => Err(usage().into()),
        },
        Some("remove" | "entfernen") => match arg(1) {
            Some(s) => cmd_remove(&mut ui, s),
            None => Err(usage().into()),
        },
        Some("pack" | "packen") => cmd_pack(arg(1).unwrap_or(".")),
        Some(other) => Err(de_en(
            format!("Unbekannt: {other}\n\n{}", usage()),
            format!("Unknown: {other}\n\n{}", usage()),
        )),
    };
    if let Err(e) = res {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn slugs() {
        assert_eq!(slug("Uhrzeit mit Sekunden", '_'), "uhrzeit_mit_sekunden");
        assert_eq!(slug("Wetter-Bericht!", '-'), "wetter-bericht");
        assert_eq!(slug("Größe", '_'), "groesse");
        assert_eq!(slug("  ", '_'), "");
    }

    #[test]
    fn keys_are_checked() {
        set_language(Lang::De);
        assert!(key_problem("janus+t", &[])
            .unwrap()
            .contains("gehört schon Janus"));
        assert!(key_problem("ctrl+u", &[]).is_some());
        assert!(key_problem("janus+f11", &[]).is_none());
        let taken = vec![(parse_key("janus+f11").unwrap(), "Uhr".to_string())];
        assert!(key_problem("janus+f11", &taken).unwrap().contains("Uhr"));
        assert_eq!(suggest_key(&taken), "janus+shift+f11");
    }

    #[test]
    fn generated_project_builds_and_answers() {
        // Wird mit dem echten Hilfspaket gebaut: die erzeugte Erweiterung
        // muss übersetzen und auf ihre Befehle antworten.
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let x = NewExtension {
            id: "probe".into(),
            name: "Probe \"Test\"".into(),
            description: "Prüft den Assistenten".into(),
            author: "Test".into(),
            commands: vec![
                NewCommand {
                    name: "say".into(),
                    description: "Text".into(),
                    key: "janus+f10".into(),
                    action: Action::Say("Hallo \"Welt\"\nzwei".into()),
                },
                NewCommand {
                    name: "shell".into(),
                    description: "Befehl".into(),
                    key: "janus+shift+f10".into(),
                    action: Action::Shell("echo vom Terminal".into()),
                },
                NewCommand {
                    name: "seconds".into(),
                    description: "Zeit".into(),
                    key: "janus+ctrl+f10".into(),
                    action: Action::TimeSeconds,
                },
                NewCommand {
                    name: "week".into(),
                    description: "Woche".into(),
                    key: "janus+f9".into(),
                    action: Action::Week,
                },
                NewCommand {
                    name: "own".into(),
                    description: "Eigen".into(),
                    key: "janus+shift+f9".into(),
                    action: Action::Own,
                },
            ],
        };
        let dir = std::env::temp_dir().join(format!("janus-ext-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (rel, content) in project_files(&x, Some(&source)) {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, content).unwrap();
        }
        let m = manifest(&dir).unwrap();
        assert_eq!(m.commands.len(), 5);
        assert_eq!(m.commands[1].key, "janus+shift+f10");
        let status = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "--offline"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .status()
            .unwrap();
        assert!(status.success(), "erzeugtes Projekt baut nicht");
        let bin = dir.join("target/debug/probe");
        let mut child = Command::new(&bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        writeln!(input, r#"{{"type":"hello","api":1,"ui_language":"de"}}"#).unwrap();
        for c in ["say", "shell", "seconds", "week", "own"] {
            writeln!(input, r#"{{"type":"command","name":"{c}"}}"#).unwrap();
        }
        writeln!(input, r#"{{"type":"shutdown"}}"#).unwrap();
        drop(input);
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        child.wait().unwrap();
        let said: Vec<String> = out
            .lines()
            .filter_map(|l| Json::parse(l).ok())
            .filter(|j| j.text("type") == "speak")
            .map(|j| j.text("text").to_string())
            .collect();
        assert_eq!(said.len(), 5, "{out}");
        assert_eq!(said[0], "Hallo \"Welt\"\nzwei");
        assert_eq!(said[1], "vom Terminal");
        assert_eq!(said[2].matches(':').count(), 2);
        assert!(said[3].starts_with("Kalenderwoche "));
        assert_eq!(said[4], "Noch nicht programmiert");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
