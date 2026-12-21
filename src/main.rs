//! StreamAnalyzer – Multiview-Player und Stream-Analyse für AV-over-IP (GPL-3.0-or-later).
//!
//! Ein Programm, zwei Rollen:
//! * `serve`  – auf dem NETGEAR Align Controller: Oberfläche, Anmeldung, Quellen, Layouts,
//!   Ereignisprotokoll. Fasst nie Mediendaten an.
//! * `helper` – auf dem PC des Nutzers: empfängt die Quellen direkt mit FFmpeg und gibt sie an
//!   den Browser weiter, der auf der GPU dekodiert. Analysiert die Ströme und protokolliert.

mod alertlog;
mod analysis;
mod auth;
mod controller;
mod fsutil;
mod health;
mod helper;
mod media;
mod native;
mod proto;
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
        /// https (Standard) oder off
        #[arg(long, env = "TLS_MODE", default_value = "https")]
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
        #[arg(long, env = "TLS_MODE", default_value = "https")]
        tls_mode: String,
    },
    /// Native-Messaging-Host für die Browser-Erweiterung (wird vom Browser gestartet)
    NativeHost {
        /// Vom Browser angehängte Angaben (Origin der Erweiterung bzw. Manifest-Pfad)
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, hide = true)]
        browser_args: Vec<String>,
    },
    /// Native-Messaging-Host für Chrome, Edge, Chromium und Firefox einrichten
    NativeInstall {
        /// Einträge wieder entfernen
        #[arg(long)]
        uninstall: bool,
        /// Weitere Chrome/Edge-Erweiterungs-ID zulassen (z. B. aus dem Chrome Web Store)
        #[arg(long = "chrome-id")]
        chrome_id: Vec<String>,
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
        /// Manifest für Firefox statt Chrome/Edge/Chromium
        #[arg(long)]
        firefox: bool,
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
    // Chrome/Edge übergeben "chrome-extension://<id>/", Firefox den Pfad des Manifests + die ID.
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
            alertlog::init(helper::config_dir().join("logs"));
            runtime()?.block_on(helper::run(listen, allow_origin, open))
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
        Cmd::NativeInstall {
            uninstall,
            chrome_id,
            firefox_id,
        } => native::install(uninstall, chrome_id, firefox_id),
        Cmd::NativeManifest { path, firefox } => {
            let m = native::manifest(
                std::path::Path::new(&path),
                firefox,
                &[native::CHROME_ID.to_string()],
                &[native::FIREFOX_ID.to_string()],
            );
            println!("{}", serde_json::to_string_pretty(&m)?);
            Ok(())
        }
        Cmd::Probe { url } => {
            let url = local_path(url);
            println!("{}", serde_json::to_string_pretty(&media::probe(&url)?)?);
            Ok(())
        }
        Cmd::Analyze { url, seconds } => {
            let url = local_path(url);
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

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}
