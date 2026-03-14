# aoma

A port of [always-on-memory-agent](https://github.com/GoogleCloudPlatform/generative-ai/tree/main/gemini/agents/always-on-memory-agent) with a few differences: single agent, embeddable as a library, libsql local db or connect to a [turso db](https://turso.tech/) to share memory with another instance.

Drop files into an inbox folder, hit an HTTP endpoint, or call it from code. Uses Gemini to extract and store structured memories, then periodically consolidates them to find connections and patterns. Agent and tools implemented with [rig](https://github.com/0xPlaygrounds/rig).

## setup

```
GEMINI_API_KEY=...
LIBSQL_URL=file:./data/aoma.db   # or libsql://your-db.turso.io/...
TURSO_TOKEN=...                   # only needed for remote turso
```

## run the server

```sh
cargo run --bin server
```

Starts on port 8888 (override with `PORT`). Watches `./inbox/` for new files. Consolidates every 30 minutes.

## endpoints

| method | path | what |
|--------|------|------|
| `POST` | `/ingest` | `{"text": "...", "source": "optional"}` |
| `GET` | `/query?q=...` | ask a question |
| `GET` | `/memories` | last 50 memories |
| `GET` | `/status` | counts |
| `POST` | `/consolidate` | trigger consolidation manually |
| `POST` | `/delete` | `{"memory_id": 123}` |
| `POST` | `/clear` | wipes everything |

## use as a library

```rust
let svc = Arc::new(MemoryService::from_env().await?);
let _bg = svc.start_background(BackgroundConfig::default());

svc.ingest("something happened today", Some("notes")).await?;
let result = svc.query("what happened?").await?;
```

See `examples/memory_service.rs`.

## multiple instances

If you run two instances against the same remote Turso DB, set `CONSOLIDATION_LOOP_ENABLED=false` on the non-primary to avoid duplicate consolidation runs.

## config

```
# agent
MODEL=gemini-3.1-flash-lite-preview
MAX_TURNS=6                    # max tool call turns for normal operations
CONSOLIDATION_MAX_TURNS=8      # max tool call turns during consolidation

# file ingestion
MAX_INLINE_BYTES=20971520      # max file size for media ingestion (default 20MB)

# watch folder
WATCH_ENABLED=true
WATCH_PATH=./inbox
WATCH_POLL_SECONDS=5
WATCH_TEXT_MAX_CHARS=10000     # text files are truncated at this length

# consolidation loop
CONSOLIDATION_LOOP_ENABLED=true
CONSOLIDATE_EVERY_MINUTES=30
```
