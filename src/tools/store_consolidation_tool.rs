use std::collections::HashSet;
use std::sync::Arc;

use chrono::Utc;
use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::task::JoinError;

use crate::db::{ConsolidationEdge, StoreError, TursoStore};

#[derive(Debug, Deserialize)]
pub struct StoreConsolidationArgs {
    pub source_ids: Vec<i64>,
    pub summary: String,
    pub insight: String,
    pub connections: Vec<ConsolidationEdge>,
}

#[derive(Debug, Serialize)]
pub struct StoreConsolidationOutput {
    pub status: String,
    pub memories_processed: usize,
    pub insight: String,
}

#[derive(Debug, Error)]
pub enum StoreConsolidationToolError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("task join error: {0}")]
    Join(#[from] JoinError),
}

#[derive(Clone)]
pub struct StoreConsolidationTool {
    store: Arc<TursoStore>,
}

impl StoreConsolidationTool {
    pub fn new(store: Arc<TursoStore>) -> Self {
        Self { store }
    }

    fn normalize_source_ids(mut source_ids: Vec<i64>) -> Vec<i64> {
        let mut seen = HashSet::new();
        source_ids.retain(|id| *id > 0 && seen.insert(*id));
        source_ids
    }
}

impl Tool for StoreConsolidationTool {
    const NAME: &'static str = "store_consolidation";

    type Error = StoreConsolidationToolError;
    type Args = StoreConsolidationArgs;
    type Output = StoreConsolidationOutput;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Store a consolidation result and mark source memories as consolidated."
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "source_ids": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "description": "Memory IDs included in this consolidation."
                    },
                    "summary": {
                        "type": "string",
                        "description": "Synthesized summary across source memories."
                    },
                    "insight": {
                        "type": "string",
                        "description": "One key pattern or insight."
                    },
                    "connections": {
                        "type": "array",
                        "description": "Links between related memories.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from_id": { "type": "integer" },
                                "to_id": { "type": "integer" },
                                "relationship": { "type": "string" }
                            },
                            "required": ["from_id", "to_id", "relationship"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["source_ids", "summary", "insight", "connections"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let source_ids = Self::normalize_source_ids(args.source_ids);
        if source_ids.is_empty() {
            return Err(StoreConsolidationToolError::Validation(
                "source_ids must include at least one positive memory id".to_string(),
            ));
        }

        let processed_count = source_ids.len();
        let insight_for_db = args.insight.clone();
        let insight_for_output = args.insight;
        let summary = args.summary;
        let connections = args.connections;

        let store = Arc::clone(&self.store);
        tokio::spawn(async move {
            store
                .store_consolidation(
                    source_ids,
                    summary,
                    insight_for_db,
                    connections,
                    Utc::now().to_rfc3339(),
                )
                .await
        })
        .await??;

        Ok(StoreConsolidationOutput {
            status: "consolidated".to_string(),
            memories_processed: processed_count,
            insight: insight_for_output,
        })
    }
}
