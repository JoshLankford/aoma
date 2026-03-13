use std::sync::Arc;
use std::time::Duration;

use aoma::service::{BackgroundConfig, MemoryService};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv::dotenv().ok();

    let service = Arc::new(MemoryService::from_env().await?);

    // Optional: start the watch and consolidation runtime
    let mut background = service.start_background(BackgroundConfig {
        watch_enabled: true,
        watch_path: "./inbox".into(),
        watch_poll_interval: Duration::from_secs(5),
        consolidation_enabled: true,
        consolidate_every_minutes: 30,
    });

    let ingest = service
        .ingest(
            "MemoryService example: direct library usage works without HTTP.",
            Some("examples/memory_service.rs"),
        )
        .await?;
    println!("ingest => {}", ingest.response);

    let status = service.status().await?;
    println!(
        "status => total={}, unconsolidated={}, consolidations={}",
        status.total_memories, status.unconsolidated, status.consolidations
    );

    let answer = service
        .query("What do you know about direct library usage?")
        .await?;
    println!("query => {}", answer.answer);

    // Stop background tasks before exiting
    background.shutdown();
    Ok(())
}
