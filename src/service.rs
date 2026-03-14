use std::sync::Arc;
use std::time::Duration;
use std::{path::Path, path::PathBuf};

use base64::Engine;
use rig::OneOrMany;
use rig::agent::Agent;
use rig::completion::{Prompt, PromptError};
use rig::message::{
    AudioMediaType, Document, DocumentMediaType, DocumentSourceKind, ImageMediaType, Message,
    MimeType, UserContent, Video, VideoMediaType,
};
use rig::providers::gemini;
use serde::Serialize;
use thiserror::Error;

use crate::agent::build_memory_orchestrator;
use crate::db::{ClearAllResult, MemoryRow, MemoryStats, StoreError, TursoStore};
use crate::scheduler::consolidation_loop;
use crate::watch::watch_folder;

#[derive(Debug, Error)]
pub enum MemoryServiceInitError {
    #[error("missing environment variable: {0}")]
    MissingEnv(#[from] std::env::VarError),
    #[error("gemini client init failed: {0}")]
    GeminiClient(#[from] rig::http_client::Error),
    #[error("store init failed: {0}")]
    Store(#[from] StoreError),
}

#[derive(Debug, Error)]
pub enum MemoryServiceError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("agent error: {0}")]
    Agent(#[from] PromptError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Serialize)]
pub struct QueryResult {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Serialize)]
pub struct IngestResult {
    pub status: String,
    pub response: String,
}

#[derive(Debug, Serialize)]
pub struct ConsolidateResult {
    pub status: String,
    pub response: String,
}

#[derive(Debug, Serialize)]
pub struct MemoriesResult {
    pub memories: Vec<MemoryRow>,
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub struct DeleteResult {
    pub status: String,
    pub memory_id: i64,
}

#[derive(Debug, Clone)]
pub struct BackgroundConfig {
    pub watch_enabled: bool,
    pub watch_path: PathBuf,
    pub watch_poll_interval: Duration,
    pub watch_text_max_chars: usize,
    pub consolidation_enabled: bool,
    pub consolidate_every_minutes: u64,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self {
            watch_enabled: true,
            watch_path: PathBuf::from("./inbox"),
            watch_poll_interval: Duration::from_secs(5),
            watch_text_max_chars: 10_000,
            consolidation_enabled: true,
            consolidate_every_minutes: 30,
        }
    }
}

pub struct BackgroundHandle {
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl BackgroundHandle {
    pub fn shutdown(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Drop for BackgroundHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone)]
pub struct MemoryService {
    store: Arc<TursoStore>,
    agent: Arc<Agent<gemini::CompletionModel>>,
    max_turns: usize,
    consolidation_max_turns: usize,
    max_inline_bytes: usize,
}

impl MemoryService {

    pub fn new(store: Arc<TursoStore>, agent: Arc<Agent<gemini::CompletionModel>>) -> Self {
        Self {
            store,
            agent,
            max_turns: 6,
            consolidation_max_turns: 8,
            max_inline_bytes: 20 * 1024 * 1024,
        }
    }

    pub async fn from_env() -> Result<Self, MemoryServiceInitError> {
        let store = Arc::new(TursoStore::from_env().await?);
        store.init_schema().await?;

        let api_key = std::env::var("GEMINI_API_KEY")?;
        let client = gemini::Client::new(api_key)?;
        let model =
            std::env::var("MODEL").unwrap_or_else(|_| "gemini-3.1-flash-lite-preview".to_string());

        let max_turns = std::env::var("MAX_TURNS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6usize);
        let consolidation_max_turns = std::env::var("CONSOLIDATION_MAX_TURNS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8usize);
        let max_inline_bytes = std::env::var("MAX_INLINE_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20 * 1024 * 1024usize);

        let agent = Arc::new(build_memory_orchestrator(
            &client,
            &model,
            Arc::clone(&store),
        ));
        Ok(Self {
            store,
            agent,
            max_turns,
            consolidation_max_turns,
            max_inline_bytes,
        })
    }

    pub fn store(&self) -> Arc<TursoStore> {
        Arc::clone(&self.store)
    }

    pub fn start_background(self: &Arc<Self>, config: BackgroundConfig) -> BackgroundHandle {
        let mut tasks = Vec::new();

        if config.watch_enabled {
            let svc = Arc::clone(self);
            let path = config.watch_path.clone();
            let poll = config.watch_poll_interval;
            let text_max_chars = config.watch_text_max_chars;
            tasks.push(tokio::spawn(async move {
                if let Err(err) = watch_folder(svc, path, poll, text_max_chars).await {
                    eprintln!("watch task stopped: {}", err);
                }
            }));
        }

        if config.consolidation_enabled {
            let svc = Arc::clone(self);
            tasks.push(tokio::spawn(async move {
                consolidation_loop(svc, config.consolidate_every_minutes).await;
            }));
        }

        BackgroundHandle { tasks }
    }

    pub async fn query(
        &self,
        question: impl AsRef<str>,
    ) -> Result<QueryResult, MemoryServiceError> {
        let question = question.as_ref().trim().to_string();
        if question.is_empty() {
            return Err(MemoryServiceError::InvalidInput(
                "missing question".to_string(),
            ));
        }

        let answer = self
            .agent
            .prompt(format!(
                "Answer this question using my memories: {question}"
            ))
            .max_turns(self.max_turns)
            .await?;

        Ok(QueryResult { question, answer })
    }

    pub async fn ingest(
        &self,
        text: impl AsRef<str>,
        source: Option<&str>,
    ) -> Result<IngestResult, MemoryServiceError> {
        let text = text.as_ref().trim().to_string();
        if text.is_empty() {
            return Err(MemoryServiceError::InvalidInput(
                "missing 'text' field".to_string(),
            ));
        }

        let source = source.unwrap_or("api");
        let prompt = format!(
            "Remember this information (source: {source}):\n\n{text}\n\nUse store_memory to persist it."
        );

        let response = self.agent.prompt(prompt).max_turns(self.max_turns).await?;
        Ok(IngestResult {
            status: "ingested".to_string(),
            response,
        })
    }

    fn mime_from_extension(path: &Path) -> Option<&'static str> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        match ext.as_str() {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            "bmp" => Some("image/bmp"),
            "svg" => Some("image/svg+xml"),
            "mp3" => Some("audio/mp3"),
            "wav" => Some("audio/wav"),
            "ogg" => Some("audio/ogg"),
            "flac" => Some("audio/flac"),
            "m4a" => Some("audio/m4a"),
            "aac" => Some("audio/aac"),
            "mp4" => Some("video/mp4"),
            "webm" => Some("video/webm"),
            "mov" => Some("video/mov"),
            "avi" => Some("video/avi"),
            "mkv" => Some("video/x-matroska"),
            "pdf" => Some("application/pdf"),
            _ => None,
        }
    }

    fn media_content_from_bytes(mime: &str, bytes: Vec<u8>) -> Option<UserContent> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);

        if let Some(media_type) = ImageMediaType::from_mime_type(mime) {
            return Some(UserContent::image_base64(b64, Some(media_type), None));
        }
        if mime.starts_with("image/") {
            return Some(UserContent::image_base64(b64, None, None));
        }
        if let Some(media_type) = AudioMediaType::from_mime_type(mime) {
            return Some(UserContent::audio(b64, Some(media_type)));
        }
        if let Some(media_type) = VideoMediaType::from_mime_type(mime) {
            return Some(UserContent::Video(Video {
                data: DocumentSourceKind::Base64(b64),
                media_type: Some(media_type),
                additional_params: None,
            }));
        }
        if mime.starts_with("video/") {
            return Some(UserContent::Video(Video {
                data: DocumentSourceKind::Base64(b64),
                media_type: None,
                additional_params: None,
            }));
        }
        if let Some(media_type) = DocumentMediaType::from_mime_type(mime) {
            return Some(UserContent::Document(Document {
                data: DocumentSourceKind::Base64(b64),
                media_type: Some(media_type),
                additional_params: None,
            }));
        }
        None
    }

    pub async fn ingest_file(
        &self,
        file_path: impl Into<PathBuf>,
    ) -> Result<IngestResult, MemoryServiceError> {
        let path = file_path.into();
        let mime = Self::mime_from_extension(&path).ok_or_else(|| {
            MemoryServiceError::InvalidInput(format!(
                "unsupported media/document extension for file: {}",
                path.display()
            ))
        })?;

        let bytes = tokio::fs::read(&path).await?;
        if bytes.len() > self.max_inline_bytes {
            return Err(MemoryServiceError::InvalidInput(format!(
                "file too large for inline ingestion: {} bytes (max {})",
                bytes.len(),
                self.max_inline_bytes
            )));
        }

        let media_content = Self::media_content_from_bytes(mime, bytes).ok_or_else(|| {
            MemoryServiceError::InvalidInput(format!(
                "unsupported mime type for multimodal: {mime}"
            ))
        })?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        let instruction = format!(
            "Remember this file (source: {file_name}, type: {mime}). \
             Thoroughly analyze the file content and call store_memory with: \
             raw_text=full detailed description, summary=1-2 sentences, entities, topics, and importance."
        );

        let content = OneOrMany::many(vec![UserContent::text(instruction), media_content])
            .map_err(|_| {
                MemoryServiceError::InvalidInput(
                    "failed to build multimodal message content".to_string(),
                )
            })?;
        let message = Message::User { content };

        let response = self.agent.prompt(message).max_turns(self.max_turns).await?;
        Ok(IngestResult {
            status: "ingested".to_string(),
            response,
        })
    }

    pub async fn consolidate(&self) -> Result<ConsolidateResult, MemoryServiceError> {
        let memories = self.store.read_unconsolidated_memories(10).await?;
        if memories.is_empty() {
            return Ok(ConsolidateResult {
                status: "skipped".to_string(),
                response: "no unconsolidated memories".to_string(),
            });
        }

        let memories_json = serde_json::to_string(&memories).unwrap_or_else(|_| "[]".to_string());

        let prompt = format!(
            "Here are {count} unconsolidated memories (do NOT call read_unconsolidated_memories, the data is already provided):\n\n{memories_json}\n\nFind connections and patterns across them, then call store_consolidation.",
            count = memories.len(),
        );

        let response = self
            .agent
            .prompt(prompt)
            .max_turns(self.consolidation_max_turns)
            .await?;
        Ok(ConsolidateResult {
            status: "done".to_string(),
            response,
        })
    }

    pub async fn status(&self) -> Result<MemoryStats, MemoryServiceError> {
        Ok(self.store.get_memory_stats().await?)
    }

    pub async fn memories(&self, limit: Option<i64>) -> Result<MemoriesResult, MemoryServiceError> {
        let limit = limit.unwrap_or(50).clamp(1, 100);
        let memories = self.store.read_recent_memories(limit).await?;
        let count = memories.len();
        Ok(MemoriesResult { memories, count })
    }

    pub async fn delete(&self, memory_id: i64) -> Result<DeleteResult, MemoryServiceError> {
        if memory_id <= 0 {
            return Err(MemoryServiceError::InvalidInput(
                "missing or invalid 'memory_id' field".to_string(),
            ));
        }

        let deleted = self.store.delete_memory(memory_id).await?;
        let status = if deleted { "deleted" } else { "not_found" }.to_string();
        Ok(DeleteResult { status, memory_id })
    }

    pub async fn clear(&self) -> Result<ClearAllResult, MemoryServiceError> {
        Ok(self.store.clear_all().await?)
    }
}
