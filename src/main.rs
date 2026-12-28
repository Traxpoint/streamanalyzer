//! StreamAnalyzer – Multiview-Player und Stream-Analyse für AV-over-IP (GPL-3.0-or-later).
//!
//! Ein Programm, zwei Rollen:
//! * `serve`  – auf dem NETGEAR Align Controller: Oberfläche, Anmeldung, Quellen, Layouts,
//!   Ereignisprotokoll. Fasst nie Mediendaten an.
//! * `helper` – auf dem PC des Nutzers: empfängt die Quellen direkt mit FFmpeg und gibt sie an
//!   den Browser weiter, der auf der GPU dekodiert. Analysiert die Ströme und protokolliert.

mod alertlog;
mod analysis;
mod apphub;
mod auth;
mod controller;
mod detail;
mod fsutil;
mod health;
mod helper;
mod media;
mod native;
mod proto;
mod sandbox;
mod sync;
mod tls;
mod ts;
mod tsduck;
mod web;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "stream-analyzer",
    version,
    about = "Multiview-Player und Stream-Analyse für AV-over-IP (GPL-3.0-or-later)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Helfer auf dem PC des Nutzers (Empfang + Analyse, nur 127.0.0.1)
    Helper {
        #[arg(long, env = "SA_LISTEN", default_value = helper::DEFAULT_LISTEN)]
        listen: SocketAddr,
        /// Zugelassener Controller, z. B. https://align:8443 (mehrfach möglich)
        #[arg(long = "allow-origin", env = "SA_ALLOW_ORIGINS", value_delimiter = ',')]
        allow_origin: Vec<String>,
        /// Oberfläche des Helfers im Browser öffnen
        #[arg(long)]
        open: bool,
    },
    /// Controller-Modus (Align Controller / Docker): Oberfläche, Anmeldung, Quellen
    Serve {
        #[arg(long, env = "LISTEN", default_value = "0.0.0.0:8443")]
        listen: SocketAddr,
        #[arg(long, env = "DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        /// Adresse des Helfers aus Sicht des Browsers
        #[arg(long, env = "HELPER_URL", default_value = "http://127.0.0.1:8765")]
        helper_url: String,
        /// https oder off (Standard als App auf dem Align Controller, der HTTPS selbst übernimmt)
        #[arg(long, env = "TLS_MODE", default_value = apphub::default_tls_mode())]
        tls_mode: String,
        #[arg(long, env = "TLS_CERT")]
        tls_cert: Option<PathBuf>,
        #[arg(long, env = "TLS_KEY")]
        tls_key: Option<PathBuf>,
    },
    /// Statusprüfung des Controllers (für den Docker-HEALTHCHECK): Exit 0, wenn /healthz "ok" liefert
    Healthcheck {
        #[arg(long, env = "LISTEN", default_value = "0.0.0.0:8443")]
        listen: SocketAddr,
        #[arg(long, env = "TLS_MODE", default_value = apphub::default_tls_mode())]
        tls_mode: String,
    },
    /// Native-Messaging-Host für die Browser-Erweiterung (wird vom Browser gestartet)
    NativeHost {
        /// Vom Browser angehängte Angaben (Manifest-Pfad und Kennung der Erweiterung)
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
        browser_args: Vec<String>,
    },
    /// Adresse `streamanalyzer:start` ausführen: Helfer im Hintergrund starten (ruft der Browser auf)
    OpenUrl { url: String },
    /// Native-Messaging-Host für Firefox einrichten (je Benutzer; das Paket richtet ihn systemweit ein)
    NativeInstall {
        /// Einträge wieder entfernen
        #[arg(long)]
        uninstall: bool,
        /// Weitere Firefox-Erweiterungs-ID zulassen
        #[arg(long = "firefox-id")]
        firefox_id: Vec<String>,
    },
    /// Host-Manifest für Native Messaging ausgeben (für Installationspakete)
    #[command(hide = true)]
    NativeManifest {
        /// Pfad des Programms, das der Browser starten soll
        #[arg(long)]
        path: String,
    },
    /// Quelle mit FFmpeg öffnen und Ströme als JSON ausgeben
    Probe { url: String },
    /// Quelle eine Zeit lang analysieren und Bericht + Ereignisse als JSON ausgeben
    Analyze {
        url: String,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// MPEG-TS nach TR 101 290 prüfen (eingebauter Analysator): Datei oder udp://…
    TsCheck {
        input: String,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    // Direkter Aufruf durch den Browser (Manifest zeigt auf das Programm selbst, ohne Startskript):
    // Firefox übergibt den Pfad des Manifests und die Kennung der Erweiterung.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if native::invoked_by_browser(&args) {
        return native::run(&args);
    }
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Helper {
            listen,
            allow_origin,
            open,
        } => {
            if open && native::running(listen) {
                // zweiter Klick auf den Menüeintrag: Der Helfer läuft schon
                helper::open_page(listen);
                return Ok(());
            }
            let listener = helper::bind(listen)?;
            // Der Browser darf die Beschränkung nicht erben, deshalb vorher; seine Anfrage wartet im Socket
            if open {
                helper::open_page(listen);
            }
            let dir = helper::config_dir();
            std::fs::create_dir_all(&dir)?;
            sandbox::restrict(sandbox::Paths {
                write: vec![dir.clone()],
                home: true,
                ..Default::default()
            });
            alertlog::init(dir.join("logs"));
            runtime()?.block_on(helper::run(listener, listen, allow_origin))
        }
        Cmd::Serve {
            listen,
            data_dir,
            helper_url,
            tls_mode,
            tls_cert,
            tls_key,
        } => {
            let tls = tls_mode != "off";
            std::fs::create_dir_all(&data_dir)?;
            apphub::write_info();
            sandbox::restrict(sandbox::Paths {
                write: vec![data_dir.clone()],
                read: [&tls_cert, &tls_key]
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
                home: false,
            });
            runtime()?.block_on(controller::run(controller::ServeOpts {
                listen,
                data_dir,
                helper_url,
                tls,
                tls_cert,
                tls_key,
            }))
        }
        Cmd::Healthcheck { listen, tls_mode } => {
            if let Err(e) = health::check(listen, tls_mode != "off") {
                eprintln!("unhealthy: {e:#}");
                std::process::exit(1);
            }
            Ok(())
        }
        Cmd::NativeHost { browser_args } => native::run(&browser_args),
        Cmd::OpenUrl { url } => native::open_url(&url),
        Cmd::NativeInstall {
            uninstall,
            firefox_id,
        } => native::install(uninstall, firefox_id),
        Cmd::NativeManifest { path } => {
            let m = native::manifest(
                std::path::Path::new(&path),
                &[native::FIREFOX_ID.to_string()],
            );
            println!("{}", serde_json::to_string_pretty(&m)?);
            Ok(())
        }
        Cmd::Probe { url } => {
            let url = local_path(url);
            restrict_cli(&url);
            println!("{}", serde_json::to_string_pretty(&media::probe(&url)?)?);
            Ok(())
        }
        Cmd::Analyze { url, seconds } => {
            let url = local_path(url);
            restrict_cli(&url);
            let report = runtime()?.block_on(media::analyze_cli(url, seconds))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Cmd::TsCheck { input, seconds } => {
            let report = if input.starts_with("udp://") || input.starts_with("rtp://") {
                ts::check_udp(&input, seconds)?
            } else {
                let data = std::fs::read(input.strip_prefix("file://").unwrap_or(&input))?;
                let mut a = ts::TsAnalyzer::new(true);
                for chunk in data.chunks(64 * 1024) {
                    a.feed(chunk, 0.0);
                }
                a.report()
            };
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
    }
}

/// Relative Dateipfade auf der Kommandozeile in absolute umwandeln
fn local_path(url: String) -> String {
    if !url.contains("://") && std::path::Path::new(&url).is_file() {
        if let Ok(p) = std::fs::canonicalize(&url) {
            return p.to_string_lossy().into_owned();
        }
    }
    url
}

/// Einmalige Aufrufe lesen nur: die genannte Datei samt Ordner (Wiedergabelisten), sonst nur Systemdateien
fn restrict_cli(url: &str) {
    let file = std::path::Path::new(url.strip_prefix("file://").unwrap_or(url));
    let dir = file.is_file().then(|| file.parent()).flatten();
    sandbox::restrict(sandbox::Paths {
        read: dir.map(|d| d.to_path_buf()).into_iter().collect(),
        ..Default::default()
    });
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}
