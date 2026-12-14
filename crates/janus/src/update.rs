//! Janus aktualisieren (`janus --update`, Startmenü „Janus aktualisieren“).
//! Update Janus.
//!
//! 1. Wie ist Janus installiert (Debian-Paket, RPM-Paket, .run) und welche
//!    Version?
//! 2. Neuere Version suchen: im Ordner Downloads (Dateien, die du schon
//!    heruntergeladen hast) und – wenn eingetragen – in den Releases auf
//!    GitHub.
//! 3. Fragen, herunterladen (mit Prüfsumme, wenn das Release eine hat),
//!    mit apt/dnf/zypper bzw. dem .run-Installer installieren.
//! 4. Auf Wunsch Janus neu starten.
//!
//! Ohne fremde Pakete: Für das Internet ruft Janus `curl` auf.

use janus_core::i18n::{language, tr, Lang};
use janus_core::json::Json;
use janus_core::version::{from_file_name, Kind, Version};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Local(PathBuf),
    Online {
        name: String,
        url: String,
        sums: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub kind: Kind,
    pub version: Version,
    pub source: Source,
}

fn de_en(de: String, en: String) -> String {
    match language() {
        Lang::De => de,
        Lang::En => en,
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Deb => tr("Debian-Paket (.deb)", "Debian package (.deb)"),
        Kind::Rpm => tr("RPM-Paket (.rpm)", "RPM package (.rpm)"),
        Kind::Run => tr("Installationsdatei (.run)", "installer (.run)"),
    }
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Wie und in welcher Version ist Janus installiert?
pub fn installed() -> (Kind, Version) {
    // Nur wirklich installiert zählt (nach "dpkg -r" kennt dpkg das Paket noch).
    if let Some(v) = output("dpkg-query", &["-W", "-f=${Status}|${Version}", "janus"])
        .and_then(|o| o.strip_prefix("install ok installed|").map(str::to_string))
        .and_then(|v| Version::parse(&v))
    {
        return (Kind::Deb, v);
    }
    if let Some(v) =
        output("rpm", &["-q", "--qf", "%{VERSION}", "janus"]).and_then(|v| Version::parse(&v))
    {
        return (Kind::Rpm, v);
    }
    let own = Version::parse(env!("CARGO_PKG_VERSION")).expect("eigene Version");
    (Kind::Run, own)
}

/// Der Download-Ordner (aus ~/.config/user-dirs.dirs, sonst ~/Downloads).
pub fn download_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    download_dir_in(&home, &cfg)
}

fn download_dir_in(home: &Path, cfg: &Path) -> PathBuf {
    if let Ok(t) = std::fs::read_to_string(cfg.join("user-dirs.dirs")) {
        for l in t.lines() {
            if let Some(v) = l.trim().strip_prefix("XDG_DOWNLOAD_DIR=") {
                let v = v
                    .trim_matches('"')
                    .replace("$HOME", &home.to_string_lossy());
                let p = PathBuf::from(v);
                if p.is_dir() {
                    return p;
                }
            }
        }
    }
    for name in ["Downloads", "Herunterladen", "Download"] {
        if home.join(name).is_dir() {
            return home.join(name);
        }
    }
    home.join("Downloads")
}

/// Janus-Dateien dieser Art im Ordner Downloads (und im aktuellen Ordner).
pub fn local_candidates(kind: Kind) -> Vec<Candidate> {
    let mut dirs = vec![download_dir()];
    if let Ok(cwd) = std::env::current_dir() {
        if !dirs.contains(&cwd) {
            dirs.push(cwd);
        }
    }
    candidates_in(&dirs, kind)
}

fn candidates_in(dirs: &[PathBuf], kind: Kind) -> Vec<Candidate> {
    let mut out = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some((k, v)) = from_file_name(&name) {
                if k == kind && e.path().is_file() {
                    out.push(Candidate {
                        kind: k,
                        version: v,
                        source: Source::Local(e.path()),
                    });
                }
            }
        }
    }
    out
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let o = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "30",
            "-H",
            "User-Agent: janus-update",
        ])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            de_en(
                format!("curl fehlt ({e}). Installieren: sudo apt install curl"),
                format!("curl is missing ({e}). Install it: sudo apt install curl"),
            )
        })?;
    if o.status.success() {
        Ok(o.stdout)
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// Releases auf GitHub (auch Vorabversionen wie Betas).
pub fn online_candidates(repo: &str, kind: Kind) -> Result<Vec<Candidate>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=15");
    let body = curl(&["-H", "Accept: application/vnd.github+json", &url])?;
    let json = Json::parse(&String::from_utf8_lossy(&body)).map_err(|e| format!("GitHub: {e}"))?;
    Ok(parse_releases(&json, kind))
}

pub fn parse_releases(json: &Json, kind: Kind) -> Vec<Candidate> {
    let mut out = Vec::new();
    for rel in json.as_arr() {
        if rel.get("draft").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        let assets = rel.get("assets").map(Json::as_arr).unwrap_or(&[]);
        let sums = assets
            .iter()
            .find(|a| a.text("name") == "SHA256SUMS")
            .map(|a| a.text("browser_download_url").to_string());
        let tag = Version::parse(rel.text("tag_name"));
        for a in assets {
            let name = a.text("name");
            let url = a.text("browser_download_url");
            if !url.starts_with("https://") {
                continue;
            }
            if let Some((k, v)) = from_file_name(name) {
                if k == kind {
                    out.push(Candidate {
                        kind: k,
                        // Die Marke ist verlässlicher als der Dateiname.
                        version: tag.clone().unwrap_or(v),
                        source: Source::Online {
                            name: name.to_string(),
                            url: url.to_string(),
                            sums: sums.clone(),
                        },
                    });
                }
            }
        }
    }
    out
}

/// Die neueste Version, die neuer als die installierte ist. Bei gleicher
/// Version gewinnt die Datei, die schon da ist.
pub fn newest(current: &Version, cands: Vec<Candidate>) -> Option<Candidate> {
    cands
        .into_iter()
        .filter(|c| c.version > *current)
        .max_by(|a, b| {
            a.version.cmp(&b.version).then_with(|| {
                let local = |c: &Candidate| matches!(c.source, Source::Local(_));
                local(a).cmp(&local(b))
            })
        })
}

/// Für den Start von Janus: Gibt es etwas Neueres? (still, ohne Fragen)
pub fn check_quietly(repo: &str) -> Option<Candidate> {
    let (kind, current) = installed();
    let mut cands = local_candidates(kind);
    if !repo.is_empty() {
        cands.extend(online_candidates(repo, kind).unwrap_or_default());
    }
    newest(&current, cands)
}

/// Ansage beim Start, wenn eine neuere Version bereitliegt.
pub fn start_message(c: &Candidate) -> String {
    let v = c.version.text();
    match (&c.source, language()) {
        (Source::Local(_), Lang::De) => format!(
            "Janus {v} liegt im Ordner Downloads. Aktualisieren: Startmenü, Janus aktualisieren."
        ),
        (Source::Local(_), Lang::En) => {
            format!("Janus {v} is in the Downloads folder. To update: start menu, Janus update.")
        }
        (_, Lang::De) => {
            format!("Janus {v} ist erschienen. Aktualisieren: Startmenü, Janus aktualisieren.")
        }
        (_, Lang::En) => format!("Janus {v} is out. To update: start menu, Janus update."),
    }
}

// ───────────────────────────── Im Terminal ─────────────────────────────

struct Ask {
    yes: bool,
}

impl Ask {
    fn yes_no(&self, q: &str, default_yes: bool) -> bool {
        if self.yes {
            return true;
        }
        let hint = match (language(), default_yes) {
            (Lang::De, true) => "J/n",
            (Lang::De, false) => "j/N",
            (Lang::En, true) => "Y/n",
            (Lang::En, false) => "y/N",
        };
        print!("{q} ({hint}) ");
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        if std::io::stdin().lock().read_line(&mut l).unwrap_or(0) == 0 {
            println!();
            return false;
        }
        let a = l.trim().to_lowercase();
        if a.is_empty() {
            default_yes
        } else {
            matches!(a.as_str(), "j" | "ja" | "y" | "yes")
        }
    }
}

fn sha256(path: &Path) -> Option<String> {
    output("sha256sum", &[&path.to_string_lossy()])
        .and_then(|o| o.split_whitespace().next().map(str::to_string))
}

/// Herunterladen nach Downloads; mit Prüfsumme, wenn es eine gibt.
fn fetch(name: &str, url: &str, sums: Option<&str>) -> Result<PathBuf, String> {
    let dir = download_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Nur einfache Dateinamen (kein Pfad aus dem Netz).
    if name.contains('/') || name.starts_with('.') {
        return Err(format!("Dateiname: {name}"));
    }
    let target = dir.join(name);
    let part = dir.join(format!("{name}.part"));
    println!("{} {name} …", tr("Lade herunter:", "Downloading:"));
    let status = Command::new("curl")
        .args(["-fL", "--progress-bar", "--max-time", "600", "-o"])
        .arg(&part)
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(tr("Herunterladen fehlgeschlagen.", "Download failed.").into());
    }
    match sums {
        Some(sums_url) => {
            let list = curl(&[sums_url])?;
            let list = String::from_utf8_lossy(&list);
            let want = list
                .lines()
                .filter_map(|l| l.split_once(char::is_whitespace))
                .find(|(_, f)| {
                    // GitHub macht aus der Tilde im Dateinamen einen Punkt.
                    let f = f.trim().trim_start_matches('*');
                    f == name || f.replace('~', ".") == name
                })
                .map(|(h, _)| h.trim().to_lowercase());
            let got = sha256(&part);
            match (want, got) {
                (Some(w), Some(g)) if w == g => {
                    println!("{}", tr("Prüfsumme stimmt.", "Checksum is correct."))
                }
                (Some(_), Some(_)) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(tr(
                        "Prüfsumme stimmt NICHT – die Datei wurde gelöscht und nicht installiert.",
                        "Checksum does NOT match – the file was deleted and not installed.",
                    )
                    .into());
                }
                _ => println!(
                    "{}",
                    tr(
                        "Hinweis: Prüfsumme nicht prüfbar.",
                        "Note: checksum could not be checked."
                    )
                ),
            }
        }
        None => println!(
            "{}",
            tr(
                "Hinweis: Dieses Release hat keine Prüfsummen (SHA256SUMS).",
                "Note: this release has no checksums (SHA256SUMS).",
            )
        ),
    }
    std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

fn has(cmd: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
        .unwrap_or(false)
}

/// Installieren; die Paketverwaltung fragt selbst nach dem Passwort.
fn install(kind: Kind, file: &Path) -> Result<(), String> {
    let path = file.canonicalize().map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().to_string();
    let mut cmd = match kind {
        Kind::Deb if has("apt") => {
            let mut c = Command::new("sudo");
            c.args(["apt", "install", "--reinstall", &p]);
            c
        }
        Kind::Deb => {
            let mut c = Command::new("sudo");
            c.args(["dpkg", "-i", &p]);
            c
        }
        Kind::Rpm if has("dnf") => {
            let mut c = Command::new("sudo");
            c.args(["dnf", "install", &p]);
            c
        }
        Kind::Rpm if has("zypper") => {
            let mut c = Command::new("sudo");
            c.args(["zypper", "install", &p]);
            c
        }
        Kind::Rpm => {
            let mut c = Command::new("sudo");
            c.args(["rpm", "-U", &p]);
            c
        }
        // Der .run-Installer fragt selbst (als normaler Benutzer starten).
        Kind::Run => {
            let mut c = Command::new("sh");
            c.arg(&p);
            c
        }
    };
    println!("{} {}", tr("Starte:", "Running:"), {
        let prog = cmd.get_program().to_string_lossy().into_owned();
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        format!("{prog} {}", args.join(" "))
    });
    let st = cmd.status().map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err(tr(
            "Installation nicht abgeschlossen.",
            "Installation not completed.",
        )
        .into())
    }
}

fn janus_running() -> bool {
    output(
        "pgrep",
        &[
            "-u",
            &output("id", &["-u"]).unwrap_or_default(),
            "-x",
            "janus",
        ],
    )
    .is_some()
}

/// Laufendes Janus beenden und das neue starten.
fn restart() {
    let _ = Command::new("janus")
        .args(["--send", "quit-janus"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    for _ in 0..50 {
        if !janus_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let started = Command::new("setsid")
        .arg("janus")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok();
    if started {
        println!("{}", tr("Janus startet neu.", "Janus is restarting."));
    } else {
        println!(
            "{}",
            tr(
                "Bitte Janus selbst starten.",
                "Please start Janus yourself."
            )
        );
    }
}

/// `janus --update [--yes] [--check] [--wait]`. Rückgabe: Exit-Code.
pub fn run(args: &[String]) -> i32 {
    let has_arg = |a: &[&str]| args.iter().any(|x| a.contains(&x.as_str()));
    let ask = Ask {
        yes: has_arg(&["-y", "--yes", "--ja"]),
    };
    let check_only = has_arg(&["--check", "--pruefen", "--prüfen"]);
    let wait = has_arg(&["--wait", "--warten"]);
    let code = run_inner(&ask, check_only);
    if wait {
        print!(
            "{}",
            tr(
                "\nEingabetaste schließt das Fenster. ",
                "\nPress Enter to close the window. "
            )
        );
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        let _ = std::io::stdin().lock().read_line(&mut l);
    }
    code
}

fn run_inner(ask: &Ask, check_only: bool) -> i32 {
    let settings = janus_core::Settings::load();
    println!("{}", tr("Janus aktualisieren", "Update Janus"));
    let (kind, current) = installed();
    println!(
        "{} {} – {}",
        tr("Installiert:", "Installed:"),
        current.text(),
        kind_name(kind)
    );
    let mut cands = local_candidates(kind);
    println!(
        "{} {}",
        tr("Suche in", "Looking in"),
        download_dir().display()
    );
    let repo = settings.update.repository.trim().to_string();
    if repo.is_empty() {
        println!(
            "{}",
            tr(
                "Kein GitHub-Repository eingetragen (Einstellungen, Register Allgemein: keins): nur Downloads.",
                "No GitHub repository set (settings, tab General: none): only Downloads.",
            )
        );
    } else {
        println!("{} github.com/{repo} …", tr("Frage", "Asking"));
        match online_candidates(&repo, kind) {
            Ok(c) => cands.extend(c),
            Err(e) => println!(
                "{} {e}",
                tr("GitHub nicht erreichbar:", "GitHub not reachable:")
            ),
        }
    }
    let Some(best) = newest(&current, cands) else {
        println!(
            "{}",
            de_en(
                format!("Janus ist aktuell ({}).", current.text()),
                format!("Janus is up to date ({}).", current.text()),
            )
        );
        if repo.is_empty() {
            println!(
                "{}",
                tr(
                    "Eine neue Version einfach in den Ordner Downloads laden und hier noch einmal aktualisieren.",
                    "Just download a new version into the Downloads folder and update here again.",
                )
            );
        }
        return 0;
    };
    let from = match &best.source {
        Source::Local(p) => p.display().to_string(),
        Source::Online { name, .. } => format!("GitHub: {name}"),
    };
    println!(
        "{} {} – {from}",
        tr("Neuer:", "Newer:"),
        best.version.text()
    );
    if check_only {
        return 0;
    }
    let q = de_en(
        format!(
            "Janus von {} auf {} aktualisieren?",
            current.text(),
            best.version.text()
        ),
        format!(
            "Update Janus from {} to {}?",
            current.text(),
            best.version.text()
        ),
    );
    if !ask.yes_no(&q, true) {
        println!("{}", tr("Nichts geändert.", "Nothing changed."));
        return 0;
    }
    let file = match &best.source {
        Source::Local(p) => p.clone(),
        Source::Online { name, url, sums } => match fetch(name, url, sums.as_deref()) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        },
    };
    if let Err(e) = install(best.kind, &file) {
        eprintln!("{e}");
        return 1;
    }
    let (_, now) = installed();
    println!(
        "{}",
        de_en(
            format!("Fertig: Janus {} ist installiert.", now.text()),
            format!("Done: Janus {} is installed.", now.text()),
        )
    );
    if ask.yes_no(tr("Janus jetzt neu starten?", "Restart Janus now?"), true) {
        restart();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_from_github() {
        let json = Json::parse(
            r#"[
              {"tag_name":"v1.0.0-beta.13","draft":false,"assets":[
                {"name":"janus_1.0.0.beta.13_amd64.deb","browser_download_url":"https://github.com/w/janus/releases/download/v1.0.0-beta.13/janus_1.0.0.beta.13_amd64.deb"},
                {"name":"janus-1.0.0-beta.13-linux-x86_64.run","browser_download_url":"https://github.com/w/janus/releases/download/v1.0.0-beta.13/janus-1.0.0-beta.13-linux-x86_64.run"},
                {"name":"SHA256SUMS","browser_download_url":"https://github.com/w/janus/releases/download/v1.0.0-beta.13/SHA256SUMS"}]},
              {"tag_name":"v1.0.0-beta.14","draft":true,"assets":[
                {"name":"janus_1.0.0.beta.14_amd64.deb","browser_download_url":"https://x/y.deb"}]},
              {"tag_name":"v1.0.0-beta.12","draft":false,"assets":[
                {"name":"janus_1.0.0.beta.12_amd64.deb","browser_download_url":"http://unsicher/x.deb"}]}
            ]"#,
        )
        .unwrap();
        let c = parse_releases(&json, Kind::Deb);
        assert_eq!(c.len(), 1, "Entwurf und http fallen weg");
        assert_eq!(c[0].version.text(), "1.0.0-beta.13");
        assert!(
            matches!(&c[0].source, Source::Online { sums: Some(s), .. } if s.ends_with("SHA256SUMS"))
        );
        let run = parse_releases(&json, Kind::Run);
        assert_eq!(run.len(), 1);
    }

    #[test]
    fn newest_prefers_newer_and_local() {
        let cur = Version::parse("1.0.0-beta.12").unwrap();
        let c = |v: &str, local: bool| Candidate {
            kind: Kind::Deb,
            version: Version::parse(v).unwrap(),
            source: if local {
                Source::Local(PathBuf::from("/tmp/x.deb"))
            } else {
                Source::Online {
                    name: "x.deb".into(),
                    url: "https://x".into(),
                    sums: None,
                }
            },
        };
        assert_eq!(
            newest(
                &cur,
                vec![c("1.0.0-beta.11", true), c("1.0.0-beta.12", true)]
            ),
            None
        );
        let n = newest(
            &cur,
            vec![c("1.0.0-beta.13", false), c("1.0.0-beta.13", true)],
        )
        .unwrap();
        assert!(matches!(n.source, Source::Local(_)));
        let n = newest(
            &cur,
            vec![c("1.0.0-beta.13", true), c("1.0.0-beta.14", false)],
        )
        .unwrap();
        assert_eq!(n.version.text(), "1.0.0-beta.14");
    }

    #[test]
    fn finds_files_in_downloads() {
        let home = std::env::temp_dir().join(format!("janus-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".config")).unwrap();
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        std::fs::write(
            home.join(".config/user-dirs.dirs"),
            "XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n",
        )
        .unwrap();
        for f in [
            "janus_1.0.0-beta.13_amd64.deb",
            "janus_1.0.0-beta.11_amd64 (1).deb",
            "janus-1.0.0-beta.13-linux-x86_64.run",
            "janus.zip",
        ] {
            std::fs::write(home.join("Downloads").join(f), b"x").unwrap();
        }
        let dl = download_dir_in(&home, &home.join(".config"));
        assert_eq!(dl, home.join("Downloads"));
        let debs = candidates_in(&[dl], Kind::Deb);
        let mut v: Vec<String> = debs.iter().map(|c| c.version.text()).collect();
        v.sort();
        assert_eq!(v, vec!["1.0.0-beta.11", "1.0.0-beta.13"]);
        let _ = std::fs::remove_dir_all(&home);
    }
}
