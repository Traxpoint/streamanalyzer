//! Dateien sicher schreiben und lesen (Erkenntnis aus AV Pilot: nie halb geschriebene
//! Konfiguration, kaputte Dateien nie still durch leere Daten ersetzen).

use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::io::Write;
use std::path::Path;

/// Schreibt atomar: temporäre Datei (0600), fsync, rename.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("{} anlegen", dir.display()))?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .with_context(|| format!("{} öffnen", tmp.display()))?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    if path.exists() {
        let _ = std::fs::copy(path, path.with_extension("bak"));
    }
    std::fs::rename(&tmp, path).with_context(|| format!("{} ersetzen", path.display()))?;
    Ok(())
}

/// Öffnet eine Protokolldatei zum Anhängen, nur für den eigenen Benutzer lesbar (0600).
pub fn open_append_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let f = opts.open(path)?;
    restrict(path);
    Ok(f)
}

/// Nimmt anderen Benutzern den Zugriff auf eine vorhandene Datei (0600).
pub fn restrict(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub fn save_json<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(v)?)
}

/// Lädt JSON; fehlt die Datei → Standardwert. Ist sie kaputt, wird sie als
/// `*.defekt-<Zeit>` beiseitegelegt und die `.bak` versucht – nie still leere Daten.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let read = |p: &Path| -> Option<Result<T, serde_json::Error>> {
        std::fs::read(p).ok().map(|b| serde_json::from_slice(&b))
    };
    match read(path) {
        None => T::default(),
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let broken = path.with_extension(format!("defekt-{stamp}"));
            tracing::error!(
                "{} unlesbar ({e}), gesichert als {}",
                path.display(),
                broken.display()
            );
            let _ = std::fs::copy(path, &broken);
            match read(&path.with_extension("bak")) {
                Some(Ok(v)) => v,
                _ => T::default(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_broken_file() {
        let dir = std::env::temp_dir().join(format!("sa-fsutil-{}", std::process::id()));
        let p = dir.join("x.json");
        save_json(&p, &vec![1, 2, 3]).unwrap();
        save_json(&p, &vec![4]).unwrap();
        assert_eq!(load_json::<Vec<i32>>(&p), vec![4]);
        std::fs::write(&p, b"{kaputt").unwrap();
        // .bak enthält den vorherigen Stand
        assert_eq!(load_json::<Vec<i32>>(&p), vec![1, 2, 3]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
