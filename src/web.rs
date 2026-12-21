//! Gemeinsame Teile beider Webserver: eingebettete Oberfläche und Sicherheits-Header.

use axum::body::Body;
use axum::extract::Path;
use axum::http::{header, HeaderValue, Response, StatusCode};
use axum::response::IntoResponse;
use include_dir::{include_dir, Dir};

static STATIC: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/static");

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

pub fn asset(path: &str) -> Response<Body> {
    match STATIC.get_file(path) {
        Some(f) => {
            let mut r = Response::new(Body::from(f.contents()));
            r.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(path)));
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            r
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn static_file(Path(path): Path<String>) -> Response<Body> {
    if path.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    asset(&path)
}

/// Sicherheits-Header für alle Antworten. `connect_src` erlaubt die Verbindung zum Helfer.
pub fn security_headers(r: &mut Response<Body>, connect_src: &str) {
    let h = r.headers_mut();
    let csp = format!(
        "default-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; \
         connect-src 'self' {connect_src}; script-src 'self'; style-src 'self'; \
         frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
    );
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
}
