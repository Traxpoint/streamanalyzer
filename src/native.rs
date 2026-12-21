//! Anbindung an die Browser-Erweiterung über Native Messaging (Chrome, Edge, Chromium, Firefox).
//!
//! Der Browser startet `stream-analyzer native-host` für jede Anfrage der Erweiterung und
//! spricht mit ihm über stdin/stdout (4 Byte Länge, little-endian, dann JSON). Der Native-Host
//! empfängt selbst keine Medien: er startet und beendet den Helfer und pflegt die Liste der
//! zugelassenen Controller in `helper.json`. Die Ströme laufen weiterhin direkt von der Quelle
//! über den Helfer in den Browser.
//!
//! Wichtig: stdout gehört ausschließlich dem Protokoll. Meldungen nur nach stderr.

use crate::fsutil;
use crate::helper::{self, HelperConfig};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Name des Native-Messaging-Hosts (in allen Browsern gleich)
pub const HOST_NAME: &str = "de.traxpoint.streamanalyzer";
/// Kennung der Erweiterung in Firefox (browser_specific_settings.gecko.id)
pub const FIREFOX_ID: &str = "streamanalyzer@traxpoint.de";
/// Kennung der Erweiterung in Chrome/Edge, abgeleitet aus dem öffentlichen Schlüssel ("key")
/// in extension/manifest.json. Wird im Test gegen das Manifest geprüft.
pub const CHROME_ID: &str = "ndjmmecabalcinkdkamjpjgdkdmhjmaf";
/// Größte Nachricht, die der Browser an den Host schickt (Chrome erlaubt bis 4 GB, wir nicht)
const MAX_IN: u32 = 64 * 1024;

/// Wurde das Programm vom Browser als Native-Messaging-Host gestartet (ohne Unterbefehl)?
pub fn invoked_by_browser(args: &[String]) -> bool {
    match args.first() {
        Some(a) if a.starts_with("chrome-extension://") => true,
        // Firefox: <Pfad zum Manifest> <Erweiterungs-ID>
        Some(a) => {
            a.ends_with(&format!("{HOST_NAME}.json"))
                && args.get(1).is_some_and(|i| i.contains('@'))
        }
        None => false,
    }
}

// ---------- Protokoll ----------

pub fn read_msg(r: &mut impl Read) -> Result<Option<Value>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let n = u32::from_le_bytes(len);
    if n > MAX_IN {
        bail!("Nachricht zu groß ({n} Byte)");
    }
    let mut buf = vec![0u8; n as usize];
    r.read_exact(&mut buf)?;
    Ok(Some(serde_json::from_slice(&buf)?))
}

pub fn write_msg(w: &mut impl Write, v: &Value) -> Result<()> {
    let data = serde_json::to_vec(v)?;
    w.write_all(&(data.len() as u32).to_le_bytes())?;
    w.write_all(&data)?;
    w.flush()?;
    Ok(())
}

/// Hauptschleife des Native-Hosts. `args` sind die Argumente, die der Browser anhängt
/// (Chrome: Origin der Erweiterung; Firefox: Pfad des Manifests und Kennung).
pub fn run(args: &[String]) -> Result<()> {
    tracing::debug!("Native-Host gestartet: {args:?}");
    let listen: SocketAddr = helper::DEFAULT_LISTEN.parse()?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    while let Some(msg) = read_msg(&mut input)? {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let reply = match handle(&msg, listen) {
            Ok(mut v) => {
                v["ok"] = json!(true);
                v
            }
            Err(e) => json!({"ok": false, "error": format!("{e:#}")}),
        };
        let mut reply = reply;
        reply["id"] = id;
        write_msg(&mut output, &reply)?;
    }
    Ok(())
}

fn handle(msg: &Value, listen: SocketAddr) -> Result<Value> {
    let cmd = msg.get("cmd").and_then(Value::as_str).unwrap_or("");
    match cmd {
        "status" => Ok(status(listen)),
        "start" => start(listen),
        "stop" => stop(listen),
        "origins" => Ok(json!({"origins": load_config().allowed_origins})),
        "allow" => {
            let o = origin_arg(msg)?;
            let mut cfg = load_config();
            if !cfg.allowed_origins.contains(&o) {
                cfg.allowed_origins.push(o.clone());
            }
            fsutil::save_json(&config_path(), &cfg)?;
            Ok(json!({"origins": cfg.allowed_origins}))
        }
        "remove" => {
            let o = origin_arg(msg)?;
            let mut cfg = load_config();
            cfg.allowed_origins.retain(|x| x != &o);
            fsutil::save_json(&config_path(), &cfg)?;
            Ok(json!({"origins": cfg.allowed_origins}))
        }
        _ => bail!("unbekannter Befehl: {cmd}"),
    }
}

fn origin_arg(msg: &Value) -> Result<String> {
    let o = helper::normalize_origin(msg.get("origin").and_then(Value::as_str).unwrap_or(""));
    if !helper::valid_origin(&o) {
        bail!("ungültige Controller-Adresse: {o}");
    }
    Ok(o)
}

fn config_path() -> PathBuf {
    helper::config_dir().join("helper.json")
}

fn load_config() -> HelperConfig {
    fsutil::load_json(&config_path())
}

// ---------- Helfer abfragen, starten, beenden ----------

/// Sehr kleiner HTTP/1.1-Client für 127.0.0.1 (ohne Origin → der Helfer behandelt uns wie
/// ein Werkzeug auf diesem PC, nicht wie eine Webseite).
fn http(
    listen: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
) -> Result<(u16, String)> {
    let addr = SocketAddr::new([127, 0, 0, 1].into(), listen.port());
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Length: 0\r\n",
        listen.port()
    );
    if let Some(t) = token {
        req.push_str(&format!("X-SA-Token: {t}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes())?;
    let mut buf = Vec::new();
    s.take(256 * 1024).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    // Antworten von axum sind klein und kommen ohne chunked-Kodierung
    Ok((code, body.to_string()))
}

fn status(listen: SocketAddr) -> Value {
    let running = http(listen, "GET", "/api/hello", None)
        .ok()
        .filter(|(c, _)| *c == 200)
        .and_then(|(_, b)| serde_json::from_str::<Value>(&b).ok());
    json!({
        "host_version": env!("CARGO_PKG_VERSION"),
        "listen": listen.to_string(),
        "helper_url": format!("http://127.0.0.1:{}", listen.port()),
        "running": running.is_some(),
        "helper": running,
        "origins": load_config().allowed_origins,
    })
}

fn start(listen: SocketAddr) -> Result<Value> {
    if status(listen)["running"] == json!(true) {
        return Ok(status(listen));
    }
    let exe = std::env::current_exe().context("eigenes Programm nicht gefunden")?;
    let dir = helper::config_dir();
    std::fs::create_dir_all(&dir)?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("helper.log"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("helper")
        .arg("--listen")
        .arg(listen.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    detach(&mut cmd);
    cmd.spawn()
        .context("Helfer konnte nicht gestartet werden")?;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(150));
        let s = status(listen);
        if s["running"] == json!(true) {
            return Ok(s);
        }
    }
    bail!(
        "Helfer antwortet nicht – siehe {}",
        dir.join("helper.log").display()
    )
}

/// Der Helfer soll weiterlaufen, wenn der Browser den Native-Host beendet.
fn detach(cmd: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
    }
}

fn stop(listen: SocketAddr) -> Result<Value> {
    if status(listen)["running"] != json!(true) {
        return Ok(status(listen));
    }
    let token = std::fs::read_to_string(helper::config_dir().join("helper.token"))
        .context("Steuerschlüssel des Helfers fehlt (läuft er unter einem anderen Benutzer?)")?;
    let (code, body) = http(listen, "POST", "/api/shutdown", Some(token.trim()))?;
    if code != 200 {
        bail!("Helfer lehnt das Beenden ab ({code}): {body}");
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(150));
        let s = status(listen);
        if s["running"] != json!(true) {
            return Ok(s);
        }
    }
    bail!("Helfer läuft noch")
}

// ---------- Installation ----------

struct Target {
    browser: &'static str,
    /// Ordner für das Manifest (Linux/macOS) bzw. Registry-Schlüssel (Windows)
    location: PathBuf,
    firefox: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(target_os = "linux")]
fn targets() -> Vec<Target> {
    let h = home();
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| h.join(".config"));
    let mut v = Vec::new();
    for (browser, d) in [
        ("Google Chrome", "google-chrome"),
        ("Google Chrome Beta", "google-chrome-beta"),
        ("Chromium", "chromium"),
        ("Microsoft Edge", "microsoft-edge"),
        ("Brave", "BraveSoftware/Brave-Browser"),
        ("Vivaldi", "vivaldi"),
    ] {
        v.push(Target {
            browser,
            location: cfg.join(d).join("NativeMessagingHosts"),
            firefox: false,
        });
    }
    v.push(Target {
        browser: "Firefox",
        location: h.join(".mozilla/native-messaging-hosts"),
        firefox: true,
    });
    v.push(Target {
        browser: "Firefox (Snap)",
        location: h.join("snap/firefox/common/.mozilla/native-messaging-hosts"),
        firefox: true,
    });
    v
}

#[cfg(target_os = "macos")]
fn targets() -> Vec<Target> {
    let a = home().join("Library/Application Support");
    let mut v = Vec::new();
    for (browser, d) in [
        ("Google Chrome", "Google/Chrome"),
        ("Chromium", "Chromium"),
        ("Microsoft Edge", "Microsoft Edge"),
        ("Brave", "BraveSoftware/Brave-Browser"),
    ] {
        v.push(Target {
            browser,
            location: a.join(d).join("NativeMessagingHosts"),
            firefox: false,
        });
    }
    v.push(Target {
        browser: "Firefox",
        location: a.join("Mozilla/NativeMessagingHosts"),
        firefox: true,
    });
    v
}

#[cfg(windows)]
fn targets() -> Vec<Target> {
    let k = |s: &str| {
        PathBuf::from(format!(
            r"HKCU\Software\{s}\NativeMessagingHosts\{HOST_NAME}"
        ))
    };
    vec![
        Target {
            browser: "Google Chrome",
            location: k(r"Google\Chrome"),
            firefox: false,
        },
        Target {
            browser: "Microsoft Edge",
            location: k(r"Microsoft\Edge"),
            firefox: false,
        },
        Target {
            browser: "Firefox",
            location: k("Mozilla"),
            firefox: true,
        },
    ]
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn targets() -> Vec<Target> {
    Vec::new()
}

/// Inhalt des Host-Manifests
pub fn manifest(
    path: &Path,
    firefox: bool,
    chrome_ids: &[String],
    firefox_ids: &[String],
) -> Value {
    let mut m = json!({
        "name": HOST_NAME,
        "description": "StreamAnalyzer – startet den Helfer für die Browser-Erweiterung",
        "path": path.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = json!(firefox_ids);
    } else {
        m["allowed_origins"] = json!(chrome_ids
            .iter()
            .map(|id| format!("chrome-extension://{id}/"))
            .collect::<Vec<_>>());
    }
    m
}

/// Startskript, das der Browser aufruft. Es setzt die Bibliothekspfade des Pakets, damit die
/// mitgelieferten FFmpeg-Bibliotheken gefunden werden.
fn write_launcher(dir: &Path) -> Result<PathBuf> {
    let exe = std::env::current_exe()
        .context("eigenes Programm nicht gefunden")?
        .canonicalize()?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("native-host.sh");
        let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let mut s = String::from("#!/bin/sh\n# Von `stream-analyzer native-install` erzeugt\n");
        if let Ok(l) = std::env::var("LD_LIBRARY_PATH") {
            s.push_str(&format!(
                "LD_LIBRARY_PATH={}\nexport LD_LIBRARY_PATH\n",
                q(&l)
            ));
        }
        s.push_str(&format!(
            "exec {} native-host \"$@\"\n",
            q(&exe.to_string_lossy())
        ));
        std::fs::write(&p, s)?;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755))?;
        Ok(p)
    }
    #[cfg(windows)]
    {
        // Der Browser startet das Programm direkt (kein .bat → kein Konsolenfenster);
        // es erkennt den Aufruf an den Argumenten (invoked_by_browser).
        let _ = dir;
        Ok(PathBuf::from(
            exe.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_string(),
        ))
    }
}

pub fn install(uninstall: bool, chrome_ids: Vec<String>, firefox_ids: Vec<String>) -> Result<()> {
    let mut chrome_ids = chrome_ids;
    if !chrome_ids.iter().any(|i| i == CHROME_ID) {
        chrome_ids.insert(0, CHROME_ID.to_string());
    }
    let mut firefox_ids = firefox_ids;
    if !firefox_ids.iter().any(|i| i == FIREFOX_ID) {
        firefox_ids.insert(0, FIREFOX_ID.to_string());
    }
    for id in &chrome_ids {
        if id.len() != 32 || !id.chars().all(|c| ('a'..='p').contains(&c)) {
            bail!("ungültige Chrome-Erweiterungs-ID: {id}");
        }
    }
    let dir = helper::config_dir();
    let launcher = if uninstall {
        PathBuf::new()
    } else {
        write_launcher(&dir)?
    };
    let mut done = 0;
    for t in targets() {
        if cfg!(windows) {
            done += install_windows(&t, &dir, &launcher, uninstall, &chrome_ids, &firefox_ids)?;
            continue;
        }
        let file = t.location.join(format!("{HOST_NAME}.json"));
        if uninstall {
            if file.exists() {
                std::fs::remove_file(&file)?;
                eprintln!("entfernt: {} ({})", file.display(), t.browser);
                done += 1;
            }
            continue;
        }
        // Nur für Browser, die auf diesem PC eingerichtet sind (deren Ordner es gibt)
        let browser_dir = t.location.parent().unwrap_or(&t.location);
        if !browser_dir.exists() {
            continue;
        }
        let m = manifest(&launcher, t.firefox, &chrome_ids, &firefox_ids);
        fsutil::atomic_write(&file, &serde_json::to_vec_pretty(&m)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
        }
        eprintln!("eingerichtet: {} ({})", file.display(), t.browser);
        done += 1;
    }
    if done == 0 {
        if uninstall {
            eprintln!("Nichts zu entfernen.");
        } else {
            eprintln!(
                "Kein unterstützter Browser gefunden. Browser einmal starten und erneut versuchen."
            );
        }
    } else if !uninstall {
        eprintln!("Fertig. Browser neu starten, damit die Erweiterung den Helfer findet.");
    }
    Ok(())
}

#[cfg(windows)]
fn install_windows(
    t: &Target,
    dir: &Path,
    launcher: &Path,
    uninstall: bool,
    chrome_ids: &[String],
    firefox_ids: &[String],
) -> Result<usize> {
    let key = t.location.to_string_lossy().to_string();
    if uninstall {
        let ok = std::process::Command::new("reg")
            .args(["delete", &key, "/f"])
            .output()?
            .status
            .success();
        if ok {
            eprintln!("entfernt: {key} ({})", t.browser);
        }
        return Ok(ok as usize);
    }
    let file = dir.join(if t.firefox {
        format!("{HOST_NAME}.firefox.json")
    } else {
        format!("{HOST_NAME}.json")
    });
    let m = manifest(launcher, t.firefox, chrome_ids, firefox_ids);
    fsutil::atomic_write(&file, &serde_json::to_vec_pretty(&m)?)?;
    let st = std::process::Command::new("reg")
        .args(["add", &key, "/ve", "/t", "REG_SZ", "/d"])
        .arg(&file)
        .arg("/f")
        .output()?;
    if !st.status.success() {
        bail!("Registry-Eintrag {key} fehlgeschlagen");
    }
    eprintln!("eingerichtet: {key} ({})", t.browser);
    Ok(1)
}

#[cfg(not(windows))]
fn install_windows(
    _: &Target,
    _: &Path,
    _: &Path,
    _: bool,
    _: &[String],
    _: &[String],
) -> Result<usize> {
    Ok(0)
}

/// Chrome-Erweiterungs-ID aus dem öffentlichen Schlüssel (DER, wie im Manifest unter "key"):
/// erste 16 Byte von SHA-256, jede Hex-Ziffer 0–f als Buchstabe a–p.
#[cfg(test)]
pub fn chrome_id_from_key(der: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(der)[..16]
        .iter()
        .flat_map(|b| [b >> 4, b & 0x0f])
        .map(|n| (b'a' + n) as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_invocation() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(invoked_by_browser(&v(&["chrome-extension://abc/"])));
        assert!(invoked_by_browser(&v(&[
            "chrome-extension://abc/",
            "--parent-window=0"
        ])));
        assert!(invoked_by_browser(&v(&[
            "/usr/lib/mozilla/native-messaging-hosts/de.traxpoint.streamanalyzer.json",
            "streamanalyzer@traxpoint.de"
        ])));
        assert!(!invoked_by_browser(&v(&["helper"])));
        assert!(!invoked_by_browser(&v(&["probe", "x.json"])));
        assert!(!invoked_by_browser(&v(&[])));
    }

    #[test]
    fn framing_roundtrip() {
        let mut buf = Vec::new();
        write_msg(&mut buf, &json!({"cmd": "status", "id": 7})).unwrap();
        assert_eq!(&buf[..4], &(buf.len() as u32 - 4).to_le_bytes());
        let mut r = &buf[..];
        let v = read_msg(&mut r).unwrap().unwrap();
        assert_eq!(v["cmd"], "status");
        assert!(read_msg(&mut r).unwrap().is_none());
        let mut big = &(MAX_IN + 1).to_le_bytes()[..];
        assert!(read_msg(&mut big).is_err());
    }

    #[test]
    fn manifests() {
        let p = Path::new("/opt/sa/native-host.sh");
        let c = manifest(p, false, &[CHROME_ID.into()], &[FIREFOX_ID.into()]);
        assert_eq!(
            c["allowed_origins"][0],
            format!("chrome-extension://{CHROME_ID}/")
        );
        assert!(c.get("allowed_extensions").is_none());
        let f = manifest(p, true, &[CHROME_ID.into()], &[FIREFOX_ID.into()]);
        assert_eq!(f["allowed_extensions"][0], FIREFOX_ID);
        assert_eq!(f["name"], HOST_NAME);
    }

    #[test]
    fn unknown_command_and_bad_origin() {
        let l: SocketAddr = "127.0.0.1:1".parse().unwrap();
        assert!(handle(&json!({"cmd": "rm"}), l).is_err());
        assert!(handle(&json!({"cmd": "allow", "origin": "javascript:x"}), l).is_err());
    }

    fn b64_decode(s: &str) -> Vec<u8> {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let (mut acc, mut bits) = (0u32, 0);
        for c in s.bytes().filter(|&c| c != b'=') {
            acc = (acc << 6) | T.iter().position(|&t| t == c).unwrap() as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        out
    }

    #[test]
    fn extension_id_matches_manifest() {
        let m: Value = serde_json::from_str(include_str!("../extension/manifest.json")).unwrap();
        let key = m["key"].as_str().unwrap();
        let der = b64_decode(key);
        assert_eq!(chrome_id_from_key(&der), CHROME_ID);
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], FIREFOX_ID);
    }
}
