//! Controller-Modus: läuft auf dem NETGEAR Align Controller (oder einem anderen Server).
//!
//! Liefert Oberfläche, Anmeldung, Quellenliste, Layouts je Benutzer und die Downloads des
//! Helfers. Er fasst **nie** Mediendaten an: es gibt bewusst keinen Endpunkt, der eine
//! Quelle öffnet, abruft oder weiterleitet. Die Wiedergabe läuft im Browser des Nutzers
//! über den Helfer auf dessen PC.

use crate::apphub::{self, CookiePath};
use crate::auth::{Auth, Who};
use crate::sync::lk;
use crate::{fsutil, web};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Response, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Semaphore, SemaphorePermit};

const COOKIE: &str = "sa_session";
const MAX_SOURCES: usize = 500;
pub const MAX_TILES: usize = 6;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub group: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Tile {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub muted: bool,
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    /// 1, 2, 4 oder 6 Fenster
    #[serde(default)]
    pub count: u8,
    #[serde(default)]
    pub tiles: Vec<Tile>,
}

pub struct Ctrl {
    pub data_dir: PathBuf,
    pub auth: Auth,
    pub sources: Mutex<Vec<Source>>,
    pub helper_url: String,
    pub secure_cookie: bool,
    /// Begrenzt gleichzeitige Passwort-Berechnungen (PBKDF2), damit Anmeldeversuche weder die
    /// CPU auslasten noch unbegrenzt Einträge in der Login-Bremse anlegen.
    pub kdf: Semaphore,
}

const KDF_PARALLEL: usize = 2;
const KDF_WAIT: Duration = Duration::from_secs(10);
/// Anmeldung und Passwortwechsel brauchen nur wenige Bytes
const AUTH_BODY: usize = 16 * 1024;

impl Ctrl {
    async fn kdf_slot(&self) -> Option<SemaphorePermit<'_>> {
        tokio::time::timeout(KDF_WAIT, self.kdf.acquire())
            .await
            .ok()?
            .ok()
    }
    fn sources_path(&self) -> PathBuf {
        self.data_dir.join("sources.json")
    }
    fn layout_path(&self, user: &str) -> PathBuf {
        let safe: String = user
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.data_dir.join("layouts").join(format!("{safe}.json"))
    }
    fn download_dirs(&self) -> Vec<PathBuf> {
        vec![
            self.data_dir.join("downloads"),
            PathBuf::from("/opt/stream-analyzer/downloads"),
        ]
    }
}

fn err(code: StatusCode, e: &str) -> Response<Body> {
    (code, Json(serde_json::json!({"error": e}))).into_response()
}

fn token_from(headers: &HeaderMap) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies.split(';').find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == COOKIE).then(|| v.to_string())
    })
}

/// Anmeldung + CSRF-Schutz für alle /api-Endpunkte.
async fn guard(State(st): State<Arc<Ctrl>>, mut req: Request, next: Next) -> Response<Body> {
    let path = req.uri().path().to_string();
    // Schreibende Anfragen nur von der eigenen Seite (Origin muss zum Host passen)
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let h = req.headers();
        // HTTP/2 hat keinen Host-Header, sondern :authority (steht in der URI)
        let host = h
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .or_else(|| req.uri().authority().map(|a| a.to_string()))
            .unwrap_or_default();
        let host = host.as_str();
        let origin = h.get(header::ORIGIN).and_then(|v| v.to_str().ok());
        if let Some(o) = origin {
            let o_host = o.split_once("://").map(|x| x.1).unwrap_or("");
            // Proxys ersetzen oft den Host. Sec-Fetch-Site setzt nur der Browser selbst, Skripte können es nicht.
            let same_origin = h
                .get("sec-fetch-site")
                .is_some_and(|v| v.as_bytes() == b"same-origin");
            if !same_origin && !o_host.eq_ignore_ascii_case(host) {
                return err(StatusCode::FORBIDDEN, "bad_origin");
            }
        }
    }
    let public = matches!(
        path.as_str(),
        "/api/auth/login" | "/api/auth/status" | "/api/config" | "/healthz" | "/health"
    ) || !path.starts_with("/api/") && !path.starts_with("/downloads");
    if !public {
        let who = token_from(req.headers()).and_then(|t| st.auth.who(&t));
        match who {
            None => return err(StatusCode::UNAUTHORIZED, "not_logged_in"),
            Some(w)
                if w.must_change_password
                    && path != "/api/auth/password"
                    && path != "/api/auth/logout" =>
            {
                return err(StatusCode::FORBIDDEN, "password_change_required")
            }
            Some(w) => {
                req.extensions_mut().insert(w);
            }
        }
    }
    let mut r = next.run(req).await;
    // Die Seite darf sich mit dem Helfer auf dem eigenen PC verbinden – mit nichts anderem
    let helper = helper_csp(&st.helper_url);
    web::security_headers(&mut r, &helper);
    r
}

fn helper_csp(url: &str) -> String {
    let hostport = url
        .split_once("://")
        .map(|x| x.1)
        .unwrap_or("127.0.0.1:8765")
        .trim_end_matches('/');
    format!("http://{hostport} ws://{hostport}")
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

async fn login(
    State(st): State<Arc<Ctrl>>,
    axum::Extension(path): axum::Extension<CookiePath>,
    headers: HeaderMap,
    Json(b): Json<LoginBody>,
) -> Response<Body> {
    let Some(_slot) = st.kdf_slot().await else {
        return err(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    };
    let st2 = st.clone();
    let res = tokio::task::spawn_blocking(move || st2.auth.login(&b.username, &b.password)).await;
    match res {
        Ok(Ok(token)) => {
            let who = st.auth.who(&token);
            let mut r = Json(serde_json::json!({"ok": true, "user": who})).into_response();
            // Hinter einem HTTPS-Proxy zeigt nur der Origin des Browsers, dass die Seite verschlüsselt ist
            let secure = st.secure_cookie
                || headers
                    .get(header::ORIGIN)
                    .is_some_and(|o| o.as_bytes().starts_with(b"https://"));
            let cookie = format!(
                "{COOKIE}={token}; Path={}; HttpOnly; SameSite=Strict{}",
                path.0,
                if secure { "; Secure" } else { "" }
            );
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                r.headers_mut().insert(header::SET_COOKIE, v);
            }
            r
        }
        Ok(Err(e)) => err(StatusCode::UNAUTHORIZED, &e.to_string()),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}

async fn logout(
    State(st): State<Arc<Ctrl>>,
    axum::Extension(path): axum::Extension<CookiePath>,
    headers: HeaderMap,
) -> Response<Body> {
    if let Some(t) = token_from(&headers) {
        st.auth.logout(&t);
    }
    let mut r = Json(serde_json::json!({"ok": true})).into_response();
    let cookie = format!(
        "{COOKIE}=; Path={}; Max-Age=0; HttpOnly; SameSite=Strict",
        path.0
    );
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    r
}

async fn status(State(st): State<Arc<Ctrl>>, headers: HeaderMap) -> Json<serde_json::Value> {
    let who = token_from(&headers).and_then(|t| st.auth.who(&t));
    Json(serde_json::json!({"user": who}))
}

#[derive(Deserialize)]
struct PwBody {
    old: String,
    new: String,
}

async fn password(
    State(st): State<Arc<Ctrl>>,
    headers: HeaderMap,
    Json(b): Json<PwBody>,
) -> Response<Body> {
    let Some(token) = token_from(&headers) else {
        return err(StatusCode::UNAUTHORIZED, "not_logged_in");
    };
    let Some(_slot) = st.kdf_slot().await else {
        return err(StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    };
    let st2 = st.clone();
    match tokio::task::spawn_blocking(move || st2.auth.change_password(&token, &b.old, &b.new))
        .await
    {
        Ok(Ok(())) => Json(serde_json::json!({"ok": true})).into_response(),
        Ok(Err(e)) => err(StatusCode::BAD_REQUEST, &e.to_string()),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
}

async fn config(State(st): State<Arc<Ctrl>>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "mode": "controller",
        "version": env!("CARGO_PKG_VERSION"),
        "helper_url": st.helper_url,
        "max_tiles": MAX_TILES,
    }))
}

async fn get_sources(State(st): State<Arc<Ctrl>>) -> Json<Vec<Source>> {
    Json(lk(&st.sources).clone())
}

/// Prüft eine Quelle. Der Controller öffnet sie nie – nur Plausibilität der Adresse.
fn validate_source(s: &mut Source) -> Result<(), String> {
    s.name = s.name.trim().chars().take(80).collect();
    s.group = s.group.trim().chars().take(80).collect();
    s.url = s.url.trim().to_string();
    if s.name.is_empty() {
        return Err("name_required".into());
    }
    let (_, is_file) = crate::media::check_url(&s.url).map_err(|e| e.to_string())?;
    if is_file {
        return Err("file_not_allowed".into());
    }
    if s.id.is_empty() {
        s.id = crate::auth::random_hex(8);
    }
    Ok(())
}

async fn put_sources(
    State(st): State<Arc<Ctrl>>,
    axum::Extension(who): axum::Extension<Who>,
    Json(mut list): Json<Vec<Source>>,
) -> Response<Body> {
    if !who.admin {
        return err(StatusCode::FORBIDDEN, "admin_required");
    }
    if list.len() > MAX_SOURCES {
        return err(StatusCode::BAD_REQUEST, "too_many_sources");
    }
    for s in list.iter_mut() {
        if let Err(e) = validate_source(s) {
            return err(StatusCode::BAD_REQUEST, &e);
        }
    }
    if let Err(e) = fsutil::save_json(&st.sources_path(), &list) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string());
    }
    *lk(&st.sources) = list.clone();
    Json(list).into_response()
}

async fn get_layout(
    State(st): State<Arc<Ctrl>>,
    axum::Extension(who): axum::Extension<Who>,
) -> Json<Layout> {
    Json(fsutil::load_json(&st.layout_path(&who.name)))
}

async fn put_layout(
    State(st): State<Arc<Ctrl>>,
    axum::Extension(who): axum::Extension<Who>,
    Json(mut l): Json<Layout>,
) -> Response<Body> {
    if !matches!(l.count, 1 | 2 | 4 | 6) {
        l.count = 4;
    }
    l.tiles.truncate(MAX_TILES);
    for t in l.tiles.iter_mut() {
        t.volume = t.volume.clamp(0.0, 1.0);
        t.name = t.name.chars().take(80).collect();
        if !t.url.is_empty() && crate::media::check_url(&t.url).is_err() {
            t.url.clear();
        }
    }
    match fsutil::save_json(&st.layout_path(&who.name), &l) {
        Ok(()) => Json(l).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn valid_file_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && !n.starts_with('.')
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
}

async fn list_downloads(State(st): State<Arc<Ctrl>>) -> Json<Vec<serde_json::Value>> {
    let mut out = Vec::new();
    for dir in st.download_dirs() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_file()
                && valid_file_name(&name)
                && !out.iter().any(|v: &serde_json::Value| v["name"] == name)
            {
                out.push(serde_json::json!({"name": name, "size": meta.len()}));
            }
        }
    }
    Json(out)
}

async fn download(State(st): State<Arc<Ctrl>>, Path(name): Path<String>) -> Response<Body> {
    if !valid_file_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    for dir in st.download_dirs() {
        let p = dir.join(&name);
        if let Ok(data) = tokio::fs::read(&p).await {
            let mut r = Response::new(Body::from(data));
            let h = r.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            );
            if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
                h.insert(header::CONTENT_DISPOSITION, v);
            }
            return r;
        }
    }
    StatusCode::NOT_FOUND.into_response()
}

/// Ereignis aus der Analyse, vom Browser gemeldet (nur Metadaten, keine Mediendaten)
#[derive(Debug, Deserialize, Serialize)]
pub struct ClientEvent {
    pub ts: u64,
    pub level: String,
    pub code: String,
    #[serde(default)]
    pub phase: String,
    pub message: String,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub tile: String,
}

fn clip(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

async fn post_events(
    axum::Extension(who): axum::Extension<Who>,
    Json(list): Json<Vec<ClientEvent>>,
) -> Response<Body> {
    if list.len() > 200 {
        return err(StatusCode::BAD_REQUEST, "too_many_events");
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    for e in list {
        if !matches!(e.level.as_str(), "info" | "warn" | "error") {
            continue;
        }
        // Zeit des Clients nur übernehmen, wenn plausibel (±1 Tag)
        let ts = if e.ts.abs_diff(now) < 86_400_000 {
            e.ts
        } else {
            now
        };
        let v = serde_json::json!({
            "ts": ts,
            "level": e.level,
            "code": clip(&e.code, 40),
            "phase": clip(&e.phase, 10),
            "message": clip(&e.message, 300),
            "value": e.value.filter(|v| v.is_finite()),
            "tool": clip(&e.tool, 20),
            "source": clip(&crate::alertlog::mask_url(&e.source), 300),
            "tile": clip(&crate::alertlog::mask_url(&e.tile), 80),
            "user": who.name,
        });
        crate::alertlog::write_value(ts, &v);
    }
    Json(serde_json::json!({"ok": true})).into_response()
}

#[derive(Deserialize)]
struct EventQuery {
    date: Option<String>,
    limit: Option<usize>,
}

async fn get_events(
    axum::extract::Query(q): axum::extract::Query<EventQuery>,
) -> Json<serde_json::Value> {
    let today = crate::alertlog::day(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    );
    let date = q.date.unwrap_or(today);
    Json(serde_json::json!({
        "days": crate::alertlog::days(),
        "date": date,
        "events": crate::alertlog::read_day(&date, q.limit.unwrap_or(2000).min(20_000)),
    }))
}

/// `base`: Pfad, unter dem ein Proxy die Oberfläche ausliefert (siehe `apphub`)
pub fn router(st: Arc<Ctrl>, base: Option<String>) -> Router {
    // Der Präfix muss vor dem Routing weg, deshalb liegt die Schicht um einen eigenen Router
    Router::new()
        .fallback_service(routes(st))
        .layer(middleware::from_fn(move |req, next| {
            apphub::strip_prefix(base.clone(), req, next)
        }))
}

fn routes(st: Arc<Ctrl>) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../static/index.html")) }),
        )
        .route("/static/{*path}", get(web::static_file))
        .route("/healthz", get(|| async { "ok" }))
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/api/config", get(config))
        .route(
            "/api/auth/login",
            post(login).layer(DefaultBodyLimit::max(AUTH_BODY)),
        )
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/status", get(status))
        .route(
            "/api/auth/password",
            post(password).layer(DefaultBodyLimit::max(AUTH_BODY)),
        )
        .route("/api/sources", get(get_sources).put(put_sources))
        .route("/api/layout", get(get_layout).put(put_layout))
        .route("/api/events", get(get_events).post(post_events))
        .route("/api/downloads", get(list_downloads))
        .route("/downloads/{name}", get(download))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn_with_state(st.clone(), guard))
        .with_state(st)
}

pub struct ServeOpts {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    pub helper_url: String,
    pub tls: bool,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
}

pub async fn run(o: ServeOpts) -> anyhow::Result<()> {
    std::fs::create_dir_all(&o.data_dir)?;
    crate::alertlog::init(o.data_dir.join("events"));
    let auth = Auth::load(&o.data_dir)?;
    let sources: Vec<Source> = fsutil::load_json(&o.data_dir.join("sources.json"));
    let st = Arc::new(Ctrl {
        data_dir: o.data_dir.clone(),
        auth,
        sources: Mutex::new(sources),
        helper_url: o.helper_url.clone(),
        secure_cookie: o.tls,
        kdf: Semaphore::new(KDF_PARALLEL),
    });
    let base = apphub::base_path();
    if let Some(b) = &base {
        tracing::info!("Pfad der Oberfläche: {b}/");
    }
    let app = router(st, base);
    if o.tls {
        let (cert, key) =
            crate::tls::material(&o.data_dir, o.tls_cert.as_deref(), o.tls_key.as_deref())?;
        let cfg = axum_server::tls_rustls::RustlsConfig::from_pem(cert, key).await?;
        tracing::info!("Controller bereit: https://{}/", o.listen);
        axum_server::bind_rustls(o.listen, cfg)
            .serve(app.into_make_service())
            .await?;
    } else {
        if apphub::is_app() {
            tracing::info!("App auf dem Align Controller: HTTPS übernimmt der Controller");
        } else {
            tracing::warn!("TLS aus: Anmeldedaten gehen unverschlüsselt über das Netz");
        }
        tracing::info!("Controller bereit: http://{}/", o.listen);
        let listener = tokio::net::TcpListener::bind(o.listen).await?;
        axum::serve(listener, app).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_validated() {
        let mut s = Source {
            name: " Kamera 1 ".into(),
            url: "srt://10.0.0.2:9000".into(),
            ..Default::default()
        };
        validate_source(&mut s).unwrap();
        assert_eq!(s.name, "Kamera 1");
        assert_eq!(s.id.len(), 16);
        let mut f = Source {
            name: "x".into(),
            url: "/etc/passwd".into(),
            ..Default::default()
        };
        assert!(validate_source(&mut f).is_err());
        f.url = "FILE:///etc/passwd".into();
        assert!(validate_source(&mut f).is_err());
    }

    #[test]
    fn file_names() {
        assert!(valid_file_name("stream-analyzer_0.3.0+deb13_amd64.deb"));
        assert!(!valid_file_name("../x"));
        assert!(!valid_file_name(".hidden"));
    }

    #[test]
    fn csp_for_helper() {
        assert_eq!(
            helper_csp("http://127.0.0.1:8765/"),
            "http://127.0.0.1:8765 ws://127.0.0.1:8765"
        );
    }
}
