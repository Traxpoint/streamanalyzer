//! Selbstbeschränkung des Dateizugriffs mit Landlock (Linux ≥ 5.13, ohne Root-Rechte).
//!
//! Das Programm verarbeitet fremde Mediendaten mit FFmpeg. Findet jemand darin eine Lücke, soll er nicht an
//! SSH-Schlüssel, Browserprofile oder andere Dateien des Benutzers kommen. Geschrieben wird nur in den eigenen
//! Datenordner; gelesen werden System, Datenträger und die sichtbaren Ordner im Home, nichts Verstecktes.
//!
//! Die Regeln gelten für den aufrufenden Thread und alles, was er danach startet. `restrict` muss deshalb vor der
//! tokio-Laufzeit laufen, und ein Browser darf nicht erst danach gestartet werden.
//! Nicht erfasst: Netzwerk (Quellen können überall liegen) und Unix-Sockets.
//! `SA_SANDBOX=off` schaltet die Beschränkung ab.

use landlock::{
    Access, AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr,
    RulesetCreated, RulesetCreatedAttr, RulesetStatus, Scope, ABI,
};
use std::path::{Path, PathBuf};

const ABI_FS: ABI = ABI::V5;

/// Ordner direkt unter `/`, die nicht pauschal lesbar sein sollen (`/home`, `/run`, `/dev` siehe `system_rules`)
const ROOT_EXCLUDED: &[&str] = &["home", "root", "run", "dev", "boot", "var", "lost+found"];

/// Geräte für GPU-Dekodierung und Grundfunktionen – ohne Kamera, Mikrofon, Datenträger
const DEVICES: &[&str] = &[
    "null", "zero", "full", "random", "urandom", "shm", "dri", "kfd",
];

#[derive(Default)]
pub struct Paths {
    /// Eigene Ordner: lesen und schreiben (müssen schon bestehen)
    pub write: Vec<PathBuf>,
    /// Zusätzlich lesbar, z. B. eigene Zertifikate
    pub read: Vec<PathBuf>,
    /// Sichtbare Dateien und Ordner im Home lesen (Mediendateien im Helfer)
    pub home: bool,
}

pub fn restrict(paths: Paths) {
    if std::env::var("SA_SANDBOX").as_deref() == Ok("off") {
        tracing::warn!("Beschränkung des Dateizugriffs ist abgeschaltet (SA_SANDBOX=off)");
        return;
    }
    load_nvidia_uvm();
    match apply(&paths) {
        Ok(RulesetStatus::NotEnforced) => {
            tracing::warn!("Dateizugriff nicht beschränkt: Der Kernel bietet kein Landlock")
        }
        Ok(_) => tracing::info!("Dateizugriff auf das Notwendige beschränkt (Landlock)"),
        Err(e) => tracing::warn!("Dateizugriff nicht beschränkt: {e}"),
    }
}

fn apply(paths: &Paths) -> Result<RulesetStatus, landlock::RulesetError> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    let run = read | AccessFs::Execute;
    let device = read | AccessFs::WriteFile | AccessFs::IoctlDev;
    let all = AccessFs::from_all(ABI_FS);

    let mut rs = Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(all)?
        .scope(Scope::Signal)?
        .create()?;
    for p in system_dirs() {
        rs = allow(rs, &p, read)?;
    }
    for p in ["/usr", "/opt", "/bin", "/sbin", "/lib", "/lib64"] {
        rs = allow(rs, Path::new(p), run)?;
    }
    if let Some(dir) = crate::tsduck::program_dir() {
        rs = allow(rs, &dir, run)?;
    }
    for p in devices() {
        // /dev/shm ist ein Ordner, in dem die GPU-Treiber Dateien anlegen
        let access = if p.ends_with("shm") { all } else { device };
        rs = allow(rs, &p, access)?;
    }
    if paths.home {
        for p in home_entries() {
            rs = allow(rs, &p, read)?;
        }
    }
    for p in &paths.read {
        rs = allow(rs, p, read)?;
    }
    for p in &paths.write {
        rs = allow(rs, p, all)?;
    }
    Ok(rs.restrict_self()?.ruleset)
}

/// Regel hinzufügen; fehlende oder unlesbare Pfade überspringen
fn allow(
    rs: RulesetCreated,
    path: &Path,
    access: BitFlags<AccessFs>,
) -> Result<RulesetCreated, landlock::RulesetError> {
    let Ok(fd) = PathFd::new(path) else {
        return Ok(rs);
    };
    // Ordnerrechte an einer Datei lehnt der Kernel ab
    let access = if path.is_dir() {
        access
    } else {
        access & AccessFs::from_file(ABI_FS)
    };
    rs.add_rule(PathBeneath::new(fd, access))
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn system_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").and_then(|h| Path::new(&h).canonicalize().ok());
    let mut v: Vec<PathBuf> = entries(Path::new("/"))
        .into_iter()
        .filter(|p| p.is_dir() && !ROOT_EXCLUDED.contains(&name(p).as_str()))
        // Liegt das Home woanders als unter /home, gelten auch dort nur die Regeln fürs Home
        .filter(|p| !home.as_ref().is_some_and(|h| h.starts_with(p)))
        .collect();
    v.extend(
        [
            "/var/tmp",
            "/run/media",
            // Namensauflösung: /etc/resolv.conf zeigt oft hierhin
            "/run/systemd/resolve",
            "/run/NetworkManager",
            "/run/resolvconf",
            "/run/udev",
        ]
        .map(PathBuf::from),
    );
    // im Dateimanager eingebundene Netzlaufwerke
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") {
        v.push(Path::new(&d).join("gvfs"));
        v.push(Path::new(&d).join("kio-fuse"));
    }
    if let Some(d) = std::env::var_os("LD_LIBRARY_PATH") {
        v.extend(std::env::split_paths(&d).filter(|p| p.is_absolute()));
    }
    v
}

fn devices() -> Vec<PathBuf> {
    entries(Path::new("/dev"))
        .into_iter()
        .filter(|p| {
            let n = name(p);
            DEVICES.contains(&n.as_str()) || n.starts_with("nvidia")
        })
        .collect()
}

fn home_entries() -> Vec<PathBuf> {
    std::env::var_os("HOME")
        .map(|h| entries(Path::new(&h)))
        .unwrap_or_default()
        .into_iter()
        .filter(|p| {
            // Auch das Ziel eines Verweises darf nicht versteckt sein
            let real = p.canonicalize().unwrap_or_else(|_| p.clone());
            !name(p).starts_with('.') && !name(&real).starts_with('.')
        })
        .collect()
}

/// CUDA lädt sein Kernelmodul sonst selbst nach, über ein setuid-Programm. Das geht unter Landlock nicht mehr.
fn load_nvidia_uvm() {
    if Path::new("/dev/nvidiactl").exists() && !Path::new("/dev/nvidia-uvm").exists() {
        let _ = std::process::Command::new("nvidia-modprobe")
            .args(["-c", "0", "-u"])
            .status();
    }
}
