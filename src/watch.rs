use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use thiserror::Error;

use crate::service::{MemoryService, MemoryServiceError};

const TEXT_EXTENSIONS: &[&str] = &["txt", "md", "json", "csv", "log", "xml", "yaml", "yml"];
const MEDIA_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "mp3", "wav", "ogg", "flac", "m4a", "aac",
    "mp4", "webm", "mov", "avi", "mkv", "pdf",
];

#[derive(Debug, Error)]
pub enum WatchError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("store error: {0}")]
    Store(#[from] crate::db::StoreError),
    #[error("service error: {0}")]
    Service(#[from] MemoryServiceError),
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with('.'))
        .unwrap_or(false)
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_text_ext(ext: &str) -> bool {
    TEXT_EXTENSIONS.contains(&ext)
}

fn is_media_ext(ext: &str) -> bool {
    MEDIA_EXTENSIONS.contains(&ext)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() > max_chars {
        let mut s: String = input.chars().take(max_chars).collect();
        s.push_str(&format!("\n[truncated at {max_chars} chars]"));
        s
    } else {
        input.to_string()
    }
}

async fn read_sorted_entries(folder: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut entries = Vec::new();
    let mut rd = tokio::fs::read_dir(folder).await?;
    while let Some(entry) = rd.next_entry().await? {
        entries.push(entry.path());
    }
    entries.sort();
    Ok(entries)
}

pub async fn watch_folder(
    service: Arc<MemoryService>,
    folder: PathBuf,
    poll_interval: Duration,
    text_max_chars: usize,
) -> Result<(), WatchError> {
    tokio::fs::create_dir_all(&folder).await?;

    loop {
        match read_sorted_entries(&folder).await {
            Ok(entries) => {
                for path in entries {
                    if is_hidden(&path) || !path.is_file() {
                        continue;
                    }

                    let ext = ext_lower(&path);
                    if !is_text_ext(&ext) && !is_media_ext(&ext) {
                        continue;
                    }

                    let path_str = path.to_string_lossy().to_string();
                    if service.store().is_processed_file(&path_str).await? {
                        continue;
                    }

                    let file_name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("unknown")
                        .to_string();

                    let ingest_result = if is_text_ext(&ext) {
                        let bytes = tokio::fs::read(&path).await?;
                        let text = truncate_chars(&String::from_utf8_lossy(&bytes), text_max_chars);
                        if text.trim().is_empty() {
                            Ok(())
                        } else {
                            service.ingest(text, Some(&file_name)).await.map(|_| ())
                        }
                    } else {
                        service.ingest_file(path.clone()).await.map(|_| ())
                    };

                    if let Err(err) = ingest_result {
                        eprintln!("watch ingest error for {}: {}", file_name, err);
                    }

                    service
                        .store()
                        .mark_processed_file(&path_str, &Utc::now().to_rfc3339())
                        .await?;
                }
            }
            Err(err) => {
                eprintln!("watch folder read error: {}", err);
            }
        }

        tokio::time::sleep(poll_interval).await;
    }
}
