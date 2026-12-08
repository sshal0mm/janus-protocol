use janus_api::router::{build_router, AppState};
use std::net::SocketAddr;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();

    let state = AppState::from_env().expect("failed to initialize Janus AppState");
    {
        let st_ofac = state.clone();
        tokio::spawn(async move {
            match janus_api::router::sync_ofac_from_mirror(&st_ofac).await {
                Ok(v) => tracing::info!(ofac = %v, "startup OFAC SDN sync complete"),
                Err(e) => tracing::warn!(code = e.code, msg = %e.message, "startup OFAC SDN sync skipped"),
            }
        });
    }
    state.hub.start(std::env::var("WORLD_API_KEY").ok());
    // Keep the first page of every home-feed tab and category warm, so first visits and tab
    // switches never wait on a venue.
    {
        let preds = state.predictions.clone();
        tokio::spawn(async move {
            loop {
                for s in ["trending", "live", "upcoming", "new"] {
                    let _ = preds.list_section(s, None, 0, 40).await;
                }
                for c in ["sports", "politics", "crypto"] {
                    let _ = preds.list_section("trending", Some(c), 0, 40).await;
                }
                tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            }
        });
    }
    // Perps: live Phoenix WebSocket, the market list with stats, and the busiest markets'
    // sparklines, all warm before the first visitor arrives.
    state.phoenix.start_live();
    state.exec.start();
    {
        let phoenix = state.phoenix.clone();
        tokio::spawn(async move {
            loop {
                let _ = phoenix.markets_with_stats().await;
                phoenix.warm_sparks().await;
                tokio::time::sleep(std::time::Duration::from_secs(90)).await;
            }
        });
    }
    let app = build_router(state);

    let host: std::net::IpAddr = std::env::var("BIND_HOST")
        .ok()
        .and_then(|h| h.parse().ok())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from((host, port));
    tracing::info!("janus-api listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind janus-api listener");
    axum::serve(listener, app).await.expect("serve janus-api");
}
