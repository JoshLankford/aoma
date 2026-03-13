use std::sync::Arc;

use rig::agent::Agent;
use rig::completion::{Prompt, PromptError};
use rig::providers::gemini;
use serde::Serialize;
use thiserror::Error;

use crate::agent::build_memory_orchestrator;
use crate::db::{ClearAllResult, MemoryRow, MemoryStats, StoreError, TursoStore};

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

#[derive(Clone)]
pub struct MemoryService {
    store: Arc<TursoStore>,
    agent: Arc<Agent<gemini::CompletionModel>>,
}

impl MemoryService {
    pub fn new(store: Arc<TursoStore>, agent: Arc<Agent<gemini::CompletionModel>>) -> Self {
        Self { store, agent }
    }

    pub async fn from_env() -> Result<Self, MemoryServiceInitError> {
        let store = Arc::new(TursoStore::from_env().await?);
        store.init_schema().await?;

        let api_key = std::env::var("GEMINI_API_KEY")?;
        let client = gemini::Client::new(api_key)?;
        let model =
            std::env::var("MODEL").unwrap_or_else(|_| "gemini-3.1-flash-lite-preview".to_string());

        let agent = Arc::new(build_memory_orchestrator(&client, &model, Arc::clone(&store)));
        Ok(Self { store, agent })
    }

    pub fn store(&self) -> Arc<TursoStore> {
        Arc::clone(&self.store)
    }

    pub async fn query(&self, question: impl AsRef<str>) -> Result<QueryResult, MemoryServiceError> {
        let question = question.as_ref().trim().to_string();
        if question.is_empty() {
            return Err(MemoryServiceError::InvalidInput(
                "missing question".to_string(),
            ));
        }

        let answer = self
            .agent
            .prompt(format!("Based on my memories, answer: {question}"))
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

        let response = self.agent.prompt(prompt).await?;
        Ok(IngestResult {
            status: "ingested".to_string(),
            response,
        })
    }

    pub async fn consolidate(&self) -> Result<ConsolidateResult, MemoryServiceError> {
        let response = self
            .agent
            .prompt("Consolidate unconsolidated memories. Find connections and patterns.")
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
