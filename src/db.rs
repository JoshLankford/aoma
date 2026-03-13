use libsql::{Builder, Database};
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
}

#[derive(Debug, Clone)]
pub struct NewMemory {
    pub source: String,
    pub raw_text: String,
    pub summary: String,
    pub importance: f64,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct MemoryRow {
    pub id: i64,
    pub source: String,
    pub summary: String,
    pub importance: f64,
    pub created_at: String,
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
                importance REAL NOT NULL DEFAULT 0.5,
                created_at TEXT NOT NULL,
                consolidated INTEGER NOT NULL DEFAULT 0
            )",
            (),
        )
        .await?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_memories_created_at ON memories(created_at DESC)",
            (),
        )
        .await?;
        Ok(())
    }

    pub async fn store_memory(&self, m: NewMemory) -> Result<i64, StoreError> {
        let conn = self.db.connect()?;
        conn.execute(
            "INSERT INTO memories (source, raw_text, summary, importance, created_at)
             VALUES (?, ?, ?, ?, ?)",
            (m.source, m.raw_text, m.summary, m.importance, m.created_at),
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
                "SELECT id, source, summary, importance, created_at
                 FROM memories
                 ORDER BY created_at DESC
                 LIMIT ?",
                [limit],
            )
            .await?;

        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(MemoryRow {
                id: row.get(0)?,
                source: row.get(1)?,
                summary: row.get(2)?,
                importance: row.get(3)?,
                created_at: row.get(4)?,
            });
        }
        Ok(out)
    }
}
