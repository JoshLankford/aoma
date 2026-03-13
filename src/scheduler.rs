use std::sync::Arc;
use std::time::Duration;

use crate::service::MemoryService;

pub async fn consolidation_loop(service: Arc<MemoryService>, interval_minutes: u64) {
    let every = interval_minutes.max(1);

    loop {
        tokio::time::sleep(Duration::from_secs(every * 60)).await;

        match service.status().await {
            Ok(stats) if stats.unconsolidated >= 2 => {
                if let Err(err) = service.consolidate().await {
                    eprintln!("consolidation error: {}", err);
                }
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!("consolidation status error: {}", err);
            }
        }
    }
}
