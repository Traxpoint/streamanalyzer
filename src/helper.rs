//! Helfer auf dem PC des Nutzers: empfängt die Quellen direkt und reicht sie über die
//! Loopback-Schnittstelle an den Browser weiter. Der Align Controller ist nie im Datenweg.
//!
//! Schutz:
//! * lauscht standardmäßig nur auf 127.0.0.1,
//! * Host-Header muss ein Loopback-Name sein (gegen DNS-Rebinding),
//! * Origin muss die eigene Adresse oder ein zugelassener Controller sein,
//! * lokale Dateien nur für die eigene Seite, nie für zugelassene Controller,
//! * höchstens [`MAX_SESSIONS`] gleichzeitige Wiedergaben.

use crate::media::{self, Session};
use crate::proto::{Ctl, Out, Start};
use crate::sync::lk;
use crate::{alertlog, fsutil, web};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const MAX_SESSIONS: usize = 6;
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8765";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct HelperConfig {
    /// Zugelassene Controller-Adressen, z. B. "https://align.example:8080"
    #[serde(default)]
    pub allowed_origins: Vec<String>,
}

pub struct HelperState {
    pub listen: SocketAddr,
    pub config_path: PathBuf,
    pub config: Mutex<HelperConfig>,
    /// Änderungszeit von helper.json beim letzten Laden (die Browser-Erweiterung ändert die
    /// Datei über den Native-Host, der laufende Helfer übernimmt das ohne Neustart)
    pub config_mtime: Mutex<Option<std::time::SystemTime>>,
    /// Steuerschlüssel für /api/shutdown (liegt nur lesbar für den Benutzer in helper.token)
    pub token: String,
    pub extra_origins: Vec<String>,
    pub sessions: AtomicUsize,
}

impl HelperState {
    fn own_origins(&self) -> Vec<String> {
        let p = self.listen.port();
        vec![
            format!("http://127.0.0.1:{p}"),
            format!("http://localhost:{p}"),
            format!("http://[::1]:{p}"),
        ]
    }

    fn refresh_config(&self) {
        let m = std::fs::metadata(&self.config_path)
            .and_then(|m| m.modified())
            .ok();
        let mut last = lk(&self.config_mtime);
        if *last != m {
            *last = m;
            *lk(&self.config) = fsutil::load_json(&self.config_path);
        }
    }

    /// Dateien dieses PCs öffnet nur die eigene Seite des Helfers oder ein Programm auf diesem PC
    /// (ohne Origin) – nie ein zugelassener Controller und nie ein anderer Rechner im Netz.
    fn files_allowed(&self, origin: Option<&str>) -> bool {
        self.listen.ip().is_loopback()
            && origin
                .map(|o| self.own_origins().contains(&normalize_origin(o)))
                .unwrap_or(true)
    }

    fn origin_allowed(&self, origin: &str) -> bool {
        self.refresh_config();
        let o = normalize_origin(origin);
        self.own_origins().contains(&o)
            || self.extra_origins.iter().any(|x| normalize_origin(x) == o)
            || lk(&self.config)
                .allowed_origins
                .iter()
                .any(|x| normalize_origin(x) == o)
    }
}

/// Origin vergleichbar machen: Kleinschreibung, ohne abschließenden Schrägstrich.
pub fn normalize_origin(o: &str) -> String {
    o.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Gültiger Origin: http(s)://host[:port] ohne Pfad, Zugangsdaten oder Leerzeichen.
pub fn valid_origin(o: &str) -> bool {
    let o = o.trim();
    let rest = match o.split_once("://") {
        Some(("http" | "https", r)) => r,
        _ => return false,
    };
    !rest.is_empty()
        && o.len() <= 255
        && !rest.contains(['/', '@', ' ', '?', '#'])
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-.:[]".contains(c))
}

fn host_is_loopback(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    let name = if host.starts_with('[') {
        host.split(']')
            .next()
            .map(|h| format!("{h}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "[::1]"
    )
}

async fn guard(
    State(st): State<Arc<HelperState>>,
    req: Request<Body>,
    next: Next,
) -> Response<Body> {
    // Bei Bindung an eine andere Adresse als Loopback ist der Host-Header frei wählbar
    if st.listen.ip().is_loopback() && !host_is_loopback(req.headers()) {
        return (StatusCode::FORBIDDEN, "Host nicht erlaubt").into_response();
    }
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok())
        .map(str::to_string);
    let allowed = origin.as_deref().map(|o| st.origin_allowed(o));
    // Fremde Seiten bekommen nichts – außer der Bestätigungsseite (wird im eigenen Tab geöffnet)
    if allowed == Some(false) {
        match req.uri().path() {
            "/pair" => {}
            // Die Seite soll erfahren, dass sie noch zugelassen werden muss – sonst nichts
            "/api/hello" => {
                let mut r =
                    Json(serde_json::json!({"app": "stream-analyzer-helper", "allowed": false}))
                        .into_response();
                if let Some(o) = &origin {
                    cors(&mut r, o);
                }
                return r;
            }
            _ => return (StatusCode::FORBIDDEN, "origin_not_allowed").into_response(),
        }
    }
    // Preflight (CORS + Private Network Access) beantworten
    if req.method() == Method::OPTIONS {
        let mut r = StatusCode::NO_CONTENT.into_response();
        if let (Some(o), Some(true)) = (&origin, allowed) {
            cors(&mut r, o);
        }
        return r;
    }
    let mut r = next.run(req).await;
    if let (Some(o), Some(true)) = (&origin, allowed) {
        cors(&mut r, o);
    }
    web::security_headers(&mut r, "ws://127.0.0.1:* ws://localhost:*");
    r
}

fn cors(r: &mut Response<Body>, origin: &str) {
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(origin) {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
    }
    h.insert(header::VARY, HeaderValue::from_static("Origin"));
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type"),
    );
    h.insert(
        "access-control-allow-private-network",
        HeaderValue::from_static("true"),
    );
}

#[derive(Serialize)]
struct Hello {
    app: &'static str,
    version: &'static str,
    max_sessions: usize,
    active_sessions: usize,
    /// Darf die anfragende Seite den Helfer benutzen?
    allowed: bool,
}

async fn hello(State(st): State<Arc<HelperState>>, headers: HeaderMap) -> Json<Hello> {
    let allowed = headers
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok())
        .map(|o| st.origin_allowed(o))
        .unwrap_or(true);
    Json(Hello {
        app: "stream-analyzer-helper",
        version: env!("CARGO_PKG_VERSION"),
        max_sessions: MAX_SESSIONS,
        active_sessions: st.sessions.load(Ordering::Relaxed),
        allowed,
    })
}

#[derive(Deserialize)]
struct PairQuery {
    origin: String,
}

/// Bestätigungsseite: der Nutzer lässt einen Controller zu (nur in einem eigenen Tab des
/// Helfers, nicht einbettbar → kein Clickjacking).
async fn pair_page(Query(q): Query<PairQuery>) -> Response<Body> {
    if !valid_origin(&q.origin) {
        return (StatusCode::BAD_REQUEST, "ungültige Adresse").into_response();
    }
    let mut r = web::asset("pair.html");
    *r.status_mut() = StatusCode::OK;
    r
}

#[derive(Deserialize)]
struct LogQuery {
    date: Option<String>,
    limit: Option<usize>,
}

async fn log_day(Query(q): Query<LogQuery>) -> Json<Vec<serde_json::Value>> {
    let date = q.date.unwrap_or_else(|| {
        alertlog::day(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        )
    });
    Json(alertlog::read_day(
        &date,
        q.limit.unwrap_or(2000).min(20_000),
    ))
}

#[derive(Deserialize)]
struct PairBody {
    origin: String,
}

async fn pair(
    State(st): State<Arc<HelperState>>,
    headers: HeaderMap,
    Json(b): Json<PairBody>,
) -> Response<Body> {
    // Nur die eigene Bestätigungsseite darf zulassen
    let own = headers
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok())
        .map(|o| st.own_origins().contains(&normalize_origin(o)))
        .unwrap_or(false);
    if !own {
        return (
            StatusCode::FORBIDDEN,
            "nur über die Bestätigungsseite des Helfers",
        )
            .into_response();
    }
    if !valid_origin(&b.origin) {
        return (StatusCode::BAD_REQUEST, "ungültige Adresse").into_response();
    }
    let o = normalize_origin(&b.origin);
    let mut cfg = lk(&st.config).clone();
    if !cfg.allowed_origins.contains(&o) {
        cfg.allowed_origins.push(o.clone());
    }
    if let Err(e) = fsutil::save_json(&st.config_path, &cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response();
    }
    *lk(&st.config) = cfg;
    *lk(&st.config_mtime) = std::fs::metadata(&st.config_path)
        .and_then(|m| m.modified())
        .ok();
    tracing::info!("Controller zugelassen: {o}");
    Json(serde_json::json!({"ok": true, "origin": o})).into_response()
}

/// Beenden auf Wunsch des Native-Hosts. Nur ohne Origin (kein Browser) und mit dem
/// Steuerschlüssel aus helper.token.
async fn shutdown(State(st): State<Arc<HelperState>>, headers: HeaderMap) -> Response<Body> {
    if headers.contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "nicht aus dem Browser").into_response();
    }
    let given = headers
        .get("x-sa-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !ct_eq(given.as_bytes(), st.token.as_bytes()) {
        return (StatusCode::FORBIDDEN, "falscher Schlüssel").into_response();
    }
    tracing::info!("Helfer wird beendet (Anforderung über die Browser-Erweiterung)");
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::process::exit(0);
    });
    Json(serde_json::json!({"ok": true})).into_response()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn ws(
    State(st): State<Arc<HelperState>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response<Body> {
    // Browser senden bei WebSockets immer Origin; ohne Origin = kein Browser → nur eigene Werkzeuge
    let ok = headers
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok())
        .map(|o| st.origin_allowed(o))
        .unwrap_or(true);
    if !ok {
        return (StatusCode::FORBIDDEN, "origin_not_allowed").into_response();
    }
    let files = st.files_allowed(
        headers
            .get(header::ORIGIN)
            .map(|o| o.to_str().unwrap_or_default()),
    );
    upgrade
        .max_message_size(64 * 1024)
        .on_upgrade(move |socket| handle_ws(st, socket, files))
}

struct SlotGuard(Arc<HelperState>);
impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.0.sessions.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn handle_ws(st: Arc<HelperState>, mut socket: WebSocket, files: bool) {
    let send_err = |m: &str| {
        Message::Text(
            serde_json::json!({"type":"error","message":m})
                .to_string()
                .into(),
        )
    };
    if st.sessions.fetch_add(1, Ordering::Relaxed) >= MAX_SESSIONS {
        st.sessions.fetch_sub(1, Ordering::Relaxed);
        let _ = socket
            .send(send_err("Höchstzahl gleichzeitiger Wiedergaben erreicht"))
            .await;
        return;
    }
    let _slot = SlotGuard(st.clone());

    // Erste Nachricht: was soll abgespielt werden?
    let start = match tokio::time::timeout(Duration::from_secs(10), socket.recv()).await {
        Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str::<Start>(&t).ok(),
        _ => None,
    };
    let Some(start) = start else {
        let _ = socket.send(send_err("Startnachricht fehlt")).await;
        return;
    };
    let refused = match media::check_url(&start.url) {
        Err(e) => Some(format!("{e:#}")),
        Ok((_, true)) if !files => {
            Some("Dateien öffnet der Helfer nur über seine eigene Seite".to_string())
        }
        Ok(_) => None,
    };
    if let Some(m) = refused {
        let _ = socket.send(send_err(&m)).await;
        return;
    }
    let shown = alertlog::mask_url(&start.url);
    tracing::info!("Wiedergabe: {shown}");

    let stop = Arc::new(AtomicBool::new(false));
    // klein halten: lieber Bilder verwerfen als Verzögerung aufbauen
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Out>(96);
    let (ctl_tx, ctl_rx) = std::sync::mpsc::channel::<Ctl>();
    let session = Session {
        url: start.url.clone(),
        looping: start.looping,
        analyze: start.analyze,
        stop: stop.clone(),
        tx,
        ctl: ctl_rx,
    };
    let worker = std::thread::Builder::new()
        .name("media".into())
        .spawn(move || session.run());
    if worker.is_err() {
        let _ = socket
            .send(send_err("Thread konnte nicht gestartet werden"))
            .await;
        return;
    }

    loop {
        tokio::select! {
            out = rx.recv() => {
                let msg = match out {
                    Some(Out::Text(t)) => Message::Text(t.into()),
                    Some(Out::Binary(b)) => Message::Binary(b.into()),
                    None => break,
                };
                if socket.send(msg).await.is_err() {
                    break;
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(c) = serde_json::from_str::<Ctl>(&t) {
                            let _ = ctl_tx.send(c);
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    tracing::info!("Wiedergabe beendet: {shown}");
}

pub fn config_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SA_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    if let Ok(d) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(d).join("stream-analyzer");
    }
    std::env::var("HOME")
        .map(|h| PathBuf::from(h).join(".config/stream-analyzer"))
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Adresse belegen, bevor die Laufzeit startet (siehe `sandbox`)
pub fn bind(listen: SocketAddr) -> anyhow::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind(listen)
        .map_err(|e| anyhow::anyhow!("{listen} ist nicht verfügbar: {e}"))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

fn page_url(listen: SocketAddr) -> String {
    if listen.ip().is_loopback() {
        format!("http://127.0.0.1:{}/", listen.port())
    } else {
        format!("http://{listen}/")
    }
}

pub fn open_page(listen: SocketAddr) {
    open_url(&page_url(listen));
}

pub async fn run(
    listener: std::net::TcpListener,
    listen: SocketAddr,
    extra_origins: Vec<String>,
) -> anyhow::Result<()> {
    media::init();
    for o in &extra_origins {
        if !valid_origin(o) {
            anyhow::bail!("ungültiger Origin: {o} (erwartet z. B. https://align:8080)");
        }
    }
    if !listen.ip().is_loopback() {
        tracing::warn!(
            "Helfer lauscht auf {listen}: andere Rechner im Netz können ihn nutzen. Empfohlen: 127.0.0.1"
        );
    }
    let config_path = config_dir().join("helper.json");
    let config: HelperConfig = fsutil::load_json(&config_path);
    let config_mtime = std::fs::metadata(&config_path)
        .and_then(|m| m.modified())
        .ok();
    let token = crate::auth::random_hex(32);
    fsutil::atomic_write(&config_dir().join("helper.token"), token.as_bytes())?;
    let st = Arc::new(HelperState {
        listen,
        config_path,
        config: Mutex::new(config),
        config_mtime: Mutex::new(config_mtime),
        token,
        extra_origins,
        sessions: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../static/index.html")) }),
        )
        .route("/static/{*path}", get(web::static_file))
        .route("/api/hello", get(hello))
        .route(
            "/api/config",
            get(|| async {
                Json(serde_json::json!({"mode": "helper", "version": env!("CARGO_PKG_VERSION")}))
            }),
        )
        .route("/api/log/days", get(|| async { Json(alertlog::days()) }))
        .route("/api/log", get(log_day))
        .route("/pair", get(pair_page))
        .route("/api/pair", post(pair))
        .route("/api/shutdown", post(shutdown))
        .route("/ws", get(ws))
        .layer(middleware::from_fn_with_state(st.clone(), guard))
        .with_state(st.clone());
    let listener = tokio::net::TcpListener::from_std(listener)?;
    tracing::info!("Helfer bereit: {}", page_url(listen));
    axum::serve(listener, app).await?;
    Ok(())
}

fn open_url(url: &str) {
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        tracing::warn!("Browser konnte nicht geöffnet werden: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert!(valid_origin("https://align.local:8080"));
        assert!(valid_origin("http://10.0.0.5"));
        assert!(valid_origin("https://[fd00::1]:8443"));
        assert!(!valid_origin("https://a/b"));
        assert!(!valid_origin("https://user@a"));
        assert!(!valid_origin("javascript:alert(1)"));
        assert!(!valid_origin("https://"));
        assert_eq!(
            normalize_origin("HTTPS://Align:8080/"),
            "https://align:8080"
        );
    }

    #[test]
    fn local_files_only_for_own_page() {
        let mut st = HelperState {
            listen: DEFAULT_LISTEN.parse().unwrap(),
            config_path: PathBuf::from("/nicht/vorhanden"),
            config: Mutex::new(HelperConfig::default()),
            config_mtime: Mutex::new(None),
            token: String::new(),
            extra_origins: vec!["https://align:8443".into()],
            sessions: AtomicUsize::new(0),
        };
        assert!(st.origin_allowed("https://align:8443"));
        assert!(!st.files_allowed(Some("https://align:8443")));
        assert!(!st.files_allowed(Some("")));
        assert!(st.files_allowed(Some("http://127.0.0.1:8765")));
        assert!(st.files_allowed(None));
        // Lauscht der Helfer im Netz, sind Origin und Host frei wählbar
        st.listen = "0.0.0.0:8765".parse().unwrap();
        assert!(!st.files_allowed(Some("http://127.0.0.1:8765")));
        assert!(!st.files_allowed(None));
    }

    #[test]
    fn loopback_host() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8765"));
        assert!(host_is_loopback(&h));
        h.insert(header::HOST, HeaderValue::from_static("[::1]:8765"));
        assert!(host_is_loopback(&h));
        h.insert(header::HOST, HeaderValue::from_static("evil.example:8765"));
        assert!(!host_is_loopback(&h));
    }
}
