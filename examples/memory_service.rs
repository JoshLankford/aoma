use aoma::service::MemoryService;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv::dotenv().ok();

    let service = MemoryService::from_env().await?;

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

    Ok(())
}
