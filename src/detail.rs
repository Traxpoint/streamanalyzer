//! Angaben, die FFmpeg nicht oder falsch als Codec meldet: Bittiefe, HDR-Art, Tonvarianten und
//! Formate in Transportströmen, die FFmpeg am Inhalt errät (MPEG-H, DTS-HD als MP3).
//! Profilnummern als Zahlen, weil die Namen je nach FFmpeg-Version fehlen (6.1 bis 9.1).

use crate::proto::StreamInfo;
use ff::codec::Id;
use ff::ffi;
use ffmpeg_next as ff;

/// MPEG-H 3D Audio: FFmpeg kennt den Stromtyp im Transportstrom nicht
pub const MPEGH: &str = "mpegh_3d_audio";

/// Pixelformat → (Bittiefe, Chroma-Unterabtastung log2 waagerecht, senkrecht)
pub fn pixel(p: &ffi::AVCodecParameters) -> Option<(u32, u8, u8)> {
    // SAFETY: Tabellenzugriff in FFmpeg; der Bereich wird vorher geprüft, NULL behandelt
    let d = unsafe {
        if p.format < 0 || p.format >= ffi::AVPixelFormat::AV_PIX_FMT_NB as i32 {
            return None;
        }
        let fmt: ffi::AVPixelFormat = std::mem::transmute(p.format);
        ffi::av_pix_fmt_desc_get(fmt).as_ref()?
    };
    let depth = u32::try_from(d.comp[0].depth).ok().filter(|b| *b > 0)?;
    Some((depth, d.log2_chroma_w, d.log2_chroma_h))
}

/// Bittiefe des Materials; 12 Bit in einem 16-Bit-Pixelformat zählen als 12
pub fn bit_depth(p: &ffi::AVCodecParameters) -> Option<u32> {
    let raw = u32::try_from(p.bits_per_raw_sample)
        .ok()
        .filter(|b| (1..=16).contains(b));
    raw.or_else(|| pixel(p).map(|x| x.0))
}

/// HDR-Art aus Übertragungskennlinie und Container-Angaben. HDR10+ steht nur in den Bildern (`Seen`).
pub fn hdr(p: &ffi::AVCodecParameters) -> Option<&'static str> {
    use ffi::AVColorTransferCharacteristic::*;
    let dv_tag = matches!(
        &p.codec_tag.to_le_bytes(),
        b"dvh1" | b"dvhe" | b"dva1" | b"dvav" | b"dav1"
    );
    if dv_tag || dovi(p).is_some() {
        return Some("Dolby Vision");
    }
    match p.color_trc {
        AVCOL_TRC_SMPTE2084 => Some("HDR10"),
        AVCOL_TRC_ARIB_STD_B67 => Some("HLG"),
        _ => None,
    }
}

/// Dolby-Vision-Angaben im Container; `Some(true)`: Strom enthält ein eigenständiges Grundbild
fn dovi(p: &ffi::AVCodecParameters) -> Option<bool> {
    // SAFETY: FFmpeg liefert NULL oder einen gültigen Eintrag; die Größe wird vor dem Lesen geprüft
    unsafe {
        let sd = ffi::av_packet_side_data_get(
            p.coded_side_data,
            p.nb_coded_side_data,
            ffi::AVPacketSideDataType::AV_PKT_DATA_DOVI_CONF,
        )
        .as_ref()?;
        // AVDOVIDecoderConfigurationRecord besteht aus einzelnen Bytes, Byte 6 ist `bl_present_flag`
        // (die Rust-Bindung kennt die Struktur nicht)
        if sd.data.is_null() || sd.size < 8 {
            return None;
        }
        Some(*sd.data.add(6) != 0)
    }
}

/// Nur Zusatzebene (Dolby Vision mit zwei Spuren): die Hauptspur gehört dann auch zu Dolby Vision
pub fn dovi_enhancement(p: &ffi::AVCodecParameters) -> bool {
    dovi(p) == Some(false)
}

/// Audio Object Type aus der AudioSpecificConfig (ISO/IEC 14496-3, 1.6.2.1)
fn aac_object_type(extra: &[u8]) -> Option<u8> {
    let (a, b) = (*extra.first()?, extra.get(1).copied().unwrap_or(0));
    match a >> 3 {
        31 => Some(32 + ((a & 7) << 3 | b >> 5)),
        t => Some(t),
    }
}

/// xHE-AAC: ältere FFmpeg-Versionen setzen das Profil nicht
pub fn is_usac(p: &ffi::AVCodecParameters, extra: &[u8]) -> bool {
    p.profile == 41 || aac_object_type(extra) == Some(42)
}

/// Tonvariante, die der Codec-Name allein nicht zeigt
pub fn audio_variant(id: Id, p: &ffi::AVCodecParameters, extra: &[u8]) -> Option<&'static str> {
    match (id, p.profile) {
        (Id::EAC3 | Id::TRUEHD, 30) => Some("Dolby Atmos"),
        (Id::DTS, 30) => Some("DTS-ES"),
        (Id::DTS, 40) => Some("DTS 96/24"),
        (Id::DTS, 50) => Some("DTS-HD HRA"),
        (Id::DTS, 60) => Some("DTS-HD MA"),
        (Id::DTS, 61 | 62) => Some("DTS:X"),
        (Id::DTS, 70) => Some("DTS Express"),
        (Id::AAC, _) if is_usac(p, extra) => Some("xHE-AAC"),
        (Id::AAC, 4) => Some("HE-AAC"),
        (Id::AAC, 28) => Some("HE-AAC v2"),
        _ => None,
    }
}

/// Richtiger Codec, wenn FFmpeg einen unbekannten Stromtyp im Transportstrom als MP3 geraten hat.
/// Der Demuxer legt den Stromtyp aus der PMT in `codec_tag` ab; echtes MPEG-Audio hat 0x03 oder 0x04.
pub fn ts_codec(id: Id, stream_type: u32) -> Option<&'static str> {
    if !matches!(id, Id::MP3 | Id::MP2 | Id::MP1) {
        return None;
    }
    match stream_type {
        0x2D | 0x2E => Some(MPEGH),
        0x82 => Some("dts"),
        _ => None,
    }
}

/// Mehr Bilder braucht es nicht: HDR10+ steht in jedem Bild, die MPEG-H-Konfiguration an jedem Einstieg
const SCAN_PACKETS: usize = 300;
const SCAN_PER_STREAM: usize = 16;

/// Ergänzt Angaben, die erst in den Paketen stehen (nur `probe`; die Wiedergabe liest keine Pakete vorweg).
pub fn scan(input: &mut ff::format::context::Input, streams: &mut [StreamInfo]) {
    let mut left: Vec<usize> = streams
        .iter()
        .map(|s| match s.kind.as_str() {
            "video" if s.hdr.as_deref() == Some("HDR10") => SCAN_PER_STREAM,
            "audio" if s.codec == MPEGH => SCAN_PER_STREAM,
            _ => 0,
        })
        .collect();
    let mut packet = ff::Packet::empty();
    for _ in 0..SCAN_PACKETS {
        if left.iter().all(|n| *n == 0) || packet.read(input).is_err() {
            return;
        }
        let i = packet.stream();
        let (Some(s), Some(n)) = (streams.get_mut(i), left.get_mut(i)) else {
            continue;
        };
        if *n == 0 {
            continue;
        }
        *n -= 1;
        let data = packet.data().unwrap_or(&[]);
        if s.kind == "video" {
            let side = packet
                .side_data()
                .any(|d| d.kind() == ff::packet::side_data::Type::DYNAMIC_HDR10_PLUS);
            if side || has_hdr10plus(data) {
                s.hdr = Some("HDR10+".into());
                *n = 0;
            }
        } else if let Some((rate, channels)) = mpegh_config(data) {
            (s.sample_rate, s.channels) = (rate, channels);
            *n = 0;
        }
    }
}

/// HDR10+ (SMPTE ST 2094-40) als ITU-T T.35: Land USA, Samsung, Kennung 1, Anwendung 4
fn has_hdr10plus(data: &[u8]) -> bool {
    data.windows(6)
        .any(|w| w == [0xB5, 0x00, 0x3C, 0x00, 0x01, 0x04])
}

struct Bits<'a>(&'a [u8], usize);

impl Bits<'_> {
    fn get(&mut self, n: usize) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            let b = self.0.get(self.1 / 8)? >> (7 - self.1 % 8) & 1;
            v = v << 1 | u32::from(b);
            self.1 += 1;
        }
        Some(v)
    }
    /// escapedValue() aus ISO/IEC 23003-3
    fn escaped(&mut self, sizes: [usize; 3]) -> Option<u32> {
        let mut sum = 0u32;
        for n in sizes {
            let v = self.get(n)?;
            sum = sum.checked_add(v)?;
            if v != (1u32 << n) - 1 {
                break;
            }
        }
        Some(sum)
    }
}

/// Abtastrate und Kanalzahl aus dem Konfigurationspaket eines MHAS-Stroms (ISO/IEC 23008-3, 14.2 und 5.2)
fn mpegh_config(data: &[u8]) -> Option<(u32, u32)> {
    let mut b = Bits(data, 0);
    loop {
        let kind = b.escaped([3, 8, 8])?;
        b.escaped([2, 8, 24])?;
        let len = b.escaped([11, 24, 24])? as usize;
        if kind != 1 {
            b.1 = b.1.checked_add(len.checked_mul(8)?)?;
            continue;
        }
        b.get(8)?; // Profil und Level
        const RATES: [u32; 13] = [
            96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
        ];
        let rate = match b.get(5)? {
            0x1F => b.get(24)?,
            i => RATES.get(i as usize).copied().unwrap_or(0),
        };
        b.get(5)?; // Rahmenlänge, reserviert, Verzögerungsausgleich
        let channels = match b.get(2)? {
            0 => match b.get(6)? {
                n @ 1..=6 => n,
                9 => 3,
                10 => 4,
                11 => 7,
                7 | 12 | 14 => 8,
                16 => 10,
                15 | 17 | 19 => 12,
                18 | 20 => 14,
                13 => 24,
                _ => 0,
            },
            _ => b.escaped([5, 8, 16])? + 1,
        };
        return Some((rate, channels));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpegh_from_mhas() {
        // Anfang echter Ströme (Synchronisation, dann Konfiguration): CICP 1 und CICP 6
        let head = |cfg: [u8; 5]| [&[0xC0, 0x01, 0xA5, 0x28, 0x3C][..], &cfg].concat();
        let mono = head([0x10, 0x19, 0x40, 0x40, 0x00]);
        assert_eq!(mpegh_config(&mono), Some((48000, 1)));
        let surround = head([0x11, 0x19, 0x41, 0x80, 0x0A]);
        assert_eq!(mpegh_config(&surround), Some((48000, 6)));
        // abgeschnitten, leer, unsinnige Länge: kein Ergebnis, kein Panic
        for n in 0..surround.len() - 2 {
            assert_eq!(mpegh_config(&surround[..n]), None);
        }
        assert_eq!(mpegh_config(&[0xFF; 64]), None);
    }

    #[test]
    fn hdr10plus_signature() {
        assert!(has_hdr10plus(&[1, 2, 0xB5, 0, 0x3C, 0, 1, 4, 1]));
        assert!(!has_hdr10plus(&[0xB5, 0, 0x3C, 0, 1]));
    }

    #[test]
    fn aac_object_types() {
        assert_eq!(aac_object_type(&[0x12, 0x10]), Some(2));
        assert_eq!(aac_object_type(&[0xF9, 0x46]), Some(42)); // xHE-AAC
        assert_eq!(aac_object_type(&[]), None);
    }

    #[test]
    fn guessed_mp3_in_ts() {
        assert_eq!(ts_codec(Id::MP3, 0x2D), Some(MPEGH));
        assert_eq!(ts_codec(Id::MP3, 0x82), Some("dts"));
        assert_eq!(ts_codec(Id::MP3, 0x03), None);
        assert_eq!(ts_codec(Id::AC3, 0x82), None);
    }
}
