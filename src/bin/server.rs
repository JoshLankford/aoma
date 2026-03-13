use std::sync::Arc;
use std::time::Duration;

use aoma::http::{AppState, build_http_router};
use aoma::scheduler::consolidation_loop;
use aoma::service::MemoryService;
use aoma::watch::watch_folder;
use dotenv::dotenv;

fn env_bool(name: &str, default: bool) -> bool {
    std::env::var(name)
        .ok()
        .map(|v| {
            let v = v.trim().to_ascii_lowercase();
            !matches!(v.as_str(), "0" | "false" | "no" | "off")
        })
        .unwrap_or(default)
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(default)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let service = Arc::new(MemoryService::from_env().await?);

    let watch_enabled = env_bool("WATCH_ENABLED", true);
    let watch_path = std::env::var("WATCH_PATH").unwrap_or_else(|_| "./inbox".to_string());
    let watch_poll_seconds = env_u64("WATCH_POLL_SECONDS", 5);

    let consolidation_enabled = env_bool("CONSOLIDATION_LOOP_ENABLED", true);
    let consolidate_every_minutes = env_u64("CONSOLIDATE_EVERY_MINUTES", 30);

    let mut background_tasks = Vec::new();
    if watch_enabled {
        let svc = Arc::clone(&service);
        let path = std::path::PathBuf::from(&watch_path);
        let poll = Duration::from_secs(watch_poll_seconds.max(1));
        background_tasks.push(tokio::spawn(async move {
            if let Err(err) = watch_folder(svc, path, poll).await {
                eprintln!("watch task stopped: {}", err);
            }
        }));
    }

    if consolidation_enabled {
        let svc = Arc::clone(&service);
        background_tasks.push(tokio::spawn(async move {
            consolidation_loop(svc, consolidate_every_minutes).await;
        }));
    }

    let state = AppState { service };
    let app = build_http_router(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8888);
    let addr = format!("0.0.0.0:{port}");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("memory server listening on http://{addr}");
    println!(
        "watch: enabled={}, path={}, poll={}s",
        watch_enabled, watch_path, watch_poll_seconds
    );
    println!(
        "consolidation loop: enabled={}, every={}m",
        consolidation_enabled, consolidate_every_minutes
    );

    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
        println!("shutdown signal received");
    };
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;

    for task in background_tasks {
        task.abort();
    }

    Ok(())
}
