//! Nachrichten zwischen Helfer und Browser (WebSocket).
//!
//! Text-Nachrichten sind JSON (`Event` vom Helfer, `Ctl` vom Browser). Binärnachrichten
//! tragen Mediendaten mit einem festen 12-Byte-Kopf:
//! `[u8 Art][u8 Flags (Bit 0 = Schlüsselbild)][u16 reserviert][i64 PTS in µs, LE]` + Nutzdaten.

use serde::{Deserialize, Serialize};

pub const KIND_VIDEO: u8 = 1;
pub const KIND_AUDIO: u8 = 2;
pub const KIND_JPEG: u8 = 3;
pub const KIND_PCM: u8 = 4;
pub const HEADER: usize = 12;

pub enum Out {
    Text(String),
    Binary(Vec<u8>),
}

impl Out {
    pub fn json<T: Serialize>(v: &T) -> Out {
        Out::Text(serde_json::to_string(v).unwrap_or_else(|_| "{}".into()))
    }

    pub fn binary(kind: u8, key: bool, pts_us: i64, payload: &[u8]) -> Out {
        let mut b = Vec::with_capacity(HEADER + payload.len());
        b.push(kind);
        b.push(u8::from(key));
        b.extend_from_slice(&[0, 0]);
        b.extend_from_slice(&pts_us.to_le_bytes());
        b.extend_from_slice(payload);
        Out::Binary(b)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StreamInfo {
    pub index: usize,
    pub kind: String,
    pub codec: String,
    /// WebCodecs-Codec, falls der Browser ihn direkt dekodieren kann
    pub webcodec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Bittiefe des Bildes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u32>,
    /// "HDR10", "HDR10+" (nur `probe`), "HLG" oder "Dolby Vision"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<String>,
    /// Tonvariante, z. B. "Dolby Atmos" oder "DTS-HD MA"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Der Helfer kann den Strom nicht dekodieren (z. B. MPEG-H 3D Audio)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unplayable: bool,
    pub sample_rate: u32,
    pub channels: u32,
    pub bitrate_kbps: u64,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    pub index: usize,
    pub codec: String,
    pub webcodec: Option<String>,
    /// avcC/hvcC/AudioSpecificConfig als Base64 (fehlt bei Annex B/ADTS)
    pub description: Option<String>,
    pub width: u32,
    pub height: u32,
    pub sample_rate: u32,
    pub channels: u32,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Ready {
        format: String,
        format_long: String,
        is_file: bool,
        streams: Vec<StreamInfo>,
        video: Option<Track>,
        audio: Option<Track>,
        analyze: bool,
        /// Hardware-Decoder des Helfers für die Analyse/den Ersatzweg (z. B. "vaapi", "sw")
        hwaccel: Option<String>,
    },
    /// Welche Analysewerkzeuge laufen
    Tools {
        ffmpeg: bool,
        tsduck: bool,
        tsduck_installed: bool,
    },
    /// Auffälligkeit aus der Analyse (wird auch protokolliert)
    Alert {
        #[serde(flatten)]
        alert: crate::analysis::Alert,
        tool: String,
    },
    Mode {
        video: Option<String>,
        audio: Option<String>,
    },
    Stats {
        bitrate_kbps: u64,
        video_pps: f64,
        audio_pps: f64,
        corrupt: u64,
        dropped: u64,
        discontinuities: u64,
        keyframes: u64,
        gop_s: f64,
        luma: Option<f64>,
        decode_errors: u64,
    },
    Error {
        message: String,
    },
    End,
}

/// Erste Nachricht des Browsers nach dem Verbindungsaufbau
#[derive(Debug, Deserialize)]
pub struct Start {
    pub url: String,
    #[serde(default)]
    pub looping: bool,
    #[serde(default = "yes")]
    pub analyze: bool,
}

fn yes() -> bool {
    true
}

/// Steuerbefehle des Browsers während der Wiedergabe
#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Ctl {
    /// Browser kann den Video-Codec nicht: lokal dekodieren, JPEG bis zu dieser Breite
    DecodeVideo {
        #[serde(default = "default_width")]
        max_width: u32,
    },
    /// Browser kann den Audio-Codec nicht: lokal dekodieren, PCM schicken
    DecodeAudio,
}

fn default_width() -> u32 {
    1280
}

/// Base64 (Standard-Alphabet, mit Auffüllung)
pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn binary_header() {
        let Out::Binary(b) = Out::binary(KIND_VIDEO, true, -2, b"xy") else {
            panic!()
        };
        assert_eq!(b.len(), HEADER + 2);
        assert_eq!(&b[..4], &[1, 1, 0, 0]);
        assert_eq!(i64::from_le_bytes(b[4..12].try_into().unwrap()), -2);
    }

    #[test]
    fn ctl_parse() {
        let c: Ctl = serde_json::from_str(r#"{"cmd":"decode_video"}"#).unwrap();
        assert!(matches!(c, Ctl::DecodeVideo { max_width: 1280 }));
    }
}
