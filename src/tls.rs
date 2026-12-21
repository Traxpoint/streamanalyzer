//! TLS-Material für den Controller: eigenes Zertifikat (TLS_CERT/TLS_KEY) oder einmalig
//! erzeugtes selbstsigniertes in `<DATA_DIR>/tls/`.

use anyhow::{Context, Result};
use std::path::Path;

pub fn material(
    data_dir: &Path,
    cert: Option<&Path>,
    key: Option<&Path>,
) -> Result<(Vec<u8>, Vec<u8>)> {
    if let (Some(c), Some(k)) = (cert, key) {
        let c = std::fs::read(c).with_context(|| format!("{} lesen", c.display()))?;
        let k = std::fs::read(k).with_context(|| format!("{} lesen", k.display()))?;
        return Ok((c, k));
    }
    let dir = data_dir.join("tls");
    let (cp, kp) = (dir.join("server.crt"), dir.join("server.key"));
    if let (Ok(c), Ok(k)) = (std::fs::read(&cp), std::fs::read(&kp)) {
        return Ok((c, k));
    }
    let host = hostname();
    let mut names = vec!["localhost".to_string()];
    if !host.is_empty() && host != "localhost" {
        names.push(host);
    }
    let ck = rcgen::generate_simple_self_signed(names)?;
    let (c, k) = (
        ck.cert.pem().into_bytes(),
        ck.signing_key.serialize_pem().into_bytes(),
    );
    crate::fsutil::atomic_write(&cp, &c)?;
    crate::fsutil::atomic_write(&kp, &k)?;
    tracing::info!("selbstsigniertes Zertifikat erzeugt: {}", cp.display());
    Ok((c, k))
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}
