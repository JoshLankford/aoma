use libsql::{Builder, Database};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("missing TURSO_TOKEN")]
    MissingAuthToken,
    #[error("libsql error: {0}")]
    Libsql(#[from] libsql::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Connection {
    pub linked_to: i64,
    pub relationship: String,
}

#[derive(Debug, Clone)]
pub struct NewMemory {
    pub source: String,
    pub raw_text: String,
    pub summary: String,
    pub entities: Vec<String>,
    pub topics: Vec<String>,
    pub importance: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryRow {
    pub id: i64,
    pub source: String,
    pub summary: String,
    pub entities: Vec<String>,
    pub topics: Vec<String>,
    pub importance: f64,
    pub connections: Vec<Connection>,
    pub created_at: String,
    pub consolidated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsolidationEdge {
    pub from_id: i64,
    pub to_id: i64,
    pub relationship: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConsolidationRow {
    pub id: i64,
    pub source_ids: Vec<i64>,
    pub summary: String,
    pub insight: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryStats {
    pub total_memories: i64,
    pub unconsolidated: i64,
    pub consolidations: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClearAllResult {
    pub memories_deleted: u64,
    pub consolidations_deleted: u64,
    pub processed_files_deleted: u64,
}

pub struct TursoStore {
    db: Database,
}

impl TursoStore {
    pub async fn from_env() -> Result<Self, StoreError> {
        let url = env::var("LIBSQL_URL").unwrap_or_else(|_| "file:./data/aoma.db".to_string());

        let db = if let Some(path) = url.strip_prefix("file:") {
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            Builder::new_local(path).build().await?
        } else if url.starts_with("libsql://") {
            let token = env::var("TURSO_TOKEN").map_err(|_| StoreError::MissingAuthToken)?;
            Builder::new_remote(url, token).build().await?
        } else {
            if let Some(parent) = Path::new(&url).parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            Builder::new_local(url).build().await?
        };

        Ok(Self { db })
    }

    pub async fn init_schema(&self) -> Result<(), StoreError> {
        let conn = self.db.connect()?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS memories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source TEXT NOT NULL DEFAULT '',
                raw_text TEXT NOT NULL,
                summary TEXT NOT NULL,
                entities TEXT NOT NULL DEFAULT '[]',
                topics TEXT NOT NULL DEFAULT '[]',
                connections TEXT NOT NULL DEFAULT '[]',
                importance REAL NOT NULL DEFAULT 0.5,
                created_at TEXT NOT NULL,
                consolidated INTEGER NOT NULL DEFAULT 0
            )",
            (),
        )
        .await?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS consolidations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_ids TEXT NOT NULL,
                summary TEXT NOT NULL,
                insight TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
            (),
        )
        .await?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS processed_files (
                path TEXT PRIMARY KEY,
                processed_at TEXT NOT NULL
            )",
            (),
        )
        .await?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_memories_created_at ON memories(created_at DESC)",
            (),
        )
        .await?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_memories_unconsolidated_created_at ON memories(consolidated, created_at DESC)",
            (),
        )
        .await?;

        Ok(())
    }

    pub async fn store_memory(&self, m: NewMemory) -> Result<i64, StoreError> {
        let conn = self.db.connect()?;
        conn.execute(
            "INSERT INTO memories (source, raw_text, summary, entities, topics, importance, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            (
                m.source,
                m.raw_text,
                m.summary,
                serde_json::to_string(&m.entities)?,
                serde_json::to_string(&m.topics)?,
                m.importance,
                m.created_at,
            ),
        )
        .await?;

        let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
        let row = rows.next().await?.expect("rowid row must exist");
        let id: i64 = row.get(0)?;
        Ok(id)
    }

    pub async fn read_recent_memories(&self, limit: i64) -> Result<Vec<MemoryRow>, StoreError> {
        let conn = self.db.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, source, summary, entities, topics, importance, connections, created_at, consolidated
                 FROM memories
                 ORDER BY created_at DESC
                 LIMIT ?",
                [limit],
            )
            .await?;

        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(Self::parse_memory_row(&row)?);
        }
        Ok(out)
    }

    fn parse_memory_row(row: &libsql::Row) -> Result<MemoryRow, StoreError> {
        let entities_json: String = row.get(3)?;
        let topics_json: String = row.get(4)?;
        let connections_json: String = row.get(6)?;
        let consolidated_i64: i64 = row.get(8)?;

        Ok(MemoryRow {
            id: row.get(0)?,
            source: row.get(1)?,
            summary: row.get(2)?,
            entities: serde_json::from_str(&entities_json)?,
            topics: serde_json::from_str(&topics_json)?,
            importance: row.get(5)?,
            connections: serde_json::from_str(&connections_json)?,
            created_at: row.get(7)?,
            consolidated: consolidated_i64 != 0,
        })
    }

    pub async fn read_unconsolidated_memories(
        &self,
        limit: i64,
    ) -> Result<Vec<MemoryRow>, StoreError> {
        let conn = self.db.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, source, summary, entities, topics, importance, connections, created_at, consolidated
                 FROM memories
                 WHERE consolidated = 0
                 ORDER BY created_at DESC
                 LIMIT ?",
                [limit],
            )
            .await?;

        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(Self::parse_memory_row(&row)?);
        }
        Ok(out)
    }

    pub async fn store_consolidation(
        &self,
        source_ids: Vec<i64>,
        summary: String,
        insight: String,
        connections: Vec<ConsolidationEdge>,
        created_at: String,
    ) -> Result<(), StoreError> {
        let conn = self.db.connect()?;

        conn.execute("BEGIN", ()).await?;

        let result: Result<(), StoreError> = async {
            conn.execute(
                "INSERT INTO consolidations (source_ids, summary, insight, created_at)
                 VALUES (?, ?, ?, ?)",
                (
                    serde_json::to_string(&source_ids)?,
                    summary,
                    insight,
                    created_at,
                ),
            )
            .await?;

            for edge in connections {
                for (mid, linked_to) in [(edge.from_id, edge.to_id), (edge.to_id, edge.from_id)] {
                    let mut rows = conn
                        .query("SELECT connections FROM memories WHERE id = ?", [mid])
                        .await?;

                    if let Some(row) = rows.next().await? {
                        let existing_json: String = row.get(0)?;
                        let mut existing: Vec<Connection> = serde_json::from_str(&existing_json)?;
                        existing.push(Connection {
                            linked_to,
                            relationship: edge.relationship.clone(),
                        });

                        conn.execute(
                            "UPDATE memories SET connections = ? WHERE id = ?",
                            (serde_json::to_string(&existing)?, mid),
                        )
                        .await?;
                    }
                }
            }

            for id in source_ids {
                conn.execute("UPDATE memories SET consolidated = 1 WHERE id = ?", [id])
                    .await?;
            }

            Ok(())
        }
        .await;

        match result {
            Ok(()) => {
                conn.execute("COMMIT", ()).await?;
                Ok(())
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", ()).await;
                Err(e)
            }
        }
    }

    pub async fn read_consolidation_history(
        &self,
        limit: i64,
    ) -> Result<Vec<ConsolidationRow>, StoreError> {
        let conn = self.db.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, source_ids, summary, insight, created_at
                 FROM consolidations
                 ORDER BY created_at DESC
                 LIMIT ?",
                [limit],
            )
            .await?;

        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let source_ids_json: String = row.get(1)?;
            out.push(ConsolidationRow {
                id: row.get(0)?,
                source_ids: serde_json::from_str(&source_ids_json)?,
                summary: row.get(2)?,
                insight: row.get(3)?,
                created_at: row.get(4)?,
            });
        }
        Ok(out)
    }

    pub async fn get_memory_stats(&self) -> Result<MemoryStats, StoreError> {
        let conn = self.db.connect()?;

        let total_memories = {
            let mut rows = conn.query("SELECT COUNT(*) FROM memories", ()).await?;
            let row = rows.next().await?.expect("count row exists");
            row.get(0)?
        };

        let unconsolidated = {
            let mut rows = conn
                .query("SELECT COUNT(*) FROM memories WHERE consolidated = 0", ())
                .await?;
            let row = rows.next().await?.expect("count row exists");
            row.get(0)?
        };

        let consolidations = {
            let mut rows = conn
                .query("SELECT COUNT(*) FROM consolidations", ())
                .await?;
            let row = rows.next().await?.expect("count row exists");
            row.get(0)?
        };

        Ok(MemoryStats {
            total_memories,
            unconsolidated,
            consolidations,
        })
    }

    pub async fn delete_memory(&self, memory_id: i64) -> Result<bool, StoreError> {
        let conn = self.db.connect()?;
        let changed = conn
            .execute("DELETE FROM memories WHERE id = ?", [memory_id])
            .await?;
        Ok(changed > 0)
    }

    pub async fn clear_all(&self) -> Result<ClearAllResult, StoreError> {
        let conn = self.db.connect()?;
        conn.execute("BEGIN", ()).await?;

        let result: Result<ClearAllResult, StoreError> = async {
            let deleted_memories = conn.execute("DELETE FROM memories", ()).await?;
            let deleted_consolidations = conn.execute("DELETE FROM consolidations", ()).await?;
            let deleted_processed_files = conn.execute("DELETE FROM processed_files", ()).await?;
            Ok(ClearAllResult {
                memories_deleted: deleted_memories,
                consolidations_deleted: deleted_consolidations,
                processed_files_deleted: deleted_processed_files,
            })
        }
        .await;

        match result {
            Ok(counts) => {
                conn.execute("COMMIT", ()).await?;
                Ok(counts)
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", ()).await;
                Err(e)
            }
        }
    }

    pub async fn is_processed_file(&self, path: &str) -> Result<bool, StoreError> {
        let conn = self.db.connect()?;
        let mut rows = conn
            .query(
                "SELECT 1 FROM processed_files WHERE path = ? LIMIT 1",
                [path],
            )
            .await?;
        Ok(rows.next().await?.is_some())
    }

    pub async fn mark_processed_file(
        &self,
        path: &str,
        processed_at: &str,
    ) -> Result<(), StoreError> {
        let conn = self.db.connect()?;
        conn.execute(
            "INSERT INTO processed_files (path, processed_at)
             VALUES (?, ?)
             ON CONFLICT(path) DO UPDATE SET processed_at = excluded.processed_at",
            (path, processed_at),
        )
        .await?;
        Ok(())
    }
}
