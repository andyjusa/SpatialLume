use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use parking_lot::RwLock;
use signalrgb_for_me_native::{
    api::{AppContext, router},
    hardware::HardwareController,
    model::PersistentState,
};
use tokio::net::TcpListener;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "signalrgb-for-me",
    version,
    about = "Native RGB/LCD controller"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    Serve {
        #[arg(long, default_value = "0.0.0.0")]
        host: String,
        #[arg(long, default_value_t = 8765)]
        port: u16,
        #[arg(long, default_value_t = 20.0)]
        fps: f64,
        #[arg(long)]
        live: bool,
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let Command::Serve {
        host,
        port,
        fps,
        live,
        data_dir,
    } = cli.command.unwrap_or(Command::Serve {
        host: "0.0.0.0".into(),
        port: 8765,
        fps: 20.0,
        live: false,
        data_dir: None,
    });
    let root = std::env::current_dir().context("cannot determine project directory")?;
    let state = Arc::new(RwLock::new(PersistentState::load(
        data_dir.unwrap_or_else(|| root.join("data")),
    )?));
    let hardware = HardwareController::new(state.clone(), root.clone(), fps.clamp(1.0, 60.0));
    if live {
        match hardware.takeover().await {
            Ok(_) => info!("native direct hardware control is live"),
            Err(reason) => {
                error!(%reason, "native direct takeover failed; API will remain available in preview mode")
            }
        }
    }
    let context = AppContext {
        state,
        hardware: hardware.clone(),
        project_root: root,
        fps,
    };
    let address: SocketAddr = format!("{host}:{port}")
        .parse()
        .context("invalid listen address")?;
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("cannot bind {address}"))?;
    info!(%address, "SpatialLume Rust API ready");
    axum::serve(listener, router(context))
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = hardware.release().await;
        })
        .await?;
    Ok(())
}
