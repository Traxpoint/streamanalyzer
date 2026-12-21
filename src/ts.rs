//! Eigener MPEG-TS-Analysator nach ETSI TR 101 290 (Priorität 1 und Teile von Priorität 2).
//!
//! Reiner Rust-Code ohne FFmpeg: arbeitet auf den Rohbytes (Datei, UDP/RTP), damit Fehler
//! sichtbar werden, die ein Demuxer still glättet (Continuity Counter, fehlende PAT/PMT,
//! Sync-Verlust). Zeitbasis ist entweder die Wanduhr des Aufrufers (Live) oder der PCR
//! (Dateien, damit eine 10-s-Datei nicht in 0,1 s „abgelaufen“ ist).

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

pub const TS_PACKET: usize = 188;
const SYNC: u8 = 0x47;
const NULL_PID: u16 = 0x1FFF;
/// TR 101 290: PAT/PMT spätestens alle 0,5 s
const PSI_INTERVAL: f64 = 0.5;
/// TR 101 290: PCR spätestens alle 100 ms (Priorität 2)
const PCR_INTERVAL: f64 = 0.1;
/// Obergrenze für verfolgte PIDs (Schutz vor Speicherwachstum bei Datenmüll)
const MAX_PIDS: usize = 1024;
/// Obergrenze für einen PSI-Abschnitt (ISO 13818-1: max. 1024 Bytes + Kopf)
const MAX_SECTION: usize = 4096;

/// Fehlerzähler nach TR 101 290
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct Tr101290 {
    // Priorität 1
    pub ts_sync_loss: u64,
    pub sync_byte_error: u64,
    pub pat_error: u64,
    pub continuity_count_error: u64,
    pub pmt_error: u64,
    pub pid_error: u64,
    // Priorität 2 (Teilmenge)
    pub transport_error: u64,
    pub crc_error: u64,
    pub pcr_repetition_error: u64,
}

impl Tr101290 {
    pub fn priority1_total(&self) -> u64 {
        self.ts_sync_loss
            + self.sync_byte_error
            + self.pat_error
            + self.continuity_count_error
            + self.pmt_error
            + self.pid_error
    }
    pub fn priority2_total(&self) -> u64 {
        self.transport_error + self.crc_error + self.pcr_repetition_error
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PidReport {
    pub pid: u16,
    pub kind: String,
    pub stream_type: Option<u8>,
    pub packets: u64,
    pub cc_errors: u64,
    pub scrambled: bool,
    pub bitrate_kbps: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProgramReport {
    pub program_number: u16,
    pub pmt_pid: u16,
    pub pcr_pid: Option<u16>,
    pub streams: Vec<(u16, u8)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TsReport {
    pub priority1_errors: u64,
    pub priority2_errors: u64,
    pub packets: u64,
    pub bytes: u64,
    pub duration_s: f64,
    pub bitrate_kbps: f64,
    pub synced: bool,
    pub errors: Tr101290,
    pub programs: Vec<ProgramReport>,
    pub pids: Vec<PidReport>,
}

#[derive(Default)]
struct PidState {
    packets: u64,
    cc_errors: u64,
    last_cc: Option<u8>,
    dup_seen: bool,
    scrambled: bool,
    last_seen: f64,
    section: Vec<u8>,
    section_active: bool,
}

#[derive(Clone)]
struct PmtInfo {
    pmt_pid: u16,
    pcr_pid: Option<u16>,
    streams: Vec<(u16, u8)>,
    last_seen: f64,
}

/// Zustandsbehafteter Analysator: Bytes beliebig gestückelt hineingeben, am Ende `report()`.
pub struct TsAnalyzer {
    clock_from_pcr: bool,
    now: f64,
    start: Option<f64>,
    rest: Vec<u8>,
    synced: bool,
    good_run: u32,
    bad_run: u32,
    packets: u64,
    bytes: u64,
    pids: HashMap<u16, PidState>,
    pat_seen: bool,
    last_pat: f64,
    programs: BTreeMap<u16, PmtInfo>,
    pcr_first: Option<u64>,
    last_pcr: HashMap<u16, (u64, f64)>,
    errors: Tr101290,
}

impl TsAnalyzer {
    /// `clock_from_pcr`: Zeit aus dem PCR ableiten (Dateien), sonst zählt die Zeit aus `feed`.
    pub fn new(clock_from_pcr: bool) -> Self {
        TsAnalyzer {
            clock_from_pcr,
            now: 0.0,
            start: None,
            rest: Vec::with_capacity(TS_PACKET * 8),
            synced: false,
            good_run: 0,
            bad_run: 0,
            packets: 0,
            bytes: 0,
            pids: HashMap::new(),
            pat_seen: false,
            last_pat: 0.0,
            programs: BTreeMap::new(),
            pcr_first: None,
            last_pcr: HashMap::new(),
            errors: Tr101290::default(),
        }
    }

    /// Bytes einspeisen; `now` = Sekunden seit Beginn (nur ohne PCR-Uhr ausgewertet).
    pub fn feed(&mut self, data: &[u8], now: f64) {
        if !self.clock_from_pcr {
            self.now = now;
        }
        if self.start.is_none() {
            self.start = Some(self.now);
            self.last_pat = self.now;
        }
        self.bytes += data.len() as u64;
        self.rest.extend_from_slice(data);
        let mut pos = 0;
        while self.rest.len() - pos >= TS_PACKET {
            if !self.synced {
                match find_sync(&self.rest[pos..]) {
                    Some(off) => {
                        pos += off;
                        self.synced = true;
                        self.bad_run = 0;
                        self.good_run = 0;
                    }
                    None => {
                        // Rest behalten, der eine Sync-Folge beginnen könnte
                        let keep = (TS_PACKET * 5).min(self.rest.len() - pos);
                        pos = self.rest.len() - keep;
                        break;
                    }
                }
                if self.rest.len() - pos < TS_PACKET {
                    break;
                }
            }
            if self.rest[pos] != SYNC {
                self.errors.sync_byte_error += 1;
                self.bad_run += 1;
                self.good_run = 0;
                if self.bad_run >= 2 {
                    // TR 101 290 1.1: zwei oder mehr fehlerhafte Sync-Bytes in Folge
                    self.errors.ts_sync_loss += 1;
                    self.synced = false;
                    pos += 1;
                    continue;
                }
                pos += TS_PACKET;
                continue;
            }
            self.bad_run = 0;
            self.good_run = self.good_run.saturating_add(1);
            let mut pkt = [0u8; TS_PACKET];
            pkt.copy_from_slice(&self.rest[pos..pos + TS_PACKET]);
            self.packet(&pkt);
            pos += TS_PACKET;
        }
        self.rest.drain(..pos);
    }

    fn packet(&mut self, p: &[u8; TS_PACKET]) {
        self.packets += 1;
        let tei = p[1] & 0x80 != 0;
        let pusi = p[1] & 0x40 != 0;
        let pid = (u16::from(p[1] & 0x1F) << 8) | u16::from(p[2]);
        let scrambling = (p[3] >> 6) & 0x03;
        let afc = (p[3] >> 4) & 0x03;
        let cc = p[3] & 0x0F;
        if tei {
            self.errors.transport_error += 1;
        }

        // Adaptation Field (PCR, Discontinuity)
        let mut payload_start = 4usize;
        let mut discontinuity = false;
        if afc & 0x02 != 0 {
            let af_len = usize::from(p[4]);
            if af_len > 0 && 5 + af_len <= TS_PACKET {
                let flags = p[5];
                discontinuity = flags & 0x80 != 0;
                if flags & 0x10 != 0 && af_len >= 7 {
                    let b = &p[6..12];
                    let base = (u64::from(b[0]) << 25)
                        | (u64::from(b[1]) << 17)
                        | (u64::from(b[2]) << 9)
                        | (u64::from(b[3]) << 1)
                        | (u64::from(b[4]) >> 7);
                    let ext = (u64::from(b[4] & 0x01) << 8) | u64::from(b[5]);
                    self.pcr(pid, base * 300 + ext, discontinuity);
                }
            }
            payload_start = 5 + af_len;
        }

        if pid == NULL_PID {
            return;
        }
        if !self.pids.contains_key(&pid) && self.pids.len() >= MAX_PIDS {
            return;
        }
        let now = self.now;
        let st = self.pids.entry(pid).or_default();
        st.packets += 1;
        st.last_seen = now;
        if scrambling != 0 {
            st.scrambled = true;
        }

        // Continuity Counter (TR 101 290 1.4)
        let has_payload = afc & 0x01 != 0;
        if let Some(last) = st.last_cc {
            if discontinuity {
                st.dup_seen = false;
            } else if has_payload {
                if cc == last {
                    // ein Duplikat ist erlaubt, ein zweites nicht
                    if st.dup_seen {
                        st.cc_errors += 1;
                        self.errors.continuity_count_error += 1;
                    }
                    st.dup_seen = true;
                } else if cc != (last + 1) & 0x0F {
                    st.cc_errors += 1;
                    self.errors.continuity_count_error += 1;
                    st.dup_seen = false;
                } else {
                    st.dup_seen = false;
                }
            } else if cc != last {
                // ohne Nutzdaten darf der Zähler nicht weiterlaufen
                st.cc_errors += 1;
                self.errors.continuity_count_error += 1;
            }
        }
        st.last_cc = Some(cc);

        if !has_payload || payload_start >= TS_PACKET {
            self.check_timers();
            return;
        }
        let is_psi = pid == 0 || self.programs.values().any(|m| m.pmt_pid == pid);
        if is_psi {
            if pid == 0 && scrambling != 0 {
                self.errors.pat_error += 1;
            }
            let payload = &p[payload_start..];
            let mut complete = Vec::new();
            {
                let st = self.pids.get_mut(&pid).expect("eben angelegt");
                if pusi {
                    let ptr = usize::from(payload[0]);
                    if st.section_active && ptr < payload.len() {
                        st.section.extend_from_slice(&payload[1..1 + ptr]);
                        if let Some(sec) = take_section(&mut st.section) {
                            complete.push(sec);
                        }
                    }
                    st.section.clear();
                    st.section_active = 1 + ptr < payload.len();
                    if st.section_active {
                        st.section.extend_from_slice(&payload[1 + ptr..]);
                    }
                } else if st.section_active {
                    st.section.extend_from_slice(payload);
                }
                if st.section.len() > MAX_SECTION {
                    st.section.clear();
                    st.section_active = false;
                }
                if st.section_active {
                    if let Some(sec) = take_section(&mut st.section) {
                        complete.push(sec);
                        st.section_active = false;
                    }
                }
            }
            for sec in complete {
                self.section(pid, &sec);
            }
        }
        self.check_timers();
    }

    fn pcr(&mut self, pid: u16, pcr: u64, discontinuity: bool) {
        if self.clock_from_pcr {
            let first = *self.pcr_first.get_or_insert(pcr);
            if pcr >= first {
                let t = (pcr - first) as f64 / 27_000_000.0;
                if t >= self.now {
                    self.now = t;
                }
            } else {
                // Überlauf/Sprung: neue Basis, Zeit läuft weiter
                self.pcr_first = Some(pcr.saturating_sub((self.now * 27_000_000.0) as u64));
            }
        }
        if let Some((last, at)) = self.last_pcr.get(&pid).copied() {
            let gap = if self.clock_from_pcr {
                pcr.saturating_sub(last) as f64 / 27_000_000.0
            } else {
                self.now - at
            };
            if !discontinuity && gap > PCR_INTERVAL {
                self.errors.pcr_repetition_error += 1;
            }
        }
        self.last_pcr.insert(pid, (pcr, self.now));
    }

    fn section(&mut self, pid: u16, sec: &[u8]) {
        if !crc_ok(sec) {
            self.errors.crc_error += 1;
            return;
        }
        let table_id = sec[0];
        if pid == 0 {
            if table_id != 0x00 {
                self.errors.pat_error += 1;
                return;
            }
            self.pat_seen = true;
            self.last_pat = self.now;
            // Einträge: ab Byte 8 bis vor CRC, je 4 Bytes
            let end = sec.len() - 4;
            let mut i = 8;
            let mut seen = Vec::new();
            while i + 4 <= end {
                let prog = u16::from_be_bytes([sec[i], sec[i + 1]]);
                let pmt = (u16::from(sec[i + 2] & 0x1F) << 8) | u16::from(sec[i + 3]);
                if prog != 0 {
                    seen.push(prog);
                    let now = self.now;
                    let e = self.programs.entry(prog).or_insert_with(|| PmtInfo {
                        pmt_pid: pmt,
                        pcr_pid: None,
                        streams: Vec::new(),
                        last_seen: now,
                    });
                    e.pmt_pid = pmt;
                }
                i += 4;
            }
            self.programs.retain(|k, _| seen.contains(k));
            return;
        }
        if table_id != 0x02 {
            self.errors.pmt_error += 1;
            return;
        }
        if sec.len() < 16 {
            return;
        }
        let prog = u16::from_be_bytes([sec[3], sec[4]]);
        let pcr_pid = (u16::from(sec[8] & 0x1F) << 8) | u16::from(sec[9]);
        let pil = (usize::from(sec[10] & 0x0F) << 8) | usize::from(sec[11]);
        let end = sec.len() - 4;
        let mut i = 12 + pil;
        let mut streams = Vec::new();
        while i + 5 <= end {
            let stype = sec[i];
            let es_pid = (u16::from(sec[i + 1] & 0x1F) << 8) | u16::from(sec[i + 2]);
            let es_len = (usize::from(sec[i + 3] & 0x0F) << 8) | usize::from(sec[i + 4]);
            streams.push((es_pid, stype));
            i += 5 + es_len;
        }
        let now = self.now;
        if let Some(m) = self.programs.get_mut(&prog) {
            if m.pmt_pid == pid {
                m.pcr_pid = (pcr_pid != NULL_PID).then_some(pcr_pid);
                m.streams = streams;
                m.last_seen = now;
            }
        }
    }

    fn check_timers(&mut self) {
        let now = self.now;
        if now - self.last_pat > PSI_INTERVAL {
            self.errors.pat_error += 1;
            self.last_pat = now;
        }
        for m in self.programs.values_mut() {
            if now - m.last_seen > PSI_INTERVAL {
                self.errors.pmt_error += 1;
                m.last_seen = now;
            }
            // TR 101 290 1.6: referenzierte PID fehlt länger als 5 s (nur Video/Audio)
            for (pid, _) in &m.streams {
                if let Some(st) = self.pids.get_mut(pid) {
                    if now - st.last_seen > 5.0 {
                        self.errors.pid_error += 1;
                        st.last_seen = now;
                    }
                }
            }
        }
    }

    pub fn report(&self) -> TsReport {
        let duration = self.now - self.start.unwrap_or(self.now);
        let rate = |bytes: f64| {
            if duration > 0.0 {
                bytes * 8.0 / duration / 1000.0
            } else {
                0.0
            }
        };
        let mut stypes: HashMap<u16, u8> = HashMap::new();
        let mut kinds: HashMap<u16, &'static str> = HashMap::new();
        kinds.insert(0, "PAT");
        for m in self.programs.values() {
            kinds.insert(m.pmt_pid, "PMT");
            for (p, t) in &m.streams {
                stypes.insert(*p, *t);
            }
        }
        let mut pids: Vec<PidReport> = self
            .pids
            .iter()
            .map(|(pid, st)| PidReport {
                pid: *pid,
                kind: kinds
                    .get(pid)
                    .map(|s| s.to_string())
                    .or_else(|| stypes.get(pid).map(|t| stream_type_name(*t).to_string()))
                    .unwrap_or_else(|| pid_name(*pid).to_string()),
                stream_type: stypes.get(pid).copied(),
                packets: st.packets,
                cc_errors: st.cc_errors,
                scrambled: st.scrambled,
                bitrate_kbps: rate((st.packets * TS_PACKET as u64) as f64),
            })
            .collect();
        pids.sort_by_key(|p| p.pid);
        TsReport {
            priority1_errors: self.errors.priority1_total(),
            priority2_errors: self.errors.priority2_total(),
            packets: self.packets,
            bytes: self.bytes,
            duration_s: duration,
            bitrate_kbps: rate(self.bytes as f64),
            synced: self.synced,
            errors: self.errors.clone(),
            programs: self
                .programs
                .iter()
                .map(|(n, m)| ProgramReport {
                    program_number: *n,
                    pmt_pid: m.pmt_pid,
                    pcr_pid: m.pcr_pid,
                    streams: m.streams.clone(),
                })
                .collect(),
            pids,
        }
    }
}

/// Empfängt `udp://[@]addr:port[?localaddr=ip]` (auch RTP) für `secs` Sekunden und prüft.
pub fn check_udp(url: &str, secs: u64) -> anyhow::Result<TsReport> {
    use socket2::{Domain, Protocol, Socket, Type};
    use std::net::{Ipv4Addr, SocketAddr};
    let rest = url
        .strip_prefix("udp://")
        .or_else(|| url.strip_prefix("rtp://"))
        .ok_or_else(|| anyhow::anyhow!("erwartet udp://… oder rtp://…"))?;
    let (addr, query) = rest.split_once('?').unwrap_or((rest, ""));
    let addr: SocketAddr = addr.trim_start_matches('@').parse()?;
    let local: Ipv4Addr = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("localaddr="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(Ipv4Addr::UNSPECIFIED);
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    sock.set_reuse_address(true)?;
    #[cfg(unix)]
    sock.set_reuse_port(true)?;
    let _ = sock.set_recv_buffer_size(8 * 1024 * 1024);
    sock.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, addr.port())).into())?;
    if let std::net::IpAddr::V4(g) = addr.ip() {
        if g.is_multicast() {
            sock.join_multicast_v4(&g, &local)?;
        }
    }
    sock.set_read_timeout(Some(std::time::Duration::from_millis(200)))?;
    let udp: std::net::UdpSocket = sock.into();
    let mut a = TsAnalyzer::new(false);
    let start = std::time::Instant::now();
    let mut buf = vec![0u8; 65536];
    while start.elapsed().as_secs() < secs {
        match udp.recv(&mut buf) {
            Ok(n) => a.feed(strip_rtp(&buf[..n]), start.elapsed().as_secs_f64()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                a.feed(&[], start.elapsed().as_secs_f64());
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(a.report())
}

/// Sync gilt als gefunden, wenn fünf Sync-Bytes im Abstand 188 folgen (TR 101 290 1.1).
fn find_sync(buf: &[u8]) -> Option<usize> {
    let need = TS_PACKET * 4 + 1;
    if buf.len() < need {
        return None;
    }
    (0..=buf.len() - need).find(|&i| (0..5).all(|k| buf[i + k * TS_PACKET] == SYNC))
}

/// Holt einen vollständigen Abschnitt vom Anfang des Puffers, falls schon da.
fn take_section(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    if buf.len() < 3 || buf[0] == 0xFF {
        return None;
    }
    let len = 3 + ((usize::from(buf[1] & 0x0F) << 8) | usize::from(buf[2]));
    if len < 8 || buf.len() < len {
        return None;
    }
    let sec = buf[..len].to_vec();
    buf.drain(..len);
    Some(sec)
}

/// CRC-32/MPEG-2 über den ganzen Abschnitt inkl. CRC muss 0 ergeben.
pub fn crc32_mpeg2(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn crc_ok(sec: &[u8]) -> bool {
    sec.len() >= 8 && crc32_mpeg2(sec) == 0
}

/// Entfernt einen RTP-Kopf (RFC 3550, Payload MP2T/33 nach RFC 2250), falls vorhanden.
pub fn strip_rtp(dgram: &[u8]) -> &[u8] {
    if dgram.len() >= 12 && dgram[0] != SYNC && dgram[0] >> 6 == 2 {
        let cc = usize::from(dgram[0] & 0x0F);
        let mut off = 12 + cc * 4;
        if dgram[0] & 0x10 != 0 && dgram.len() >= off + 4 {
            let ext = usize::from(u16::from_be_bytes([dgram[off + 2], dgram[off + 3]]));
            off += 4 + ext * 4;
        }
        if off <= dgram.len() {
            return &dgram[off..];
        }
    }
    dgram
}

pub fn stream_type_name(t: u8) -> &'static str {
    match t {
        0x01 => "MPEG-1 Video",
        0x02 => "MPEG-2 Video",
        0x03 => "MPEG-1 Audio",
        0x04 => "MPEG-2 Audio",
        0x06 => "PES privat (AC-3/DVB-Sub/Teletext)",
        0x0F => "AAC (ADTS)",
        0x11 => "AAC (LATM)",
        0x15 => "Metadaten",
        0x1B => "H.264/AVC",
        0x21 => "JPEG 2000",
        0x24 => "H.265/HEVC",
        0x32 => "JPEG XS",
        0x33 => "H.266/VVC",
        0x81 => "AC-3",
        0x86 => "SCTE-35",
        0x87 => "E-AC-3",
        _ => "Daten",
    }
}

fn pid_name(pid: u16) -> &'static str {
    match pid {
        0x0001 => "CAT",
        0x0002 => "TSDT",
        0x0010 => "NIT",
        0x0011 => "SDT/BAT",
        0x0012 => "EIT",
        0x0014 => "TDT/TOT",
        _ => "unbekannt",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Baut einen PSI-Abschnitt mit korrekter CRC.
    fn section(table_id: u8, ext: u16, body: &[u8]) -> Vec<u8> {
        let len = 5 + body.len() + 4;
        let mut s = vec![
            table_id,
            0xB0 | ((len >> 8) as u8 & 0x0F),
            len as u8,
            (ext >> 8) as u8,
            ext as u8,
            0xC1,
            0x00,
            0x00,
        ];
        s.extend_from_slice(body);
        let crc = crc32_mpeg2(&s);
        s.extend_from_slice(&crc.to_be_bytes());
        s
    }

    fn psi_packet(pid: u16, cc: u8, sec: &[u8]) -> [u8; TS_PACKET] {
        let mut p = [0xFFu8; TS_PACKET];
        p[0] = SYNC;
        p[1] = 0x40 | (pid >> 8) as u8;
        p[2] = pid as u8;
        p[3] = 0x10 | (cc & 0x0F);
        p[4] = 0; // pointer_field
        p[5..5 + sec.len()].copy_from_slice(sec);
        p
    }

    fn pes_packet(pid: u16, cc: u8, pcr: Option<u64>) -> [u8; TS_PACKET] {
        let mut p = [0u8; TS_PACKET];
        p[0] = SYNC;
        p[1] = (pid >> 8) as u8;
        p[2] = pid as u8;
        match pcr {
            Some(pcr) => {
                p[3] = 0x30 | (cc & 0x0F);
                p[4] = 7;
                p[5] = 0x10;
                let base = pcr / 300;
                let ext = pcr % 300;
                p[6] = (base >> 25) as u8;
                p[7] = (base >> 17) as u8;
                p[8] = (base >> 9) as u8;
                p[9] = (base >> 1) as u8;
                p[10] = ((base & 1) as u8) << 7 | 0x7E | ((ext >> 8) as u8 & 1);
                p[11] = ext as u8;
            }
            None => p[3] = 0x10 | (cc & 0x0F),
        }
        p
    }

    /// Erzeugt `secs` Sekunden eines gültigen Transportstroms (PAT/PMT alle 100 ms, PCR alle 40 ms).
    pub fn synthetic_stream(secs: u32) -> Vec<u8> {
        let pat = section(0x00, 1, &[0x00, 0x01, 0xE1, 0x00]); // Programm 1 → PMT-PID 0x100
        let pmt = section(
            0x02,
            1,
            &[
                0xE1, 0x01, 0xF0, 0x00, // PCR-PID 0x101, keine Programm-Deskriptoren
                0x1B, 0xE1, 0x01, 0xF0, 0x00, // H.264 auf 0x101
                0x0F, 0xE1, 0x02, 0xF0, 0x00, // AAC auf 0x102
            ],
        );
        let mut out = Vec::new();
        let (mut cc0, mut cc_pmt, mut cc_v, mut cc_a) = (0u8, 0u8, 0u8, 0u8);
        let ticks = secs * 25; // 40-ms-Raster
        for t in 0..ticks {
            if t % 3 == 0 {
                out.extend_from_slice(&psi_packet(0, cc0, &pat));
                out.extend_from_slice(&psi_packet(0x100, cc_pmt, &pmt));
                cc0 = (cc0 + 1) & 0x0F;
                cc_pmt = (cc_pmt + 1) & 0x0F;
            }
            let pcr = u64::from(t) * 27_000_000 / 25;
            out.extend_from_slice(&pes_packet(0x101, cc_v, Some(pcr)));
            cc_v = (cc_v + 1) & 0x0F;
            for _ in 0..4 {
                out.extend_from_slice(&pes_packet(0x101, cc_v, None));
                cc_v = (cc_v + 1) & 0x0F;
            }
            out.extend_from_slice(&pes_packet(0x102, cc_a, None));
            cc_a = (cc_a + 1) & 0x0F;
        }
        out
    }

    #[test]
    fn crc_known_vector() {
        // CRC-32/MPEG-2 von "123456789" = 0x0376E6E7
        assert_eq!(crc32_mpeg2(b"123456789"), 0x0376_E6E7);
    }

    #[test]
    fn clean_stream_has_no_errors() {
        let data = synthetic_stream(3);
        let mut a = TsAnalyzer::new(true);
        // in ungeraden Stücken einspeisen (wie UDP)
        for chunk in data.chunks(1000) {
            a.feed(chunk, 0.0);
        }
        let r = a.report();
        assert_eq!(r.errors, Tr101290::default(), "{:?}", r.errors);
        assert_eq!(r.programs.len(), 1);
        assert_eq!(r.programs[0].pcr_pid, Some(0x101));
        assert_eq!(r.programs[0].streams, vec![(0x101, 0x1B), (0x102, 0x0F)]);
        assert!(r.duration_s > 2.9 && r.duration_s < 3.0, "{}", r.duration_s);
        let v = r.pids.iter().find(|p| p.pid == 0x101).unwrap();
        assert_eq!(v.kind, "H.264/AVC");
    }

    #[test]
    fn detects_cc_error() {
        let mut data = synthetic_stream(1);
        // ein Videopaket entfernen → CC-Sprung
        let idx = data
            .chunks(TS_PACKET)
            .position(|p| p[2] == 0x01 && p[1] & 0x1F == 0x01 && p[3] & 0x20 == 0)
            .unwrap();
        data.drain(idx * TS_PACKET..(idx + 1) * TS_PACKET);
        let mut a = TsAnalyzer::new(true);
        a.feed(&data, 0.0);
        assert_eq!(a.report().errors.continuity_count_error, 1);
    }

    #[test]
    fn detects_missing_pat_and_crc() {
        let data = synthetic_stream(2);
        let mut a = TsAnalyzer::new(true);
        for p in data.chunks(TS_PACKET) {
            let pid = (u16::from(p[1] & 0x1F) << 8) | u16::from(p[2]);
            let mut p = p.to_vec();
            if pid == 0 {
                // PAT-CRC zerstören → CRC-Fehler und PAT fehlt
                p[10] ^= 0xFF;
            }
            a.feed(&p, 0.0);
        }
        let e = a.report().errors;
        assert!(e.crc_error > 0);
        assert!(e.pat_error >= 3, "{e:?}");
    }

    #[test]
    fn resyncs_after_garbage() {
        let data = synthetic_stream(1);
        let mut a = TsAnalyzer::new(true);
        a.feed(&data[..TS_PACKET * 10], 0.0);
        a.feed(&[0x00u8; 400], 0.0);
        a.feed(&data[TS_PACKET * 10..], 0.0);
        let r = a.report();
        assert!(r.synced);
        assert!(r.errors.ts_sync_loss >= 1);
        assert!(r.errors.sync_byte_error >= 2);
    }

    #[test]
    fn rtp_header_is_stripped() {
        let mut d = vec![0x80, 33, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1];
        d.extend_from_slice(&[SYNC; 188]);
        assert_eq!(strip_rtp(&d).len(), 188);
        let raw = [SYNC; 188];
        assert_eq!(strip_rtp(&raw).len(), 188);
    }
}
