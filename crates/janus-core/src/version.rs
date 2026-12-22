//! Versionen vergleichen und aus Dateinamen lesen (für den Updater).
//!
//! Janus zählt nach SemVer: `1.0.0-beta.12` < `1.0.0-beta.13` < `1.0.0-rc.1`
//! < `1.0.0`. Pakete schreiben die Vorabversion mit Tilde (`1.0.0~beta.12`),
//! GitHub macht aus der Tilde im Dateinamen einen Punkt
//! (`1.0.0.beta.12`) – alles wird hier gleich behandelt.

use std::cmp::Ordering;

/// Eine Version: Zahlen vorne, Vorabteile hinten (leer = fertige Version).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub core: Vec<u64>,
    pub pre: Vec<String>,
}

const PRE_WORDS: &[&str] = &["alpha", "beta", "rc", "pre"];

impl Version {
    /// "1.0.0-beta.12", "v1.0.0~beta.12", "1.0.0.beta.12" …
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim().trim_start_matches(['v', 'V']);
        let t = t.replace('~', "-");
        // "1.0.0.beta.12" (GitHub) → "1.0.0-beta.12"
        let t = PRE_WORDS.iter().fold(t, |acc, w| {
            acc.replacen(&format!(".{w}"), &format!("-{w}"), 1)
        });
        let (core, pre) = match t.split_once('-') {
            Some((c, p)) => (c, p),
            None => (t.as_str(), ""),
        };
        let core: Vec<u64> = core
            .split('.')
            .map(|p| p.parse().ok())
            .collect::<Option<Vec<u64>>>()?;
        if core.is_empty() || core.len() > 4 {
            return None;
        }
        let pre: Vec<String> = pre
            .split('.')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        if pre
            .iter()
            .any(|p| !p.chars().all(|c| c.is_ascii_alphanumeric()))
        {
            return None;
        }
        Some(Version { core, pre })
    }

    /// So, wie Janus sie anzeigt: "1.0.0-beta.12".
    pub fn text(&self) -> String {
        let core: Vec<String> = self.core.iter().map(u64::to_string).collect();
        if self.pre.is_empty() {
            core.join(".")
        } else {
            format!("{}-{}", core.join("."), self.pre.join("."))
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.core.len().max(other.core.len());
        for i in 0..n {
            let a = self.core.get(i).copied().unwrap_or(0);
            let b = other.core.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        // Fertige Version ist neuer als jede Vorabversion.
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&other.pre) {
            let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                _ => a.cmp(b),
            };
            if o != Ordering::Equal {
                return o;
            }
        }
        self.pre.len().cmp(&other.pre.len())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Art der Installationsdatei.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Deb,
    Rpm,
    Run,
}

/// Janus-Datei am Namen erkennen: (Art, Version). Auch Namen, die der
/// Browser beim zweiten Herunterladen ändert ("… (1).deb").
pub fn from_file_name(name: &str) -> Option<(Kind, Version)> {
    let mut n = name.trim().to_string();
    // "janus_1.0.0-beta.12_amd64 (1).deb" / "…(1).deb"
    for ext in [".deb", ".rpm", ".run"] {
        if let Some(stem) = n.strip_suffix(ext) {
            let stem = stem.trim_end();
            let stem = match stem.rfind('(') {
                Some(i)
                    if stem.ends_with(')')
                        && stem[i + 1..stem.len() - 1]
                            .chars()
                            .all(|c| c.is_ascii_digit()) =>
                {
                    stem[..i].trim_end()
                }
                _ => stem,
            };
            n = format!("{stem}{ext}");
        }
    }
    // Das eigene Paket der Wine-Brücke ist kein Janus.
    if n.starts_with("janus-wine-bridge") {
        return None;
    }
    if let Some(rest) = n
        .strip_prefix("janus_")
        .and_then(|r| r.strip_suffix(".deb"))
    {
        // janus_1.0.0~beta.12_amd64
        let ver = rest.rsplit_once('_').map_or(rest, |(v, _arch)| v);
        return Version::parse(ver).map(|v| (Kind::Deb, v));
    }
    if let Some(rest) = n
        .strip_prefix("janus-")
        .and_then(|r| r.strip_suffix(".rpm"))
    {
        // janus-1.0.0~beta.12-1.x86_64
        let rest = rest.rsplit_once('.').map_or(rest, |(r, _arch)| r);
        let ver = rest.rsplit_once('-').map_or(rest, |(v, _release)| v);
        return Version::parse(ver).map(|v| (Kind::Rpm, v));
    }
    if let Some(rest) = n
        .strip_prefix("janus-")
        .and_then(|r| r.strip_suffix(".run"))
    {
        // janus-1.0.0-beta.12-linux-x86_64
        let ver = rest.split("-linux").next().unwrap_or(rest);
        return Version::parse(ver).map(|v| (Kind::Run, v));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(t: &str) -> Version {
        Version::parse(t).unwrap()
    }

    #[test]
    fn order() {
        assert!(v("1.0.0-beta.9") < v("1.0.0-beta.10"));
        assert!(v("1.0.0-beta.12") < v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.1") < v("1.0.0"));
        assert!(v("1.0.0") < v("1.0.1"));
        assert!(v("0.10.1") < v("1.0.0-beta.1"));
        assert_eq!(v("1.0.0~beta.12"), v("v1.0.0-beta.12"));
        assert_eq!(v("1.0.0.beta.12"), v("1.0.0-beta.12"));
        assert_eq!(v("1.0.0~beta.12").text(), "1.0.0-beta.12");
        assert!(Version::parse("janus").is_none());
        assert!(Version::parse("1.0.0-beta.1;rm").is_none());
    }

    #[test]
    fn file_names() {
        assert_eq!(
            from_file_name("janus_1.0.0-beta.12_amd64.deb"),
            Some((Kind::Deb, v("1.0.0-beta.12")))
        );
        assert_eq!(
            from_file_name("janus_1.0.0~beta.13_amd64 (1).deb"),
            Some((Kind::Deb, v("1.0.0-beta.13")))
        );
        assert_eq!(
            from_file_name("janus_1.0.0.beta.13_amd64.deb"),
            Some((Kind::Deb, v("1.0.0-beta.13")))
        );
        assert_eq!(
            from_file_name("janus-1.0.0~beta.13-1.x86_64.rpm"),
            Some((Kind::Rpm, v("1.0.0-beta.13")))
        );
        assert_eq!(
            from_file_name("janus-1.0.0-beta.13-linux-x86_64.run"),
            Some((Kind::Run, v("1.0.0-beta.13")))
        );
        assert_eq!(from_file_name("janus.zip"), None);
        assert_eq!(from_file_name("janus-ext"), None);
    }

    #[test]
    fn bridge_packages_are_not_janus() {
        assert!(from_file_name("janus-wine-bridge_1.0.0~beta.21_amd64.deb").is_none());
        assert!(from_file_name("janus-wine-bridge-1.0.0~beta.21-1.x86_64.rpm").is_none());
        assert!(from_file_name("janus-wine-bridge-1.0.0-beta.21.exe").is_none());
    }

    #[test]
    fn release_candidates_follow_the_betas() {
        let b = Version::parse("1.0.0-beta.21").unwrap();
        let r1 = Version::parse("1.0.0-rc.1").unwrap();
        let r9 = Version::parse("1.0.0~rc.9").unwrap();
        let f = Version::parse("1.0.0").unwrap();
        assert!(b < r1 && r1 < r9 && r9 < f);
    }
}
