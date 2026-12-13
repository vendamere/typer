use std::{env, net::SocketAddr, path::PathBuf};

use axum::Router;
use tower_http::services::ServeDir;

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

    let app = Router::new().fallback_service(ServeDir::new(&ui_dir));

    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("typer serving {} on http://{addr}", ui_dir.display());
    axum::serve(listener, app).await
}
