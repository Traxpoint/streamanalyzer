//! Betrieb als App auf dem NETGEAR Align Controller oder hinter einem anderen Reverse-Proxy.
//!
//! * **Pfad-Präfix:** Der Proxy liefert die Oberfläche unter einem Unterpfad aus (`/apps/<APP_NAME>/`, sonst
//!   `BASE_PATH` oder `X-Forwarded-Prefix`). Anfragen werden mit und ohne Präfix angenommen; die Oberfläche
//!   nutzt nur relative Adressen und muss ihn nicht kennen.
//! * **App-Betrieb** (`APP_ID` gesetzt): HTTPS übernimmt der Controller, Standard ist daher `TLS_MODE=off`.
//! * **Info-Datei:** `align-app.json` im Ordner `ALIGN_HOST_DIR`, sofern es ihn gibt.

use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::path::{Path, PathBuf};

fn env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Läuft das Programm als App auf dem Align Controller?
pub fn is_app() -> bool {
    env("APP_ID").is_some()
}

pub fn default_tls_mode() -> &'static str {
    if is_app() {
        "off"
    } else {
        "https"
    }
}

/// `/a/b` ohne Schrägstrich am Ende; `None` bei leeren oder ungültigen Angaben
fn normalize_prefix(raw: &str) -> Option<String> {
    let p = raw.trim().trim_end_matches('/');
    let ok = p.starts_with('/')
        && p.len() <= 128
        && p[1..]
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..")
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/-._~".contains(c));
    ok.then(|| p.to_string())
}

/// Fest eingestellter Präfix: `BASE_PATH`, sonst aus `APP_NAME`
pub fn base_path() -> Option<String> {
    match env("BASE_PATH") {
        Some(p) => normalize_prefix(&p),
        None => env("APP_NAME").and_then(|n| normalize_prefix(&format!("/apps/{n}"))),
    }
}

/// Cookie-Pfad der Anfrage. Nur wenn der Präfix sicher auch im Browser gilt, bekommen ihn andere Apps
/// unter derselben Adresse nicht mitgeschickt; sonst `/`, damit die Anmeldung immer funktioniert.
#[derive(Clone)]
pub struct CookiePath(pub String);

fn forwarded_prefix(h: &HeaderMap) -> Option<String> {
    h.get("x-forwarded-prefix")
        .and_then(|v| v.to_str().ok())
        .and_then(normalize_prefix)
}

/// Vor dem Routing: Präfix abschneiden. Der nackte Präfix wird auf `<präfix>/` umgeleitet, sonst zeigen die
/// relativen Adressen der Oberfläche eine Ebene zu hoch.
pub async fn strip_prefix(configured: Option<String>, mut req: Request, next: Next) -> Response {
    let forwarded = forwarded_prefix(req.headers());
    let mut cookie_path = forwarded.clone();
    for p in [forwarded, configured].into_iter().flatten() {
        let Some(rest) = req.uri().path().strip_prefix(p.as_str()) else {
            continue;
        };
        let query = req
            .uri()
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default();
        if rest.is_empty() {
            let mut r = StatusCode::PERMANENT_REDIRECT.into_response();
            if let Ok(v) = HeaderValue::from_str(&format!("{p}/{query}")) {
                r.headers_mut().insert(header::LOCATION, v);
            }
            return r;
        }
        if !rest.starts_with('/') {
            continue;
        }
        let path_and_query = format!("{rest}{query}").parse().ok();
        let mut parts = req.uri().clone().into_parts();
        if path_and_query.is_some() {
            parts.path_and_query = path_and_query;
            if let Ok(u) = Uri::from_parts(parts) {
                *req.uri_mut() = u;
            }
        }
        cookie_path = Some(p);
        break;
    }
    req.extensions_mut()
        .insert(CookiePath(cookie_path.unwrap_or_else(|| "/".into())));
    next.run(req).await
}

fn info(created_at: &str) -> serde_json::Value {
    serde_json::json!({
        "APP_NAME": env("APP_NAME").unwrap_or_else(|| "stream-analyzer".into()),
        "APP_ID": env("APP_ID").unwrap_or_default(),
        "CREATED_AT": created_at,
        "APP_VERSION": env!("CARGO_PKG_VERSION"),
        "WEB_PATH": format!("{}/", base_path().unwrap_or_default()),
    })
}

/// Schreibt `align-app.json` beim Start. Muss vor `sandbox::restrict` laufen: danach ist der Ordner gesperrt.
pub fn write_info() {
    let dir = env("ALIGN_HOST_DIR").map_or_else(|| PathBuf::from("/align-host"), PathBuf::from);
    if !dir.is_dir() {
        return;
    }
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    match write_info_to(&dir, &iso_time(ms)) {
        Ok(()) => tracing::info!("{}/align-app.json geschrieben", dir.display()),
        Err(e) => tracing::warn!("{}/align-app.json nicht schreibbar: {e}", dir.display()),
    }
}

fn write_info_to(dir: &Path, created_at: &str) -> std::io::Result<()> {
    let tmp = dir.join(".align-app.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&info(created_at))?)?;
    std::fs::rename(&tmp, dir.join("align-app.json"))
}

/// `2026-12-26T15:48:24.123Z`
fn iso_time(ms: u64) -> String {
    let s = ms / 1000;
    format!(
        "{}T{:02}:{:02}:{:02}.{:03}Z",
        crate::alertlog::day(ms),
        s / 3600 % 24,
        s / 60 % 60,
        s % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes() {
        assert_eq!(
            normalize_prefix("/apps/stream-analyzer/").as_deref(),
            Some("/apps/stream-analyzer")
        );
        for bad in [
            "",
            "/",
            "apps",
            "/a/../b",
            "//evil.example",
            "/a\"><script>",
        ] {
            assert_eq!(normalize_prefix(bad), None, "{bad}");
        }
    }

    #[test]
    fn info_file() {
        let d = std::env::temp_dir().join(format!("sa-align-{}", crate::auth::random_hex(8)));
        std::fs::create_dir_all(&d).unwrap();
        write_info_to(&d, &iso_time(1_798_300_104_123)).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(d.join("align-app.json")).unwrap()).unwrap();
        assert_eq!(v["CREATED_AT"], "2026-12-26T15:48:24.123Z");
        for k in ["APP_NAME", "APP_ID", "APP_VERSION", "WEB_PATH"] {
            assert!(v[k].is_string(), "{k}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
