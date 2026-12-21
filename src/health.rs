//! `stream-analyzer healthcheck`: Statusprüfung für Docker/Align Controller ohne Shell.
//! Fragt `/healthz` des laufenden Controllers über 127.0.0.1 ab (HTTPS ohne
//! Zertifikatsprüfung, da nur Loopback; oder HTTP bei TLS_MODE=off) und endet mit 0 bei "ok".

use anyhow::{bail, Context, Result};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

// ring wie im Rest des Programms (siehe main.rs)
#[allow(deprecated)]
pub fn check(listen: SocketAddr, tls: bool) -> Result<()> {
    let addr = SocketAddr::new([127, 0, 0, 1].into(), listen.port());
    let mut tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .with_context(|| format!("{addr} nicht erreichbar"))?;
    tcp.set_read_timeout(Some(Duration::from_secs(4)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(4)))?;
    let req = format!(
        "GET /healthz HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        listen.port()
    );
    let mut resp = Vec::new();
    if tls {
        let cfg = rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify))
            .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from("127.0.0.1")?.to_owned();
        let conn = rustls::ClientConnection::new(Arc::new(cfg), name)?;
        let mut s = rustls::StreamOwned::new(conn, tcp);
        s.write_all(req.as_bytes())?;
        // Manche Server schließen ohne close_notify – was bis dahin gelesen wurde, zählt
        let _ = s.read_to_end(&mut resp);
    } else {
        tcp.write_all(req.as_bytes())?;
        tcp.read_to_end(&mut resp)?;
    }
    let text = String::from_utf8_lossy(&resp);
    let ok_status = text.starts_with("HTTP/1.1 200") || text.starts_with("HTTP/1.0 200");
    let body = text.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
    if !ok_status || body.trim() != "ok" {
        bail!(
            "unerwartete Antwort: {}",
            text.lines().next().unwrap_or("(leer)")
        );
    }
    Ok(())
}

/// Nur für die Verbindung zu 127.0.0.1 im selben Container: das Zertifikat ist meist
/// selbstsigniert, geprüft wird nur, dass der Dienst antwortet.
#[derive(Debug)]
struct NoVerify;

impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    #[allow(deprecated)]
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
