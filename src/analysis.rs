//! Laufende Stream-Analyse: erkennt Auffälligkeiten aus den Daten, die FFmpeg liefert, und
//! meldet sie als Ereignisse (mit Beginn und Ende), die protokolliert werden.
//!
//! Quellen der Erkenntnisse:
//! * Demuxer: als beschädigt markierte Pakete (`AV_PKT_FLAG_CORRUPT`, bei MPEG-TS u. a.
//!   Continuity-Counter-Fehler), Zeitstempelsprünge, Datenaussetzer, Bitratenabfall.
//! * Decoder (optional, lokal mit FFmpeg): Dekodierfehler, Schwarzbild, Standbild,
//!   Auflösungswechsel, Stille, Übersteuerung.
//!
//! Alles läuft im Helfer auf dem Client; zum Controller gehen höchstens die Ereignisse.

use serde::Serialize;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Grenzwerte (bewusst konservativ, damit nicht jede Szene mit dunklem Bild alarmiert)
pub struct Limits {
    pub black_luma: f64,
    pub black_s: f64,
    pub freeze_diff: f64,
    pub freeze_s: f64,
    pub silence_dbfs: f64,
    pub silence_s: f64,
    pub clip_dbfs: f64,
    pub bitrate_drop: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            black_luma: 20.0,
            black_s: 2.0,
            freeze_diff: 0.4,
            freeze_s: 3.0,
            silence_dbfs: -60.0,
            silence_s: 5.0,
            clip_dbfs: -0.1,
            bitrate_drop: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Alert {
    /// Unix-Zeit in ms
    pub ts: u64,
    pub level: Level,
    /// Maschinenlesbarer Code, z. B. "black", "freeze", "corrupt"
    pub code: &'static str,
    /// "start" | "end" | "event"
    pub phase: &'static str,
    pub message: String,
    pub value: Option<f64>,
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Zustand „dauert an“ mit Beginn/Ende-Meldung
#[derive(Default)]
struct Cond {
    since: Option<f64>,
    active: bool,
}

impl Cond {
    /// Liefert Some(true) beim Beginn, Some(false) beim Ende
    fn update(&mut self, on: bool, now: f64, min_s: f64) -> Option<bool> {
        if on {
            let since = *self.since.get_or_insert(now);
            if !self.active && now - since >= min_s {
                self.active = true;
                return Some(true);
            }
        } else {
            self.since = None;
            if self.active {
                self.active = false;
                return Some(false);
            }
        }
        None
    }
}

pub struct Analyzer {
    pub limits: Limits,
    t0: Instant,
    alerts: Vec<Alert>,
    black: Cond,
    freeze: Cond,
    silence: Cond,
    prev_thumb: Option<Vec<u8>>,
    resolution: Option<(u32, u32)>,
    corrupt_pending: u64,
    decode_pending: u64,
    decode_what: String,
    bitrate_avg: Option<f64>,
    bitrate_low: bool,
    clip_last: f64,
    pub summary: Summary,
}

/// Kennzahlen für Berichte (`analyze`) und die Anzeige
#[derive(Debug, Default, Clone, Serialize)]
pub struct Summary {
    pub packets: u64,
    pub corrupt_packets: u64,
    pub discontinuities: u64,
    pub decode_errors: u64,
    pub black_s: f64,
    pub freeze_s: f64,
    pub silence_s: f64,
    pub clip_events: u64,
    pub video_frames: u64,
    pub audio_peak_dbfs: Option<f64>,
    pub luma_avg: Option<f64>,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new(Limits::default())
    }
}

impl Analyzer {
    pub fn new(limits: Limits) -> Self {
        Analyzer {
            limits,
            t0: Instant::now(),
            alerts: Vec::new(),
            black: Cond::default(),
            freeze: Cond::default(),
            silence: Cond::default(),
            prev_thumb: None,
            resolution: None,
            corrupt_pending: 0,
            decode_pending: 0,
            decode_what: String::new(),
            bitrate_avg: None,
            bitrate_low: false,
            clip_last: -10.0,
            summary: Summary::default(),
        }
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    fn push(
        &mut self,
        level: Level,
        code: &'static str,
        phase: &'static str,
        message: String,
        value: Option<f64>,
    ) {
        self.alerts.push(Alert {
            ts: unix_ms(),
            level,
            code,
            phase,
            message,
            value,
        });
    }

    /// Neue Ereignisse abholen
    pub fn drain(&mut self) -> Vec<Alert> {
        std::mem::take(&mut self.alerts)
    }

    pub fn packet(&mut self, corrupt: bool) {
        self.summary.packets += 1;
        if corrupt {
            // gesammelt, Meldung je Sekunde in tick()
            self.summary.corrupt_packets += 1;
            self.corrupt_pending += 1;
        }
    }

    pub fn discontinuity(&mut self, jump_ms: i64) {
        self.summary.discontinuities += 1;
        self.push(
            Level::Warn,
            "discontinuity",
            "event",
            format!("Zeitstempelsprung um {jump_ms} ms"),
            Some(jump_ms as f64),
        );
    }

    /// Datenaussetzer (vom Wächter-Thread erkannt, weil das Lesen dann blockiert)
    pub fn stall_alert(start: bool, idle_s: f64) -> Alert {
        Alert {
            ts: unix_ms(),
            level: if start { Level::Error } else { Level::Info },
            code: "stall",
            phase: if start { "start" } else { "end" },
            message: if start {
                format!("Keine Daten seit {idle_s:.1} s")
            } else {
                format!("Daten kommen wieder (Aussetzer {idle_s:.1} s)")
            },
            value: Some(idle_s),
        }
    }

    /// Jede Sekunde mit der aktuellen Bitrate aufrufen; meldet auch Gesammeltes
    pub fn tick(&mut self, bitrate_kbps: Option<f64>) {
        if self.corrupt_pending > 0 {
            let n = std::mem::take(&mut self.corrupt_pending);
            self.push(
                Level::Warn,
                "corrupt",
                "event",
                format!("{n} beschädigte Pakete (z. B. Continuity-Counter-Fehler)"),
                Some(n as f64),
            );
        }
        if self.decode_pending > 0 {
            let n = std::mem::take(&mut self.decode_pending);
            let what = self.decode_what.clone();
            self.push(
                Level::Warn,
                "decode",
                "event",
                format!("{n} Dekodierfehler ({what})"),
                Some(n as f64),
            );
        }
        if let Some(br) = bitrate_kbps {
            match self.bitrate_avg {
                None if br > 0.0 => self.bitrate_avg = Some(br),
                Some(avg) => {
                    let low = br < avg * self.limits.bitrate_drop;
                    if low && !self.bitrate_low {
                        self.push(
                            Level::Warn,
                            "bitrate",
                            "start",
                            format!("Bitrate gefallen: {br:.0} kbit/s (Mittel {avg:.0})"),
                            Some(br),
                        );
                    } else if !low && self.bitrate_low {
                        self.push(
                            Level::Info,
                            "bitrate",
                            "end",
                            format!("Bitrate normal: {br:.0} kbit/s"),
                            Some(br),
                        );
                    }
                    self.bitrate_low = low;
                    // gleitendes Mittel nur aus normalen Werten (≈ 30 s)
                    if !low {
                        self.bitrate_avg = Some(avg * 0.967 + br * 0.033);
                    }
                }
                _ => {}
            }
        }
    }

    pub fn decode_error(&mut self, what: &str) {
        self.summary.decode_errors += 1;
        self.decode_pending += 1;
        self.decode_what = what.to_string();
    }

    /// Ein dekodiertes Bild als kleines Graustufenbild (z. B. 64×36, Luma 0..255)
    pub fn video_frame(&mut self, width: u32, height: u32, thumb: &[u8]) {
        let now = self.now();
        self.summary.video_frames += 1;
        if self.resolution != Some((width, height)) {
            if let Some((w, h)) = self.resolution {
                self.push(
                    Level::Info,
                    "resolution",
                    "event",
                    format!("Auflösung geändert: {w}×{h} → {width}×{height}"),
                    None,
                );
            }
            self.resolution = Some((width, height));
        }
        if thumb.is_empty() {
            return;
        }
        let luma = thumb.iter().map(|&v| f64::from(v)).sum::<f64>() / thumb.len() as f64;
        self.summary.luma_avg = Some(luma);
        let fps_dt = 1.0 / 25.0;
        match self
            .black
            .update(luma < self.limits.black_luma, now, self.limits.black_s)
        {
            Some(true) => self.push(
                Level::Error,
                "black",
                "start",
                format!("Schwarzbild (Helligkeit {luma:.0})"),
                Some(luma),
            ),
            Some(false) => self.push(
                Level::Info,
                "black",
                "end",
                "Bild wieder vorhanden".into(),
                Some(luma),
            ),
            None => {}
        }
        if self.black.active {
            self.summary.black_s += fps_dt;
        }
        // Standbild: mittlere absolute Differenz zum Vorbild (schwarz zählt nicht doppelt)
        if let Some(prev) = &self.prev_thumb {
            if prev.len() == thumb.len() {
                let diff = prev
                    .iter()
                    .zip(thumb)
                    .map(|(a, b)| f64::from(a.abs_diff(*b)))
                    .sum::<f64>()
                    / thumb.len() as f64;
                let frozen = diff < self.limits.freeze_diff && !self.black.active;
                match self.freeze.update(frozen, now, self.limits.freeze_s) {
                    Some(true) => self.push(
                        Level::Error,
                        "freeze",
                        "start",
                        "Standbild".into(),
                        Some(diff),
                    ),
                    Some(false) => self.push(
                        Level::Info,
                        "freeze",
                        "end",
                        "Bild bewegt sich wieder".into(),
                        Some(diff),
                    ),
                    None => {}
                }
                if self.freeze.active {
                    self.summary.freeze_s += fps_dt;
                }
            }
        }
        self.prev_thumb = Some(thumb.to_vec());
    }

    /// Audio-Pegel eines Blocks (Spitze über alle Kanäle, linear 0..1) und Dauer in s
    pub fn audio_block(&mut self, peak: f32, dur_s: f64) {
        let now = self.now();
        let dbfs = if peak > 0.0 {
            20.0 * f64::from(peak).log10()
        } else {
            -120.0
        };
        self.summary.audio_peak_dbfs =
            Some(self.summary.audio_peak_dbfs.map_or(dbfs, |p| p.max(dbfs)));
        match self
            .silence
            .update(dbfs < self.limits.silence_dbfs, now, self.limits.silence_s)
        {
            Some(true) => self.push(
                Level::Warn,
                "silence",
                "start",
                format!("Stille (Pegel {dbfs:.0} dBFS)"),
                Some(dbfs),
            ),
            Some(false) => self.push(
                Level::Info,
                "silence",
                "end",
                "Ton wieder vorhanden".into(),
                Some(dbfs),
            ),
            None => {}
        }
        if self.silence.active {
            self.summary.silence_s += dur_s;
        }
        if dbfs >= self.limits.clip_dbfs {
            self.summary.clip_events += 1;
            if now - self.clip_last >= 5.0 {
                self.clip_last = now;
                self.push(
                    Level::Warn,
                    "clipping",
                    "event",
                    format!("Übersteuerung ({dbfs:.1} dBFS)"),
                    Some(dbfs),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast() -> Analyzer {
        Analyzer::new(Limits {
            black_s: 0.0,
            freeze_s: 0.0,
            silence_s: 0.0,
            ..Limits::default()
        })
    }

    #[test]
    fn black_and_recovery() {
        let mut a = fast();
        a.video_frame(1920, 1080, &[5u8; 64]);
        a.video_frame(1920, 1080, &[120u8; 64]);
        let codes: Vec<_> = a.drain().iter().map(|x| (x.code, x.phase)).collect();
        assert_eq!(codes, vec![("black", "start"), ("black", "end")]);
    }

    #[test]
    fn freeze_detection_ignores_black() {
        let mut a = fast();
        let img: Vec<u8> = (0..64).map(|i| (i * 3) as u8 + 40).collect();
        a.video_frame(1280, 720, &img);
        a.video_frame(1280, 720, &img);
        assert!(a
            .drain()
            .iter()
            .any(|x| x.code == "freeze" && x.phase == "start"));
        let mut b = fast();
        b.video_frame(1280, 720, &[0u8; 64]);
        b.video_frame(1280, 720, &[0u8; 64]);
        assert!(!b.drain().iter().any(|x| x.code == "freeze"));
    }

    #[test]
    fn silence_and_clipping() {
        let mut a = fast();
        a.audio_block(0.0, 0.02);
        a.audio_block(1.0, 0.02);
        let codes: Vec<_> = a.drain().iter().map(|x| (x.code, x.phase)).collect();
        assert_eq!(
            codes,
            vec![
                ("silence", "start"),
                ("silence", "end"),
                ("clipping", "event")
            ]
        );
    }

    #[test]
    fn resolution_change_and_corrupt() {
        let mut a = fast();
        a.video_frame(1920, 1080, &[]);
        a.video_frame(1280, 720, &[]);
        a.packet(true);
        a.tick(None);
        let codes: Vec<_> = a.drain().iter().map(|x| x.code).collect();
        assert_eq!(codes, vec!["resolution", "corrupt"]);
    }

    #[test]
    fn bitrate_drop() {
        let mut a = fast();
        a.packet(false);
        a.tick(Some(8000.0));
        a.tick(Some(1000.0));
        a.tick(Some(8000.0));
        let codes: Vec<_> = a.drain().iter().map(|x| (x.code, x.phase)).collect();
        assert_eq!(codes, vec![("bitrate", "start"), ("bitrate", "end")]);
    }
}
