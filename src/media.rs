//! Empfang einer Quelle mit FFmpeg auf dem Client und Weitergabe an den Browser.
//!
//! Läuft ausschließlich im Helfer auf dem PC des Nutzers: die Daten kommen direkt von der
//! Quelle (SRT, RTP, UDP/Multicast, RTSP, HLS, Datei) und gehen über die Loopback-Schnittstelle
//! an den Browser. Grundsatz: so wenig wie möglich anfassen.
//!
//! * Video H.264/HEVC/AV1/VP9 und Audio AAC/Opus/MP3/FLAC werden nur demultiplext und als
//!   komprimierte Pakete weitergegeben; der Browser dekodiert per WebCodecs auf der GPU.
//! * Kann der Browser einen Codec nicht (MPEG-2, AC-3, MP2 …), dekodiert der Helfer lokal mit
//!   FFmpeg (wenn möglich mit Hardware-Beschleunigung) und schickt JPEG-Bilder bzw. PCM.

use crate::analysis::{Alert, Analyzer, Level};
use crate::detail;
use crate::proto::{self, Ctl, Out, StreamInfo};
use crate::{alertlog, tsduck};
use anyhow::{anyhow, bail, Context as _, Result};
use ff::ffi;
use ffmpeg_next as ff;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::Sender;

/// Ohne Daten so lange → Abbruch mit Fehlermeldung
const IDLE_TIMEOUT_MS: u64 = 10_000;
/// Erlaubte Protokolle (FFmpeg protocol_whitelist); kein concat:, pipe:, subfile: …
const NET_PROTOCOLS: &str = "udp,rtp,srt,rist,rtsp,rtsps,tcp,tls,http,https,httpproxy,crypto";
const MAX_JPEG_WIDTH: u32 = 1920;

pub fn init() {
    if let Err(e) = ff::init() {
        tracing::error!("FFmpeg-Initialisierung fehlgeschlagen: {e}");
    }
    // FFmpeg-Meldungen nur bei schweren Fehlern: Dekodierfehler meldet die Analyse selbst
    ff::util::log::set_level(match std::env::var("SA_FFMPEG_LOG").as_deref() {
        Ok("debug") => ff::util::log::Level::Debug,
        Ok("info") => ff::util::log::Level::Info,
        Ok("error") => ff::util::log::Level::Error,
        _ => ff::util::log::Level::Fatal,
    });
}

/// Prüft die Quell-Adresse und liefert die Liste erlaubter Protokolle.
pub fn check_url(url: &str) -> Result<(String, bool)> {
    if url.chars().any(|c| c.is_control()) {
        bail!("ungültige Adresse");
    }
    let url = url.trim();
    if url.is_empty() || url.len() > 2048 {
        bail!("ungültige Adresse");
    }
    let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("udp" | "rtp" | "srt" | "rist" | "rtsp" | "rtsps" | "http" | "https") => {
            Ok((NET_PROTOCOLS.to_string(), false))
        }
        Some("file") => Ok(("file".into(), true)),
        Some(other) => bail!("Protokoll „{other}“ wird nicht unterstützt"),
        None if url.starts_with('/') || url.get(1..3) == Some(":\\") => Ok(("file".into(), true)),
        None => bail!("Adresse braucht ein Schema (udp://, srt://, rtsp://, http://, …)"),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Öffnet eine Quelle; `stop` bricht auch hängende Netzwerkaufrufe ab.
pub fn open(
    url: &str,
    stop: Arc<AtomicBool>,
    last: Arc<AtomicU64>,
) -> Result<ff::format::context::Input> {
    let (protocols, is_file) = check_url(url)?;
    let mut opts = ff::Dictionary::new();
    opts.set("protocol_whitelist", &protocols);
    opts.set("probesize", "5000000");
    opts.set("analyzeduration", "3000000");
    if !is_file {
        opts.set("fflags", "nobuffer");
        opts.set("rw_timeout", "8000000");
        // UDP: großer Puffer, Überläufe nicht als Abbruch werten
        opts.set("buffer_size", "8388608");
        opts.set("fifo_size", "1000000");
        opts.set("overrun_nonfatal", "1");
        // RTSP: Socket-Timeout in µs
        opts.set("timeout", "8000000");
    }
    let path = url.strip_prefix("file://").unwrap_or(url).to_string();
    last.store(now_ms(), Ordering::Relaxed);
    let input = ff::format::input_with_interrupt_and_dictionary(
        &path,
        move || {
            stop.load(Ordering::Relaxed)
                || now_ms().saturating_sub(last.load(Ordering::Relaxed)) > IDLE_TIMEOUT_MS
        },
        opts,
    )
    .map_err(|e| anyhow!("Quelle nicht erreichbar: {e}"))?;
    Ok(input)
}

/// Beschreibt alle Ströme einer geöffneten Quelle (auch für `probe`).
pub fn describe(input: &ff::format::context::Input) -> Vec<StreamInfo> {
    let is_ts = input.format().name() == "mpegts";
    let mut dovi_enhancement = false;
    let mut list: Vec<StreamInfo> = input
        .streams()
        .map(|s| {
            let par = s.parameters();
            // SAFETY: Zeiger aus einem gültigen Stream, nur Lesezugriff
            let p = unsafe { &*par.as_ptr() };
            let id = par.id();
            let kind = match par.medium() {
                ff::media::Type::Video => "video",
                ff::media::Type::Audio => "audio",
                ff::media::Type::Subtitle => "subtitle",
                ff::media::Type::Data => "data",
                _ => "other",
            };
            let fr = s.avg_frame_rate();
            let fps = if fr.denominator() > 0 {
                f64::from(fr.numerator()) / f64::from(fr.denominator())
            } else {
                0.0
            };
            let extradata = extradata(p);
            let is_video = kind == "video";
            dovi_enhancement |= is_video && detail::dovi_enhancement(p);
            // von FFmpeg falsch geraten: auch Abtastrate und Kanäle stimmen dann nicht
            let guessed = is_ts.then(|| detail::ts_codec(id, p.codec_tag)).flatten();
            let known = |v: i32| {
                if guessed.is_some() {
                    0
                } else {
                    v.max(0) as u32
                }
            };
            StreamInfo {
                index: s.index(),
                kind: kind.into(),
                codec: guessed.unwrap_or(id.name()).to_string(),
                webcodec: match guessed {
                    Some(_) => None,
                    None => webcodecs_name(id, p, extradata),
                },
                bit_depth: is_video.then(|| detail::bit_depth(p)).flatten(),
                hdr: is_video.then(|| detail::hdr(p)).flatten().map(Into::into),
                variant: detail::audio_variant(id, p, extradata).map(Into::into),
                unplayable: guessed.is_some(),
                width: p.width.max(0) as u32,
                height: p.height.max(0) as u32,
                fps: (fps * 100.0).round() / 100.0,
                sample_rate: known(p.sample_rate),
                channels: known(p.ch_layout.nb_channels),
                bitrate_kbps: (p.bit_rate / 1000) as u64,
                language: s.metadata().get("language").map(str::to_string),
            }
        })
        .collect();
    if dovi_enhancement {
        for s in list.iter_mut().filter(|s| s.hdr.is_some()) {
            s.hdr = Some("Dolby Vision".into());
        }
    }
    list
}

fn extradata(p: &ffi::AVCodecParameters) -> &[u8] {
    if p.extradata.is_null() || p.extradata_size <= 0 {
        &[]
    } else {
        // SAFETY: FFmpeg garantiert extradata_size gültige Bytes
        unsafe { std::slice::from_raw_parts(p.extradata, p.extradata_size as usize) }
    }
}

/// Codec-Zeichenkette für WebCodecs, falls der Browser den Codec direkt dekodieren kann.
pub fn webcodecs_name(
    id: ff::codec::Id,
    p: &ffi::AVCodecParameters,
    extra: &[u8],
) -> Option<String> {
    use ff::codec::Id;
    match id {
        Id::H264 => {
            // avcC: Profil/Kompatibilität/Level stehen direkt in Byte 1..3
            if extra.len() >= 4 && extra[0] == 1 {
                return Some(format!(
                    "avc1.{:02X}{:02X}{:02X}",
                    extra[1], extra[2], extra[3]
                ));
            }
            let profile = if p.profile > 0 { p.profile & 0xFF } else { 100 };
            let constraint = if p.profile & (1 << 9) != 0 {
                0x40
            } else {
                0x00
            };
            let level = if p.level > 0 { p.level } else { 0x33 };
            Some(format!("avc1.{profile:02X}{constraint:02X}{level:02X}"))
        }
        Id::HEVC => {
            let profile = if p.profile > 0 { p.profile } else { 1 };
            let compat = match profile {
                1 => "6",
                2 => "4",
                _ => "4",
            };
            let level = if p.level > 0 { p.level } else { 153 };
            let tag = if extra.first() == Some(&1) {
                "hvc1"
            } else {
                "hev1"
            };
            Some(format!("{tag}.{profile}.{compat}.L{level}.B0"))
        }
        Id::AV1 => {
            let profile = p.profile.max(0);
            let level = if p.level > 0 { p.level } else { 8 };
            let depth = detail::bit_depth(p).unwrap_or(8);
            Some(format!("av01.{profile}.{level:02}M.{depth:02}"))
        }
        Id::VP9 => Some(vp9_name(detail::pixel(p), p.level)),
        Id::VP8 => Some("vp8".into()),
        Id::AAC if detail::is_usac(p, extra) => Some("mp4a.40.42".into()), // xHE-AAC
        Id::AAC => Some(match p.profile {
            4 => "mp4a.40.5".into(),   // HE-AAC
            28 => "mp4a.40.29".into(), // HE-AACv2
            _ => "mp4a.40.2".into(),
        }),
        Id::OPUS => Some("opus".into()),
        Id::MP3 => Some("mp3".into()),
        Id::FLAC => Some("flac".into()),
        _ => None,
    }
}

/// `vp09.PP.LL.DD` (VP9 in ISO-BMFF). Das Profil folgt aus Bittiefe und Farbabtastung; bei 4:2:2 und
/// 4:4:4 gehören die weiteren Felder dazu (Farbe wie Vorgabe: BT.709, begrenzter Wertebereich).
fn vp9_name(pixel: Option<(u32, u8, u8)>, level: i32) -> String {
    let (depth, cw, ch) = pixel.unwrap_or((8, 1, 1));
    let level = if level > 0 { level } else { 41 };
    let high = if depth > 8 { 2 } else { 0 };
    match (cw, ch) {
        (0, 0) => format!("vp09.{:02}.{level}.{depth:02}.03.01.01.01.00", high + 1),
        (1, 0) => format!("vp09.{:02}.{level}.{depth:02}.02.01.01.01.00", high + 1),
        _ => format!("vp09.{high:02}.{level}.{depth:02}"),
    }
}

/// Eine laufende Wiedergabe: liest Pakete, gibt sie weiter oder dekodiert lokal.
pub struct Session {
    pub url: String,
    pub looping: bool,
    /// Stream-Analyse (Audio immer, Video lokal dekodieren) und TSDuck-Prüfung
    pub analyze: bool,
    pub stop: Arc<AtomicBool>,
    pub tx: Sender<Out>,
    pub ctl: Receiver<Ctl>,
}

#[derive(Default)]
struct Stats {
    bytes: u64,
    video_packets: u64,
    audio_packets: u64,
    corrupt: u64,
    dropped: u64,
    discontinuities: u64,
    keyframes: u64,
    last_key: Option<Instant>,
    gop_s: f64,
}

struct VideoOut {
    index: usize,
    tb: ff::Rational,
    /// Bei Annex-B-Strömen die Parametersätze vor jedes Schlüsselbild setzen
    prefix: Vec<u8>,
    decoder: Option<LocalVideo>,
    /// Browser kann den Codec nicht → Bilder als JPEG schicken
    jpeg: bool,
    need_key: bool,
    last_pts: Option<i64>,
}

struct AudioOut {
    index: usize,
    tb: ff::Rational,
    decoder: Option<ff::decoder::Audio>,
    /// Browser kann den Codec nicht → PCM schicken
    pcm: bool,
}

/// Meldet Ereignisse an Browser und Protokoll (auch aus Neben-Threads).
#[derive(Clone)]
pub struct AlertSink {
    tx: Sender<Out>,
    source: String,
}

impl AlertSink {
    pub fn emit(&self, a: &Alert, tool: &str) {
        alertlog::write(a, &self.source, tool);
        let _ = self.tx.try_send(Out::json(&proto::Event::Alert {
            alert: a.clone(),
            tool: tool.to_string(),
        }));
    }
}

/// Ergebnis eines Durchlaufs
enum Ended {
    Stopped,
    Eof,
}

impl Session {
    pub fn run(mut self) {
        let sink = AlertSink {
            tx: self.tx.clone(),
            source: self.url.clone(),
        };
        let last = Arc::new(AtomicU64::new(now_ms()));
        let _watchdog = self
            .analyze
            .then(|| spawn_watchdog(last.clone(), self.stop.clone(), sink.clone()));
        let _tsduck = if self.analyze {
            let s2 = sink.clone();
            let c = tsduck::start(&self.url, self.stop.clone(), move |a| s2.emit(&a, "tsduck"));
            self.event(&proto::Event::Tools {
                ffmpeg: true,
                tsduck: c.is_some(),
                tsduck_installed: tsduck::available(),
            });
            c
        } else {
            None
        };
        let live = !check_url(&self.url).map(|x| x.1).unwrap_or(false);
        let mut backoff = 1u64;
        loop {
            let started = Instant::now();
            match self.run_once(&last, &sink) {
                Ok(Ended::Stopped) => return,
                Ok(Ended::Eof) => {
                    self.event(&proto::Event::End);
                    return;
                }
                Err(e) => {
                    if self.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let msg = format!("{e:#}");
                    self.event(&proto::Event::Error {
                        message: msg.clone(),
                    });
                    if !live {
                        return;
                    }
                    // Live-Quellen: neu verbinden (Überwachung soll nicht aufgeben)
                    if started.elapsed() > Duration::from_secs(30) {
                        backoff = 1;
                    }
                    if self.analyze {
                        let a = Alert {
                            ts: now_ms(),
                            level: Level::Error,
                            code: "reconnect",
                            phase: "event",
                            message: format!("{msg} – neuer Versuch in {backoff} s"),
                            value: None,
                        };
                        sink.emit(&a, "ffmpeg");
                    }
                    let until = Instant::now() + Duration::from_secs(backoff);
                    while Instant::now() < until {
                        if self.stop.load(Ordering::Relaxed) || self.tx.is_closed() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    backoff = (backoff * 2).min(30);
                }
            }
        }
    }

    fn send(&self, out: Out) -> bool {
        match self.tx.try_send(out) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => false,
            Err(TrySendError::Closed(_)) => {
                self.stop.store(true, Ordering::Relaxed);
                false
            }
        }
    }

    fn event(&self, ev: &proto::Event) {
        // Steuerereignisse nie verwerfen
        if self.tx.blocking_send(Out::json(ev)).is_err() {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    fn run_once(&mut self, last: &Arc<AtomicU64>, sink: &AlertSink) -> Result<Ended> {
        // eigener Zeitgeber für den Verbindungsaufbau: `last` zählt nur echte Pakete (Wächter)
        let io_last = Arc::new(AtomicU64::new(now_ms()));
        let mut input = open(&self.url, self.stop.clone(), io_last.clone())?;
        let streams = describe(&input);
        let is_file = check_url(&self.url)?.1;
        let mut analyzer = Analyzer::default();

        let best_video = input
            .streams()
            .best(ff::media::Type::Video)
            .map(|s| s.index());
        // Falsch erkannte Ströme (z. B. MPEG-H) nicht als MP3 abspielen, lieber eine andere Tonspur
        let playable = |i: &usize| streams.iter().any(|x| x.index == *i && !x.unplayable);
        let best_audio = input
            .streams()
            .best(ff::media::Type::Audio)
            .map(|s| s.index())
            .filter(playable)
            .or_else(|| {
                let other = streams.iter().find(|x| x.kind == "audio" && !x.unplayable);
                other.map(|x| x.index)
            });

        let mut video = match best_video {
            Some(i) => {
                let s = input.stream(i).ok_or_else(|| anyhow!("Videostrom fehlt"))?;
                let par = s.parameters();
                // SAFETY: Lesezugriff auf gültige Parameter
                let p = unsafe { &*par.as_ptr() };
                let extra = extradata(p);
                // nur H.264/HEVC: bei AV1 stünde sonst der av1C-Kopf vor jedem Schlüsselbild (kein Bild)
                let annexb = matches!(par.id(), ff::codec::Id::H264 | ff::codec::Id::HEVC)
                    && !extra.is_empty()
                    && extra[0] != 1;
                let decoder = if self.analyze {
                    LocalVideo::new(s.parameters(), 1280).ok()
                } else {
                    None
                };
                Some(VideoOut {
                    index: i,
                    tb: s.time_base(),
                    prefix: if annexb { extra.to_vec() } else { Vec::new() },
                    decoder,
                    jpeg: false,
                    need_key: true,
                    last_pts: None,
                })
            }
            None => None,
        };
        let mut audio = match best_audio {
            Some(i) => {
                let s = input.stream(i).ok_or_else(|| anyhow!("Audiostrom fehlt"))?;
                let decoder = if self.analyze {
                    open_audio(s.parameters()).ok()
                } else {
                    None
                };
                Some(AudioOut {
                    index: i,
                    tb: s.time_base(),
                    decoder,
                    pcm: false,
                })
            }
            None => None,
        };

        let describe_track = |idx: Option<usize>| -> Option<proto::Track> {
            let i = idx?;
            let s = input.stream(i)?;
            let par = s.parameters();
            // SAFETY: Lesezugriff auf gültige Parameter
            let p = unsafe { &*par.as_ptr() };
            let extra = extradata(p);
            let info = streams.iter().find(|x| x.index == i)?;
            // Beschreibung (avcC/hvcC/AudioSpecificConfig); bei Annex B/ADTS entscheidet der Browser
            let description = (!extra.is_empty() && (extra[0] == 1 || info.kind == "audio"))
                .then(|| proto::b64(extra));
            Some(proto::Track {
                index: i,
                codec: info.codec.clone(),
                webcodec: info.webcodec.clone(),
                description,
                width: info.width,
                height: info.height,
                sample_rate: info.sample_rate,
                channels: info.channels,
            })
        };
        self.event(&proto::Event::Ready {
            format: input.format().name().to_string(),
            format_long: input.format().description().to_string(),
            is_file,
            streams: streams.clone(),
            video: describe_track(best_video),
            audio: describe_track(best_audio),
            analyze: self.analyze,
            hwaccel: video
                .as_ref()
                .and_then(|v| v.decoder.as_ref())
                .map(|d| d.hw_name().to_string()),
        });

        let mut stats = Stats::default();
        let mut stat_tick = Instant::now();
        let mut pace: Option<(Instant, i64)> = None;
        let mut packet = ff::Packet::empty();

        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(Ended::Stopped);
            }
            // Steuerbefehle aus dem Browser
            loop {
                match self.ctl.try_recv() {
                    Ok(Ctl::DecodeVideo { max_width }) => {
                        if let Some(v) = video.as_mut() {
                            if v.decoder.is_none() {
                                let s = input
                                    .stream(v.index)
                                    .ok_or_else(|| anyhow!("Videostrom fehlt"))?;
                                v.decoder = Some(LocalVideo::new(s.parameters(), max_width)?);
                            }
                            if let Some(d) = v.decoder.as_mut() {
                                d.max_width = max_width.clamp(160, MAX_JPEG_WIDTH);
                                v.jpeg = true;
                                v.need_key = true;
                                let hw = d.hw_name().to_string();
                                self.event(&proto::Event::Mode {
                                    video: Some(format!("ffmpeg:{hw}")),
                                    audio: None,
                                });
                            }
                        }
                    }
                    Ok(Ctl::DecodeAudio) => {
                        if let Some(a) = audio.as_mut() {
                            if a.decoder.is_none() {
                                let s = input
                                    .stream(a.index)
                                    .ok_or_else(|| anyhow!("Audiostrom fehlt"))?;
                                a.decoder = Some(open_audio(s.parameters())?);
                            }
                            a.pcm = true;
                            self.event(&proto::Event::Mode {
                                video: None,
                                audio: Some("ffmpeg".into()),
                            });
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(Ended::Stopped),
                }
            }

            match packet.read(&mut input) {
                Ok(()) => {}
                Err(ff::Error::Eof) => {
                    if is_file && self.looping {
                        input.seek(0, ..).context("Zurückspulen")?;
                        pace = None;
                        if let Some(v) = video.as_mut() {
                            v.need_key = true;
                            v.last_pts = None;
                        }
                        continue;
                    }
                    if self.analyze {
                        analyzer.tick(None);
                        for a in analyzer.drain() {
                            sink.emit(&a, "ffmpeg");
                        }
                    }
                    return Ok(Ended::Eof);
                }
                Err(ff::Error::Other { errno }) if errno == libc_eagain() => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) => {
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(Ended::Stopped);
                    }
                    bail!("Lesefehler: {e}");
                }
            }
            last.store(now_ms(), Ordering::Relaxed);
            io_last.store(now_ms(), Ordering::Relaxed);
            stats.bytes += packet.size() as u64;
            if packet.is_corrupt() {
                stats.corrupt += 1;
            }
            let idx = packet.stream();
            let is_av = video.as_ref().is_some_and(|v| v.index == idx)
                || audio.as_ref().is_some_and(|a| a.index == idx);
            if is_av {
                analyzer.packet(packet.is_corrupt());
            }

            if let Some(v) = video.as_mut().filter(|v| v.index == idx) {
                stats.video_packets += 1;
                let pts_us = to_us(packet.pts().or(packet.dts()), v.tb);
                if let (Some(now), Some(prev)) = (pts_us, v.last_pts) {
                    if now < prev - 500_000 || now > prev + 2_000_000 {
                        stats.discontinuities += 1;
                        analyzer.discontinuity((now - prev) / 1000);
                        pace = None;
                    }
                }
                if pts_us.is_some() {
                    v.last_pts = pts_us;
                }
                if packet.is_key() {
                    stats.keyframes += 1;
                    if let Some(k) = stats.last_key {
                        stats.gop_s = k.elapsed().as_secs_f64();
                    }
                    stats.last_key = Some(Instant::now());
                }
                // Dateien in Echtzeit abspielen (Live-Quellen kommen ohnehin in Echtzeit)
                if is_file {
                    if let Some(ts) = pts_us {
                        pace_to(&mut pace, ts, &self.stop);
                    }
                }
                let pts = pts_us.unwrap_or(0);
                if let Some(dec) = v.decoder.as_mut() {
                    let res = dec.decode(&packet, v.jpeg);
                    if res.error {
                        analyzer.decode_error(&dec.codec_name);
                    }
                    for (w, h, thumb) in &res.thumbs {
                        analyzer.video_frame(*w, *h, thumb);
                    }
                    for jpeg in res.jpegs {
                        if !self.send(Out::binary(proto::KIND_JPEG, false, pts, &jpeg)) {
                            stats.dropped += 1;
                        }
                    }
                }
                if !v.jpeg {
                    if let Some(data) = packet.data() {
                        let key = packet.is_key();
                        if v.need_key && !key {
                            stats.dropped += 1;
                        } else {
                            let ok = if key && !v.prefix.is_empty() && !starts_with_param_set(data)
                            {
                                let mut buf = Vec::with_capacity(v.prefix.len() + data.len());
                                buf.extend_from_slice(&v.prefix);
                                buf.extend_from_slice(data);
                                self.send(Out::binary(proto::KIND_VIDEO, true, pts, &buf))
                            } else {
                                self.send(Out::binary(proto::KIND_VIDEO, key, pts, data))
                            };
                            // Browser zu langsam: bis zum nächsten Schlüsselbild verwerfen
                            v.need_key = !ok;
                            if !ok {
                                stats.dropped += 1;
                            }
                        }
                    }
                }
            } else if let Some(a) = audio.as_mut().filter(|a| a.index == idx) {
                stats.audio_packets += 1;
                let pts_us = to_us(packet.pts().or(packet.dts()), a.tb);
                if is_file && video.is_none() {
                    if let Some(ts) = pts_us {
                        pace_to(&mut pace, ts, &self.stop);
                    }
                }
                let pts = pts_us.unwrap_or(0);
                if let Some(dec) = a.decoder.as_mut() {
                    match decode_audio(dec, &packet, a.pcm) {
                        Ok(blocks) => {
                            for b in blocks {
                                analyzer.audio_block(b.peak, b.duration_s);
                                if let Some(pcm) = b.pcm {
                                    if !self.send(Out::binary(proto::KIND_PCM, false, pts, &pcm)) {
                                        stats.dropped += 1;
                                    }
                                }
                            }
                        }
                        Err(()) => analyzer.decode_error("Audio"),
                    }
                }
                if !a.pcm {
                    if let Some(data) = packet.data() {
                        if !self.send(Out::binary(proto::KIND_AUDIO, true, pts, data)) {
                            stats.dropped += 1;
                        }
                    }
                }
            }

            if stat_tick.elapsed() >= Duration::from_secs(1) {
                let secs = stat_tick.elapsed().as_secs_f64();
                stat_tick = Instant::now();
                let kbps = stats.bytes as f64 * 8.0 / secs / 1000.0;
                if self.analyze {
                    analyzer.tick(Some(kbps));
                    for a in analyzer.drain() {
                        sink.emit(&a, "ffmpeg");
                    }
                }
                let ev = proto::Event::Stats {
                    bitrate_kbps: kbps.round() as u64,
                    video_pps: (stats.video_packets as f64 / secs * 10.0).round() / 10.0,
                    audio_pps: (stats.audio_packets as f64 / secs * 10.0).round() / 10.0,
                    corrupt: stats.corrupt,
                    dropped: stats.dropped,
                    discontinuities: stats.discontinuities,
                    keyframes: stats.keyframes,
                    gop_s: (stats.gop_s * 100.0).round() / 100.0,
                    luma: analyzer.summary.luma_avg.map(|l| l.round()),
                    decode_errors: analyzer.summary.decode_errors,
                };
                // Statistik darf bei Rückstau entfallen
                self.send(Out::json(&ev));
                stats.bytes = 0;
                stats.video_packets = 0;
                stats.audio_packets = 0;
            }
        }
    }
}

/// Wächter: das Lesen blockiert bei Aussetzern, daher eigener Thread für die Meldung.
fn spawn_watchdog(
    last: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    sink: AlertSink,
) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("watchdog".into())
        .spawn(move || {
            let mut stalled_since: Option<u64> = None;
            while !stop.load(Ordering::Relaxed) && !sink.tx.is_closed() {
                std::thread::sleep(Duration::from_millis(250));
                let l = last.load(Ordering::Relaxed);
                let idle_ms = now_ms().saturating_sub(l);
                match stalled_since {
                    None if idle_ms >= 2000 => {
                        stalled_since = Some(l);
                        sink.emit(
                            &Analyzer::stall_alert(true, idle_ms as f64 / 1000.0),
                            "ffmpeg",
                        );
                    }
                    Some(s) if l > s => {
                        stalled_since = None;
                        sink.emit(
                            &Analyzer::stall_alert(false, (l - s) as f64 / 1000.0),
                            "ffmpeg",
                        );
                    }
                    _ => {}
                }
            }
        })
        .ok()
}

fn open_audio(params: ff::codec::Parameters) -> Result<ff::decoder::Audio> {
    let ctx = ff::codec::Context::from_parameters(params)?;
    ctx.decoder().audio().context("Audio-Decoder")
}

fn libc_eagain() -> i32 {
    11
}

fn to_us(ts: Option<i64>, tb: ff::Rational) -> Option<i64> {
    let ts = ts?;
    if tb.denominator() == 0 {
        return None;
    }
    Some(
        (i128::from(ts) * 1_000_000 * i128::from(tb.numerator()) / i128::from(tb.denominator()))
            as i64,
    )
}

/// Wartet, bis der Zeitstempel in Echtzeit erreicht ist (für Dateien).
fn pace_to(pace: &mut Option<(Instant, i64)>, ts_us: i64, stop: &AtomicBool) {
    let (start, base) = *pace.get_or_insert((Instant::now(), ts_us));
    let target = ts_us - base;
    if target < -1_000_000 || target > 5_000_000 + start.elapsed().as_micros() as i64 {
        // Sprung: neue Basis
        *pace = Some((Instant::now(), ts_us));
        return;
    }
    loop {
        let ahead = target - start.elapsed().as_micros() as i64;
        if ahead <= 20_000 || stop.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_micros(ahead.min(100_000) as u64));
    }
}

/// Beginnt das Annex-B-Paket schon mit SPS/VPS? Dann nichts voranstellen.
fn starts_with_param_set(data: &[u8]) -> bool {
    let nal = if data.starts_with(&[0, 0, 0, 1]) {
        data.get(4)
    } else if data.starts_with(&[0, 0, 1]) {
        data.get(3)
    } else {
        None
    };
    match nal {
        Some(b) => {
            let h264 = b & 0x1F;
            let hevc = (b >> 1) & 0x3F;
            h264 == 7 || h264 == 9 || hevc == 32 || hevc == 35
        }
        None => false,
    }
}

struct AudioBlock {
    peak: f32,
    duration_s: f64,
    /// Stereo-PCM (f32, verschachtelt) mit 8-Byte-Kopf [u32 Abtastrate][u32 Kanäle]
    pcm: Option<Vec<u8>>,
}

/// Dekodiert Audio lokal: Spitzenpegel für die Analyse, optional PCM für den Browser.
fn decode_audio(
    dec: &mut ff::decoder::Audio,
    pkt: &ff::Packet,
    want_pcm: bool,
) -> Result<Vec<AudioBlock>, ()> {
    let mut out = Vec::new();
    if dec.send_packet(pkt).is_err() {
        return Err(());
    }
    let mut frame = ff::frame::Audio::empty();
    while dec.receive_frame(&mut frame).is_ok() {
        let n = frame.samples();
        let ch = usize::from(frame.channels()).max(1);
        let rate = frame.rate().max(1);
        let mut peak = 0f32;
        let mut pcm = want_pcm.then(|| {
            let mut b = Vec::with_capacity(8 + n * 8);
            b.extend_from_slice(&rate.to_le_bytes());
            b.extend_from_slice(&2u32.to_le_bytes());
            b
        });
        for i in 0..n {
            for c in 0..ch.min(8) {
                peak = peak.max(sample(&frame, c, i, ch).abs());
            }
            if let Some(buf) = pcm.as_mut() {
                let l = sample(&frame, 0, i, ch);
                let r = if ch > 1 { sample(&frame, 1, i, ch) } else { l };
                buf.extend_from_slice(&l.to_le_bytes());
                buf.extend_from_slice(&r.to_le_bytes());
            }
        }
        out.push(AudioBlock {
            peak,
            duration_s: n as f64 / f64::from(rate),
            pcm,
        });
    }
    Ok(out)
}

/// Ein Abtastwert als f32, unabhängig vom Format (planar/verschachtelt, u8 … f64).
fn sample(frame: &ff::frame::Audio, c: usize, i: usize, channels: usize) -> f32 {
    use ff::format::sample::Sample;
    let fmt = frame.format();
    let (plane, idx) = if frame.is_planar() {
        (c, i)
    } else {
        (0, i * channels + c)
    };
    let data = frame.data(plane);
    let get = |size: usize| -> Option<&[u8]> { data.get(idx * size..idx * size + size) };
    match fmt {
        Sample::U8(_) => get(1).map(|b| (f32::from(b[0]) - 128.0) / 128.0),
        Sample::I16(_) => get(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0),
        Sample::I32(_) => {
            get(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0)
        }
        Sample::F32(_) => get(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        Sample::F64(_) => get(8).map(|b| f64::from_le_bytes(b.try_into().unwrap_or([0; 8])) as f32),
        _ => None,
    }
    .unwrap_or(0.0)
}

/// Lokaler Video-Decoder mit optionaler Hardware-Beschleunigung: liefert JPEG für den
/// Browser (Ersatzweg) und kleine Graustufenbilder für die Analyse.
struct LocalVideo {
    dec: ff::decoder::Video,
    hw: Option<&'static str>,
    codec_name: String,
    scaler: Option<(
        ff::format::Pixel,
        u32,
        u32,
        u32,
        u32,
        ff::software::scaling::Context,
    )>,
    thumb_scaler: Option<(ff::format::Pixel, u32, u32, ff::software::scaling::Context)>,
    max_width: u32,
}

#[derive(Default)]
struct Decoded {
    jpegs: Vec<Vec<u8>>,
    /// (Breite, Höhe, 64×36 Luma)
    thumbs: Vec<(u32, u32, Vec<u8>)>,
    error: bool,
}

const THUMB_W: u32 = 64;
const THUMB_H: u32 = 36;

impl LocalVideo {
    fn new(params: ff::codec::Parameters, max_width: u32) -> Result<Self> {
        let mut ctx = ff::codec::Context::from_parameters(params)?;
        let hw = attach_hw(&mut ctx);
        ctx.set_threading(ff::threading::Config {
            kind: ff::threading::Type::Frame,
            count: 0,
        });
        let dec = ctx.decoder().video().context("Video-Decoder")?;
        let codec_name = dec.id().name().to_string();
        Ok(LocalVideo {
            dec,
            hw,
            codec_name,
            scaler: None,
            thumb_scaler: None,
            max_width: max_width.clamp(160, MAX_JPEG_WIDTH),
        })
    }

    fn hw_name(&self) -> &'static str {
        self.hw.unwrap_or("sw")
    }

    fn decode(&mut self, pkt: &ff::Packet, want_jpeg: bool) -> Decoded {
        let mut out = Decoded::default();
        if self.dec.send_packet(pkt).is_err() {
            out.error = true;
            return out;
        }
        let mut frame = ff::frame::Video::empty();
        while self.dec.receive_frame(&mut frame).is_ok() {
            // SAFETY: gültiges Bild; decode_error_flags meldet verdeckte Fehler
            if unsafe { (*frame.as_ptr()).decode_error_flags } != 0 {
                out.error = true;
            }
            let Some(sw) = download_hw(&frame) else {
                out.error = true;
                continue;
            };
            let src = sw.as_ref().unwrap_or(&frame);
            if let Some(t) = self.thumb(src) {
                out.thumbs.push((src.width(), src.height(), t));
            }
            if want_jpeg {
                if let Some(jpeg) = self.encode_jpeg(src) {
                    out.jpegs.push(jpeg);
                }
            }
        }
        out
    }

    fn thumb(&mut self, f: &ff::frame::Video) -> Option<Vec<u8>> {
        let (w, h, fmt) = (f.width(), f.height(), f.format());
        if w == 0 || h == 0 {
            return None;
        }
        let rebuild =
            !matches!(&self.thumb_scaler, Some((pf, pw, ph, _)) if (*pf, *pw, *ph) == (fmt, w, h));
        if rebuild {
            let sc = ff::software::scaling::Context::get(
                fmt,
                w,
                h,
                ff::format::Pixel::GRAY8,
                THUMB_W,
                THUMB_H,
                ff::software::scaling::Flags::AREA,
            )
            .ok()?;
            self.thumb_scaler = Some((fmt, w, h, sc));
        }
        let (_, _, _, sc) = self.thumb_scaler.as_mut()?;
        let mut g = ff::frame::Video::empty();
        sc.run(f, &mut g).ok()?;
        let stride = g.stride(0);
        let data = g.data(0);
        let mut out = Vec::with_capacity((THUMB_W * THUMB_H) as usize);
        for y in 0..THUMB_H as usize {
            out.extend_from_slice(data.get(y * stride..y * stride + THUMB_W as usize)?);
        }
        Some(out)
    }

    fn encode_jpeg(&mut self, f: &ff::frame::Video) -> Option<Vec<u8>> {
        let (w, h) = (f.width(), f.height());
        if w == 0 || h == 0 {
            return None;
        }
        let dw = w.min(self.max_width) & !1;
        let dh = ((u64::from(h) * u64::from(dw) / u64::from(w)) as u32).max(2) & !1;
        let fmt = f.format();
        let rebuild = match &self.scaler {
            Some((pf, pw, ph, pdw, pdh, _)) => (*pf, *pw, *ph, *pdw, *pdh) != (fmt, w, h, dw, dh),
            None => true,
        };
        if rebuild {
            let sc = ff::software::scaling::Context::get(
                fmt,
                w,
                h,
                ff::format::Pixel::RGB24,
                dw,
                dh,
                ff::software::scaling::Flags::BILINEAR,
            )
            .ok()?;
            self.scaler = Some((fmt, w, h, dw, dh, sc));
        }
        let (_, _, _, _, _, sc) = self.scaler.as_mut()?;
        let mut rgb = ff::frame::Video::empty();
        sc.run(f, &mut rgb).ok()?;
        let stride = rgb.stride(0);
        let data = rgb.data(0);
        let row = dw as usize * 3;
        let mut packed = Vec::with_capacity(row * dh as usize);
        for y in 0..dh as usize {
            packed.extend_from_slice(data.get(y * stride..y * stride + row)?);
        }
        let mut jpeg = Vec::with_capacity(packed.len() / 8);
        let enc = jpeg_encoder::Encoder::new(&mut jpeg, 80);
        enc.encode(&packed, dw as u16, dh as u16, jpeg_encoder::ColorType::Rgb)
            .ok()?;
        Some(jpeg)
    }
}

/// Versucht der Reihe nach die verfügbaren Hardware-Decoder (GPU des Clients).
fn attach_hw(ctx: &mut ff::codec::Context) -> Option<&'static str> {
    use ffi::AVHWDeviceType::*;
    let candidates = [
        (AV_HWDEVICE_TYPE_CUDA, "cuda"),
        (AV_HWDEVICE_TYPE_VAAPI, "vaapi"),
        (AV_HWDEVICE_TYPE_D3D11VA, "d3d11va"),
        (AV_HWDEVICE_TYPE_DXVA2, "dxva2"),
        (AV_HWDEVICE_TYPE_VIDEOTOOLBOX, "videotoolbox"),
    ];
    if std::env::var("SA_HWACCEL").as_deref() == Ok("off") {
        return None;
    }
    for (ty, name) in candidates {
        let mut dev: *mut ffi::AVBufferRef = std::ptr::null_mut();
        // SAFETY: FFmpeg-API; bei Erfolg gehört die Referenz dem Codec-Kontext
        unsafe {
            if ffi::av_hwdevice_ctx_create(&mut dev, ty, std::ptr::null(), std::ptr::null_mut(), 0)
                == 0
            {
                (*ctx.as_mut_ptr()).hw_device_ctx = dev;
                return Some(name);
            }
        }
    }
    None
}

/// Hardware-Bild in den Arbeitsspeicher holen; `Some(None)` = war schon ein Software-Bild.
fn download_hw(frame: &ff::frame::Video) -> Option<Option<ff::frame::Video>> {
    // SAFETY: gültiges Bild; hw_frames_ctx ist bei Hardware-Bildern gesetzt
    unsafe {
        if (*frame.as_ptr()).hw_frames_ctx.is_null() {
            return Some(None);
        }
        let mut sw = ff::frame::Video::empty();
        if ffi::av_hwframe_transfer_data(sw.as_mut_ptr(), frame.as_ptr(), 0) < 0 {
            return None;
        }
        Some(Some(sw))
    }
}

/// `stream-analyzer probe`: Quelle öffnen und Ströme als JSON ausgeben.
pub fn probe(url: &str) -> Result<serde_json::Value> {
    init();
    let stop = Arc::new(AtomicBool::new(false));
    let mut input = open(url, stop, Arc::new(AtomicU64::new(now_ms())))?;
    let dur = input.duration();
    let mut streams = describe(&input);
    detail::scan(&mut input, &mut streams);
    Ok(serde_json::json!({
        "url": url,
        "format": input.format().name(),
        "format_long": input.format().description(),
        "duration_s": if dur > 0 { Some(dur as f64 / 1_000_000.0) } else { None },
        "bitrate_kbps": input.bit_rate() / 1000,
        "streams": streams,
    }))
}

/// `stream-analyzer analyze`: wie im Helfer analysieren, ohne Browser.
pub async fn analyze_cli(url: String, seconds: u64) -> Result<serde_json::Value> {
    init();
    check_url(&url)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Out>(1024);
    let (_ctl_tx, ctl_rx) = std::sync::mpsc::channel::<Ctl>();
    let session = Session {
        url: url.clone(),
        looping: false,
        analyze: true,
        stop: stop.clone(),
        tx,
        ctl: ctl_rx,
    };
    let worker = std::thread::spawn(move || session.run());
    let mut ready = serde_json::Value::Null;
    let mut alerts = Vec::new();
    let mut last_stats = serde_json::Value::Null;
    let mut tools = serde_json::Value::Null;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        let msg = tokio::select! {
            m = rx.recv() => m,
            _ = tokio::time::sleep_until(deadline) => None,
        };
        let Some(msg) = msg else { break };
        if let Out::Text(t) = msg {
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            match v["type"].as_str() {
                Some("ready") => ready = v,
                Some("alert") => {
                    eprintln!(
                        "[{}] {} {}",
                        v["level"].as_str().unwrap_or(""),
                        v["code"].as_str().unwrap_or(""),
                        v["message"].as_str().unwrap_or("")
                    );
                    alerts.push(v)
                }
                Some("stats") => last_stats = v,
                Some("tools") => tools = v,
                Some("error") => alerts.push(v),
                Some("end") => break,
                _ => {}
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    drop(rx);
    let _ = tokio::task::spawn_blocking(move || worker.join()).await;
    Ok(serde_json::json!({
        "url": url,
        "seconds": seconds,
        "source": ready,
        "tools": tools,
        "last_stats": last_stats,
        "alerts": alerts,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_check() {
        assert!(check_url("udp://@239.1.1.1:5000").is_ok());
        assert!(check_url("srt://10.0.0.1:9000?mode=caller").is_ok());
        assert_eq!(check_url("/tmp/a.ts").unwrap(), ("file".into(), true));
        assert!(check_url("concat:/etc/passwd|x").is_err());
        assert!(check_url("pipe:0").is_err());
        assert!(check_url("udp://x\n").is_err());
    }

    #[test]
    fn vp9_names() {
        assert_eq!(vp9_name(Some((8, 1, 1)), -99), "vp09.00.41.08");
        assert_eq!(vp9_name(Some((10, 1, 1)), 31), "vp09.02.31.10");
        assert_eq!(
            vp9_name(Some((12, 0, 0)), -99),
            "vp09.03.41.12.03.01.01.01.00"
        );
        assert_eq!(vp9_name(None, 0), "vp09.00.41.08");
    }

    #[test]
    fn param_set_detection() {
        assert!(starts_with_param_set(&[0, 0, 0, 1, 0x67]));
        assert!(starts_with_param_set(&[0, 0, 1, 0x09]));
        assert!(starts_with_param_set(&[0, 0, 0, 1, 0x40]));
        assert!(!starts_with_param_set(&[0, 0, 0, 1, 0x65]));
    }

    #[test]
    fn timebase_conversion() {
        assert_eq!(
            to_us(Some(90_000), ff::Rational::new(1, 90_000)),
            Some(1_000_000)
        );
        assert_eq!(to_us(None, ff::Rational::new(1, 90_000)), None);
    }
}
