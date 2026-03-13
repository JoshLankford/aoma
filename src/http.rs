use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::service::{
    ConsolidateResult, DeleteResult, IngestResult, MemoriesResult, MemoryService,
    MemoryServiceError, QueryResult,
};

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<MemoryService>,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

type HttpResult<T> = Result<Json<T>, (StatusCode, Json<ErrorBody>)>;

fn bad_request(msg: impl Into<String>) -> (StatusCode, Json<ErrorBody>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorBody { error: msg.into() }),
    )
}

fn internal_error(msg: impl Into<String>) -> (StatusCode, Json<ErrorBody>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorBody { error: msg.into() }),
    )
}

#[derive(Debug, Deserialize)]
struct QueryParams {
    q: Option<String>,
}

async fn handle_query(
    State(state): State<AppState>,
    Query(params): Query<QueryParams>,
) -> HttpResult<QueryResult> {
    let question = params.q.unwrap_or_default().trim().to_string();
    if question.is_empty() {
        return Err(bad_request("missing ?q= parameter"));
    }

    let result = state
        .service
        .query(question)
        .await
        .map_err(map_service_error)?;
    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
struct IngestRequest {
    text: String,
    source: Option<String>,
}

async fn handle_ingest(
    State(state): State<AppState>,
    Json(payload): Json<IngestRequest>,
) -> HttpResult<IngestResult> {
    let result = state
        .service
        .ingest(payload.text, payload.source.as_deref())
        .await
        .map_err(map_service_error)?;
    Ok(Json(result))
}

async fn handle_consolidate(State(state): State<AppState>) -> HttpResult<ConsolidateResult> {
    let result = state
        .service
        .consolidate()
        .await
        .map_err(map_service_error)?;
    Ok(Json(result))
}

async fn handle_status(State(state): State<AppState>) -> HttpResult<crate::db::MemoryStats> {
    let stats = state.service.status().await.map_err(map_service_error)?;
    Ok(Json(stats))
}

async fn handle_memories(State(state): State<AppState>) -> HttpResult<MemoriesResult> {
    let result = state
        .service
        .memories(Some(50))
        .await
        .map_err(map_service_error)?;
    Ok(Json(result))
}

#[derive(Debug, Deserialize)]
struct DeleteRequest {
    memory_id: i64,
}

async fn handle_delete(
    State(state): State<AppState>,
    Json(payload): Json<DeleteRequest>,
) -> HttpResult<DeleteResult> {
    let result = state
        .service
        .delete(payload.memory_id)
        .await
        .map_err(map_service_error)?;
    Ok(Json(result))
}

async fn handle_clear(State(state): State<AppState>) -> HttpResult<crate::db::ClearAllResult> {
    let result = state.service.clear().await.map_err(map_service_error)?;
    Ok(Json(result))
}

fn map_service_error(err: MemoryServiceError) -> (StatusCode, Json<ErrorBody>) {
    match err {
        MemoryServiceError::InvalidInput(msg) => bad_request(msg),
        other => internal_error(other.to_string()),
    }
}

pub fn build_http_router(state: AppState) -> Router {
    Router::new()
        .route("/query", get(handle_query))
        .route("/ingest", post(handle_ingest))
        .route("/consolidate", post(handle_consolidate))
        .route("/status", get(handle_status))
        .route("/memories", get(handle_memories))
        .route("/delete", post(handle_delete))
        .route("/clear", post(handle_clear))
        .with_state(state)
}
