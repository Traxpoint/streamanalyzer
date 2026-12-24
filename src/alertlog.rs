//! Analyse-Protokoll des Helfers: eine JSON-Zeile je Ereignis, eine Datei je Tag,
//! höchstens [`KEEP_DAYS`] Tage. Liegt auf dem Client (dort entstehen die Daten).

use crate::analysis::Alert;
use crate::fsutil;
use crate::sync::lk;
use serde::Serialize;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const KEEP_DAYS: u64 = 30;
/// Schutz gegen volle Platten bei Dauerfehlern
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize)]
pub struct Entry<'a> {
    #[serde(flatten)]
    pub alert: &'a Alert,
    pub source: &'a str,
    pub tool: &'a str,
}

const CLEANUP_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

static DIR: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = DIR.set(dir);
    // Protokolle älterer Versionen waren für alle Benutzer des Rechners lesbar
    for e in DIR
        .get()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
    {
        if e.file_name().to_string_lossy().starts_with("analysis-") {
            fsutil::restrict(&e.path());
        }
    }
    // Auch im Dauerbetrieb aufräumen, nicht nur beim Start
    let _ = std::thread::Builder::new()
        .name("log-cleanup".into())
        .spawn(|| loop {
            cleanup();
            std::thread::sleep(CLEANUP_EVERY);
        });
}

/// Entfernt Zugangsdaten aus einer Quell-Adresse, bevor sie ins Protokoll geht:
/// `rtsp://nutzer:passwort@host` → `rtsp://***@host`, `passphrase=…` → `passphrase=***`.
pub fn mask_url(s: &str) -> String {
    let Some((scheme, rest)) = s.split_once("://") else {
        return s.to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    // Bei UDP/RTP steht vor dem @ die Absender-Adresse (Multicast), kein Zugang
    let multicast = ["udp", "rtp"]
        .iter()
        .any(|x| scheme.trim().eq_ignore_ascii_case(x));
    let authority = match authority.rsplit_once('@') {
        Some((user, host)) if !user.is_empty() && !multicast => format!("***@{host}"),
        _ => authority.to_string(),
    };
    let tail = match tail.split_once('?') {
        None => tail.to_string(),
        Some((path, query)) => {
            let query: Vec<String> = query
                .split('&')
                .map(|kv| match kv.split_once('=') {
                    Some((k, _)) if is_secret_key(k) => format!("{k}=***"),
                    _ => kv.to_string(),
                })
                .collect();
            format!("{path}?{}", query.join("&"))
        }
    };
    format!("{scheme}://{authority}{tail}")
}

fn is_secret_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    [
        "pass", "pwd", "secret", "token", "key", "auth", "sig", "streamid",
    ]
    .iter()
    .any(|x| k.contains(x))
}

/// Tag (UTC) als JJJJ-MM-TT aus Unix-Millisekunden
pub fn day(ts_ms: u64) -> String {
    let days = (ts_ms / 86_400_000) as i64;
    // Algorithmus von Howard Hinnant (civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn write(alert: &Alert, source: &str, tool: &str) {
    if let Ok(v) = serde_json::to_value(Entry {
        alert,
        source: &mask_url(source),
        tool,
    }) {
        write_value(alert.ts, &v);
    }
}

/// Beliebigen Eintrag (JSON-Objekt) in die Tagesdatei schreiben
pub fn write_value(ts_ms: u64, v: &serde_json::Value) {
    let Some(dir) = DIR.get() else { return };
    let path = dir.join(format!("analysis-{}.jsonl", day(ts_ms)));
    let Ok(mut line) = serde_json::to_string(v) else {
        return;
    };
    line.push('\n');
    let _g = lk(&LOCK);
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_FILE_BYTES {
        return;
    }
    if let Ok(mut f) = fsutil::open_append_private(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Liest die Einträge eines Tages (neueste zuletzt), höchstens `limit`.
pub fn read_day(date: &str, limit: usize) -> Vec<serde_json::Value> {
    let Some(dir) = DIR.get() else {
        return Vec::new();
    };
    if date.len() != 10 || !date.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(dir.join(format!("analysis-{date}.jsonl"))) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(limit);
    lines[start..]
        .iter()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub fn days() -> Vec<String> {
    let Some(dir) = DIR.get() else {
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_prefix("analysis-")?
                .strip_suffix(".jsonl")
                .map(str::to_string)
        })
        .collect();
    v.sort();
    v.reverse();
    v
}

fn cleanup() {
    let Some(dir) = DIR.get() else { return };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let limit = std::time::Duration::from_secs(KEEP_DAYS * 86_400);
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|age| age > limit)
            .unwrap_or(false);
        if old && e.file_name().to_string_lossy().starts_with("analysis-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mask_url;

    #[test]
    fn credentials_are_masked() {
        for (url, want) in [
            (
                "rtsp://nutzer:geheim@cam:554/live",
                "rtsp://***@cam:554/live",
            ),
            ("rtsp://u:p@ss@cam/live", "rtsp://***@cam/live"),
            (
                "srt://10.0.0.1:9000?mode=caller&passphrase=geheim&latency=200",
                "srt://10.0.0.1:9000?mode=caller&passphrase=***&latency=200",
            ),
            (
                "https://s/live.m3u8?access_token=geheim",
                "https://s/live.m3u8?access_token=***",
            ),
            ("udp://@239.1.1.1:5000", "udp://@239.1.1.1:5000"),
            (
                "rtp://10.0.0.9@232.1.1.1:5004",
                "rtp://10.0.0.9@232.1.1.1:5004",
            ),
            ("https://s/a@b.ts", "https://s/a@b.ts"),
            ("Kamera Bühne", "Kamera Bühne"),
        ] {
            assert_eq!(mask_url(url), want);
        }
    }

    #[test]
    fn day_format() {
        assert_eq!(super::day(0), "1970-01-01");
        assert_eq!(super::day(1_798_243_200_000), "2026-12-26");
        assert_eq!(super::day(951_782_400_000), "2000-02-29");
    }
}
