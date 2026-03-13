use std::sync::Arc;

use aoma::http::{AppState, build_http_router};
use aoma::service::MemoryService;
use dotenv::dotenv;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let service = Arc::new(MemoryService::from_env().await?);

    let state = AppState { service };
    let app = build_http_router(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8888);
    let addr = format!("0.0.0.0:{port}");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("memory server listening on http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}
