//! Optionale MPEG-TS-Prüfung mit TSDuck (`tsp`, BSD-Lizenz) als zweitem Empfänger.
//!
//! TSDuck wird als eigener Prozess gestartet – nicht gelinkt – und hört dieselbe Quelle mit
//! (UDP/RTP mit `--reuse-port`, Multicast tritt der Gruppe zusätzlich bei). Ausgewertet werden
//! die Plugins `continuity` (Continuity-Counter, TR 101 290 1.4) und bei Live-Quellen
//! `pcrverify` (PCR-Jitter, TR 101 290 2.3). Ist `tsp` nicht installiert, entfällt die Prüfung;
//! der eingebaute Analysator und FFmpeg melden weiter.
//!
//! SRT/RTSP/HLS sind Punkt-zu-Punkt: ein zweiter Empfänger würde die Quelle stören, daher dort
//! keine TSDuck-Prüfung (FFmpeg markiert CC-Fehler dort als beschädigte Pakete).

use crate::analysis::{Alert, Level};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn tsp_binary() -> String {
    std::env::var("SA_TSP").unwrap_or_else(|_| "tsp".into())
}

/// Ordner, in dem `tsp` liegt (für die Freigabe in `sandbox`)
pub fn program_dir() -> Option<std::path::PathBuf> {
    let bin = tsp_binary();
    if bin.contains('/') {
        return std::path::Path::new(&bin).parent().map(Into::into);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).find(|d| d.join(&bin).is_file())
}

/// Ist TSDuck installiert? (Ergebnis wird einmal ermittelt)
pub fn available() -> bool {
    static AVAIL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAIL.get_or_init(|| {
        if std::env::var("SA_TSDUCK").as_deref() == Ok("off") {
            return false;
        }
        Command::new(tsp_binary())
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// Eingabe-Argumente für `tsp -I …` aus der Quell-Adresse; None = nicht geeignet.
pub fn input_args(url: &str) -> Option<(Vec<String>, bool)> {
    let url = url.trim();
    if let Some(rest) = url
        .strip_prefix("udp://")
        .or_else(|| url.strip_prefix("rtp://"))
    {
        let (addr, query) = rest.split_once('?').unwrap_or((rest, ""));
        let addr = addr.trim_start_matches('@');
        if addr.is_empty() || addr.starts_with(':') && addr.len() < 2 {
            return None;
        }
        // nur Ziffern, Punkte, Doppelpunkte, Klammern, Buchstaben (Hostnamen)
        if !addr
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".:-[]".contains(c))
        {
            return None;
        }
        let mut args = vec!["-I".into(), "ip".into(), "--reuse-port".into()];
        for kv in query.split('&') {
            if let Some(("localaddr", v)) = kv.split_once('=') {
                if !v.is_empty()
                    && v.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".:".contains(c))
                {
                    args.push("--local-address".into());
                    args.push(v.into());
                }
            }
            if let Some(("sources", v)) = kv.split_once('=') {
                if !v.is_empty()
                    && v.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".:".contains(c))
                {
                    args.push("--source".into());
                    args.push(v.into());
                }
            }
        }
        args.push(addr.into());
        return Some((args, true));
    }
    let path = url.strip_prefix("file://").unwrap_or(url);
    if path.starts_with('/')
        && (path.ends_with(".ts") || path.ends_with(".m2ts") || path.ends_with(".mts"))
    {
        return Some((vec!["-I".into(), "file".into(), path.into()], false));
    }
    None
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Wertet eine Ausgabezeile von `tsp` aus.
pub fn parse_line(line: &str) -> Option<(&'static str, String, Option<f64>)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("* continuity: ") {
        // JSON-Zeile mit Präfix "CC:"
        let json = rest.strip_prefix("CC:")?;
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        let pid = v["pid"].as_u64()?;
        let kind = v["type"].as_str().unwrap_or("error");
        let n = v["packets"].as_u64();
        let msg = match kind {
            "missing" => format!("PID 0x{pid:04X}: {} Pakete fehlen (CC)", n.unwrap_or(0)),
            "duplicate" | "duplicated" => format!("PID 0x{pid:04X}: doppeltes Paket (CC)"),
            other => format!("PID 0x{pid:04X}: Continuity-Fehler ({other})"),
        };
        return Some(("tsduck_cc", msg, n.map(|x| x as f64)));
    }
    if let Some(rest) = line.strip_prefix("* pcrverify: ") {
        // "PID 0x0100 (256), PCR jitter: … = 10,381 micro-seconds = …"
        let us = rest
            .split(" = ")
            .find(|p| p.ends_with("micro-seconds"))
            .and_then(|p| {
                p.trim_end_matches(" micro-seconds")
                    .replace(',', "")
                    .parse::<f64>()
                    .ok()
            });
        if rest.contains("PCR jitter") {
            let pid = rest.split_whitespace().nth(1).unwrap_or("?").to_string();
            return Some((
                "tsduck_pcr",
                format!(
                    "PID {pid}: PCR-Jitter {} µs",
                    us.map(|u| format!("{u:.0}")).unwrap_or_else(|| "?".into())
                ),
                us,
            ));
        }
        return None;
    }
    if let Some(rest) = line
        .strip_prefix("* Error: ")
        .or_else(|| line.strip_prefix("* error: "))
    {
        return Some(("tsduck_error", rest.to_string(), None));
    }
    None
}

pub struct Checker {
    child: Child,
}

impl Drop for Checker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Startet `tsp` für die Quelle; jede Meldung geht an `sink`. Läuft bis `stop` oder Drop.
pub fn start<F>(url: &str, stop: Arc<AtomicBool>, mut sink: F) -> Option<Checker>
where
    F: FnMut(Alert) + Send + 'static,
{
    if !available() {
        return None;
    }
    let (input, live) = input_args(url)?;
    let mut cmd = Command::new(tsp_binary());
    cmd.args(&input)
        .args(["-P", "continuity", "--json-line=CC:"]);
    if live {
        // Netz-Jitter bis 5 ms ist bei IP-Strecken normal (Einstellbar über SA_PCR_JITTER_US)
        let jitter = std::env::var("SA_PCR_JITTER_US")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(5000)
            .to_string();
        cmd.args([
            "-P",
            "pcrverify",
            "--input-synchronous",
            "--jitter-max",
            &jitter,
        ]);
    }
    cmd.args(["-O", "drop"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("TSDuck konnte nicht gestartet werden: {e}");
            return None;
        }
    };
    let stderr = child.stderr.take()?;
    std::thread::Builder::new()
        .name("tsduck".into())
        .spawn(move || {
            // PCR-Meldungen bündeln: höchstens eine je 5 s mit dem größten Wert
            let mut pcr_worst: Option<(String, f64)> = None;
            let mut pcr_last = Instant::now() - Duration::from_secs(10);
            let mut cc_count = 0u64;
            let mut cc_last = Instant::now() - Duration::from_secs(10);
            for line in BufReader::new(stderr).lines() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(line) = line else { break };
                let Some((code, msg, value)) = parse_line(&line) else {
                    continue;
                };
                match code {
                    "tsduck_pcr" => {
                        let v = value.unwrap_or(0.0).abs();
                        if pcr_worst.as_ref().is_none_or(|(_, w)| v > *w) {
                            pcr_worst = Some((msg, v));
                        }
                        if pcr_last.elapsed() >= Duration::from_secs(5) {
                            if let Some((m, v)) = pcr_worst.take() {
                                sink(Alert {
                                    ts: now_ms(),
                                    level: Level::Warn,
                                    code: "tsduck_pcr",
                                    phase: "event",
                                    message: m,
                                    value: Some(v),
                                });
                            }
                            pcr_last = Instant::now();
                        }
                    }
                    "tsduck_cc" => {
                        cc_count += 1;
                        // einzelne Meldungen, bei Dauerfehlern höchstens eine je Sekunde
                        if cc_last.elapsed() >= Duration::from_secs(1) {
                            let message = if cc_count > 1 {
                                format!("{msg} (+{} weitere)", cc_count - 1)
                            } else {
                                msg
                            };
                            sink(Alert {
                                ts: now_ms(),
                                level: Level::Warn,
                                code: "tsduck_cc",
                                phase: "event",
                                message,
                                value,
                            });
                            cc_count = 0;
                            cc_last = Instant::now();
                        }
                    }
                    _ => sink(Alert {
                        ts: now_ms(),
                        level: Level::Error,
                        code,
                        phase: "event",
                        message: msg,
                        value,
                    }),
                }
            }
            // Zurückgehaltenes am Ende noch melden
            if cc_count > 0 {
                sink(Alert {
                    ts: now_ms(),
                    level: Level::Warn,
                    code: "tsduck_cc",
                    phase: "event",
                    message: format!("{cc_count} weitere Continuity-Fehler"),
                    value: Some(cc_count as f64),
                });
            }
            if let Some((m, v)) = pcr_worst.take() {
                sink(Alert {
                    ts: now_ms(),
                    level: Level::Warn,
                    code: "tsduck_pcr",
                    phase: "event",
                    message: m,
                    value: Some(v),
                });
            }
        })
        .ok()?;
    Some(Checker { child })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs() {
        let (a, live) = input_args("udp://@239.1.2.3:5000?localaddr=10.0.0.5").unwrap();
        assert!(live);
        assert_eq!(
            a,
            [
                "-I",
                "ip",
                "--reuse-port",
                "--local-address",
                "10.0.0.5",
                "239.1.2.3:5000"
            ]
        );
        assert!(input_args("srt://1.2.3.4:9000").is_none());
        assert!(input_args("udp://@239.1.2.3:5000;rm -rf").is_none());
        let (f, live) = input_args("/tmp/x.ts").unwrap();
        assert!(!live);
        assert_eq!(f[1], "file");
    }

    #[test]
    fn parse_tsduck_output() {
        let (c, m, v) = parse_line(
            r#"* continuity: CC:{ "index": 500, "packets": 2, "pid": 256, "type": "missing" }"#,
        )
        .unwrap();
        assert_eq!(c, "tsduck_cc");
        assert!(m.contains("0x0100") && m.contains("2 Pakete"));
        assert_eq!(v, Some(2.0));
        let (c, _, v) = parse_line("* pcrverify: PID 0x0100 (256), PCR jitter: -280,305 = 10,381 micro-seconds = 48 packets + 88 bytes + 7 bits (tsp time)").unwrap();
        assert_eq!(c, "tsduck_pcr");
        assert_eq!(v, Some(10381.0));
        assert!(parse_line("irgendwas").is_none());
    }
}
