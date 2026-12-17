use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use typer_store::{FsStore, Leases};

/// Address to listen on. Override with `TYPER_ADDR`.
const DEFAULT_ADDR: &str = "127.0.0.1:3000";

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr: SocketAddr = env::var("TYPER_ADDR")
        .unwrap_or_else(|_| DEFAULT_ADDR.to_owned())
        .parse()
        .expect("TYPER_ADDR must be a socket address such as 127.0.0.1:3000");

    // The UI bundle built by `trunk build` in crates/typer-ui. Override with `TYPER_UI_DIR`.
    let ui_dir = env::var_os("TYPER_UI_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../typer-ui/dist")));

    let data_dir = data_dir();
    let app = typer_server::app(
        Arc::new(FsStore::new(&data_dir)),
        Arc::new(Leases::default()),
        &ui_dir,
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("typer serving {} on http://{addr}", ui_dir.display());
    println!("documents in {}", data_dir.display());
    if !addr.ip().is_loopback() {
        eprintln!(
            "warning: typer has no authentication yet, so every document is readable and \
             writable by anyone who can reach {addr}"
        );
    }
    axum::serve(listener, app).await
}

/// Where documents are stored: `TYPER_DATA_DIR`, or else `$XDG_DATA_HOME/typer`, which
/// defaults to `~/.local/share/typer`.
fn data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("TYPER_DATA_DIR") {
        return dir.into();
    }
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .expect("set TYPER_DATA_DIR (or HOME) to choose where documents are stored");
    data_home.join("typer")
}
