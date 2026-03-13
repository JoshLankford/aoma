use std::sync::Arc;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{ConsolidationRow, StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct ReadConsolidationHistoryArgs {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ConsolidationItem {
    pub id: i64,
    pub source_ids: Vec<i64>,
    pub summary: String,
    pub insight: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct ReadConsolidationHistoryOutput {
    pub consolidations: Vec<ConsolidationItem>,
    pub count: usize,
}

#[derive(Debug, Error)]
pub enum ReadConsolidationHistoryToolError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct ReadConsolidationHistoryTool {
    store: Arc<TursoStore>,
}

impl ReadConsolidationHistoryTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }

    fn normalize_limit(limit: Option<i64>) -> i64 {
        let value = limit.unwrap_or(10);
        value.clamp(1, 50)
    }

    fn map_row(row: ConsolidationRow) -> ConsolidationItem {
        ConsolidationItem {
            id: row.id,
            source_ids: row.source_ids,
            summary: row.summary,
            insight: row.insight,
            created_at: row.created_at,
        }
    }
}

impl Tool for ReadConsolidationHistoryTool {
    const NAME: &'static str = "read_consolidation_history";

    type Error = ReadConsolidationHistoryToolError;
    type Args = ReadConsolidationHistoryArgs;
    type Output = ReadConsolidationHistoryOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Read consolidation history ordered by most recent first.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of consolidation records to return (1-50, default 10)."
                    }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let limit = Self::normalize_limit(args.limit);
        let store = Arc::clone(&self.store);

        let rows = tokio::spawn(async move { store.read_consolidation_history(limit).await }).await??;

        let consolidations: Vec<ConsolidationItem> = rows.into_iter().map(Self::map_row).collect();
        Ok(ReadConsolidationHistoryOutput {
            count: consolidations.len(),
            consolidations,
        })
    }
}
