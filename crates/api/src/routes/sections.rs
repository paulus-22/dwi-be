//! Event section configuration — which invitation sections show, in what order.
//!
//! An event with no rows renders the full default section set (the current
//! look). Rows override: `enabled` hides a section, `sortOrder` reorders it.
//! `config` is reserved for per-section style variants in later phases.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AdminUser, Role};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct EventSection {
    pub section_key: String,
    pub sort_order: i32,
    pub enabled: bool,
    pub config: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionInput {
    pub key: String,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: Value,
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceBody {
    pub sections: Vec<SectionInput>,
}

/// `GET /v1/events/{id}/sections` — the event's section config (admin).
pub async fn list(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    admin.require_event(&state, id, Role::Viewer).await?;
    let sections = sqlx::query_as::<_, EventSection>(
        r#"SELECT "section_key", "sort_order", "enabled", "config"
           FROM "event_section" WHERE "event_id" = $1 ORDER BY "sort_order""#,
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "sections": sections })))
}

/// `PUT /v1/events/{id}/sections` — bulk replace the section config (organizer+).
pub async fn replace(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ReplaceBody>,
) -> ApiResult<Json<Value>> {
    admin.require_event(&state, id, Role::Organizer).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query(r#"DELETE FROM "event_section" WHERE "event_id" = $1"#)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for s in &body.sections {
        let key = s.key.trim();
        if key.is_empty() || key.chars().count() > 40 {
            return Err(ApiError::bad_request("invalid_key", "Kunci bagian tidak valid."));
        }
        sqlx::query(
            r#"INSERT INTO "event_section" ("event_id", "section_key", "sort_order", "enabled", "config")
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(id)
        .bind(key)
        .bind(s.sort_order)
        .bind(s.enabled)
        .bind(&s.config)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
