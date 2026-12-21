//! Analyse-Protokoll des Helfers: eine JSON-Zeile je Ereignis, eine Datei je Tag,
//! höchstens [`KEEP_DAYS`] Tage. Liegt auf dem Client (dort entstehen die Daten).

use crate::analysis::Alert;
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

static DIR: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = DIR.set(dir);
    cleanup();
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
        source,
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
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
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
    #[test]
    fn day_format() {
        assert_eq!(super::day(0), "1970-01-01");
        assert_eq!(super::day(1_798_243_200_000), "2026-12-26");
        assert_eq!(super::day(951_782_400_000), "2000-02-29");
    }
}
