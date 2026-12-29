pub mod api;
pub mod autostart;
pub mod backup;
pub mod catalog;
pub mod cloudcode;
pub mod config;
pub mod hosts;
pub mod ide;
pub mod keychain;
pub mod mitm;
pub mod model_config;
pub mod platform;
pub mod proto;
pub mod security;
pub mod settings;
pub mod store;
pub mod translator;
pub mod upstream;

use axum::serve;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Start the local BYOK gateway on the first free port starting at `port`.
pub async fn start_gateway(port: Option<u16>) -> Result<(u16, JoinHandle<()>), String> {
    let start = port.unwrap_or_else(config::default_port);
    // Initialize the SQLite schema eagerly so any startup error surfaces immediately.
    store::list_models()?;
    let mut last_err = String::new();
    for candidate in start..start.saturating_add(12).max(start) {
        match TcpListener::bind((config::HOST, candidate)).await {
            Ok(listener) => {
                let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
                let app = api::router(bound);
                let handle = tokio::spawn(async move {
                    if let Err(e) = serve(listener, app).await {
                        eprintln!("[gateway] server error: {}", e);
                    }
                });
                return Ok((bound, handle));
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("无法监听 {} 端口：{}", start, last_err))
}
