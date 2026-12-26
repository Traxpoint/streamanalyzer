//! Anbindung an die Browser-Erweiterung für Firefox über Native Messaging.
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
/// Größte Nachricht, die der Browser an den Host schickt (der Browser erlaubt mehr, wir nicht)
const MAX_IN: u32 = 64 * 1024;

/// Wurde das Programm vom Browser als Native-Messaging-Host gestartet (ohne Unterbefehl)?
pub fn invoked_by_browser(args: &[String]) -> bool {
    // Firefox: <Pfad zum Manifest> <Erweiterungs-ID>
    matches!(args, [m, id, ..] if m.ends_with(&format!("{HOST_NAME}.json")) && id.contains('@'))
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
/// (Pfad des Manifests und Kennung der Erweiterung).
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

/// Adresse, mit der die Controller-Seite den installierten Helfer startet (Menüdatei mit
/// `x-scheme-handler/streamanalyzer`). Jede Webseite kann sie aufrufen, deshalb ohne Angaben: Der Helfer
/// startet nur, bedient aber weiterhin nur zugelassene Controller.
fn is_start_url(url: &str) -> bool {
    // Je nach Programm kommt die Adresse mit „//“ oder abschließendem „/“ an
    url.strip_prefix("streamanalyzer:")
        .map(|r| r.trim_start_matches('/').trim_end_matches('/'))
        == Some("start")
}

pub fn open_url(url: &str) -> Result<()> {
    if !is_start_url(url) {
        bail!("unbekannte Adresse (erwartet: streamanalyzer:start)");
    }
    start(helper::DEFAULT_LISTEN.parse()?)?;
    Ok(())
}

pub fn running(listen: SocketAddr) -> bool {
    status(listen)["running"] == json!(true)
}

fn start(listen: SocketAddr) -> Result<Value> {
    if status(listen)["running"] == json!(true) {
        return Ok(status(listen));
    }
    let exe = std::env::current_exe().context("eigenes Programm nicht gefunden")?;
    let dir = helper::config_dir();
    std::fs::create_dir_all(&dir)?;
    let log = crate::fsutil::open_append_private(&dir.join("helper.log"))?;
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
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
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

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Ordner für das Manifest: Firefox als Paket und als Snap
fn targets() -> Vec<(&'static str, PathBuf)> {
    let h = home();
    vec![
        ("Firefox", h.join(".mozilla/native-messaging-hosts")),
        (
            "Firefox (Snap)",
            h.join("snap/firefox/common/.mozilla/native-messaging-hosts"),
        ),
    ]
}

/// Bis 0.2.3 wurden auch Chrome, Edge & Co. eingerichtet. Diese Manifeste werden entfernt.
fn remove_legacy_manifests() -> Result<usize> {
    let cfg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    let mut n = 0;
    for d in [
        "google-chrome",
        "google-chrome-beta",
        "chromium",
        "microsoft-edge",
        "BraveSoftware/Brave-Browser",
        "vivaldi",
    ] {
        let file = cfg
            .join(d)
            .join("NativeMessagingHosts")
            .join(format!("{HOST_NAME}.json"));
        if file.exists() {
            std::fs::remove_file(&file)?;
            eprintln!("entfernt: {} (nicht mehr unterstützt)", file.display());
            n += 1;
        }
    }
    Ok(n)
}

/// Inhalt des Host-Manifests für Firefox
pub fn manifest(path: &Path, firefox_ids: &[String]) -> Value {
    json!({
        "name": HOST_NAME,
        "description": "StreamAnalyzer – startet den Helfer für die Browser-Erweiterung",
        "path": path.to_string_lossy(),
        "type": "stdio",
        "allowed_extensions": firefox_ids,
    })
}

/// Startskript, das der Browser aufruft. Es setzt die Bibliothekspfade wie beim Einrichten.
fn write_launcher(dir: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let exe = std::env::current_exe()
        .context("eigenes Programm nicht gefunden")?
        .canonicalize()?;
    std::fs::create_dir_all(dir)?;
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

pub fn install(uninstall: bool, firefox_ids: Vec<String>) -> Result<()> {
    let mut firefox_ids = firefox_ids;
    if !firefox_ids.iter().any(|i| i == FIREFOX_ID) {
        firefox_ids.insert(0, FIREFOX_ID.to_string());
    }
    let launcher = if uninstall {
        PathBuf::new()
    } else {
        write_launcher(&helper::config_dir())?
    };
    let removed = remove_legacy_manifests()?;
    let mut done = 0;
    for (browser, location) in targets() {
        let file = location.join(format!("{HOST_NAME}.json"));
        if uninstall {
            if file.exists() {
                std::fs::remove_file(&file)?;
                eprintln!("entfernt: {} ({browser})", file.display());
                done += 1;
            }
            continue;
        }
        // Nur einrichten, wenn es Firefox auf diesem PC gibt (dessen Ordner vorhanden ist)
        let browser_dir = location.parent().unwrap_or(&location);
        if !browser_dir.exists() {
            continue;
        }
        let m = manifest(&launcher, &firefox_ids);
        fsutil::atomic_write(&file, &serde_json::to_vec_pretty(&m)?)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
        eprintln!("eingerichtet: {} ({browser})", file.display());
        done += 1;
    }
    match (uninstall, done) {
        (true, 0) if removed == 0 => eprintln!("Nichts zu entfernen."),
        (true, _) => {}
        (false, 0) => {
            eprintln!("Firefox nicht gefunden. Firefox einmal starten und erneut versuchen.")
        }
        (false, _) => {
            eprintln!("Fertig. Firefox neu starten, damit die Erweiterung den Helfer findet.")
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_invocation() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(invoked_by_browser(&v(&[
            "/usr/lib/mozilla/native-messaging-hosts/de.traxpoint.streamanalyzer.json",
            "streamanalyzer@traxpoint.de"
        ])));
        assert!(!invoked_by_browser(&v(&["helper"])));
        assert!(!invoked_by_browser(&v(&["probe", "x.json"])));
        assert!(!invoked_by_browser(&v(&[])));
    }

    #[test]
    fn start_url() {
        assert!(is_start_url("streamanalyzer:start"));
        assert!(is_start_url("streamanalyzer://start/"));
        for u in [
            "streamanalyzer:",
            "streamanalyzer:stop",
            "streamanalyzer:start?listen=0.0.0.0:1",
            "streamanalyzer://start/--allow-origin",
            "https://start",
            "start",
        ] {
            assert!(!is_start_url(u), "{u}");
        }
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
        let f = manifest(p, &[FIREFOX_ID.into()]);
        assert_eq!(f["allowed_extensions"][0], FIREFOX_ID);
        assert!(f.get("allowed_origins").is_none());
        assert_eq!(f["name"], HOST_NAME);
    }

    #[test]
    fn unknown_command_and_bad_origin() {
        let l: SocketAddr = "127.0.0.1:1".parse().unwrap();
        assert!(handle(&json!({"cmd": "rm"}), l).is_err());
        assert!(handle(&json!({"cmd": "allow", "origin": "javascript:x"}), l).is_err());
    }

    #[test]
    fn extension_id_matches_manifest() {
        let m: Value = serde_json::from_str(include_str!("../extension/manifest.json")).unwrap();
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], FIREFOX_ID);
    }
}
