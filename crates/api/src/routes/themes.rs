//! Custom themes — dashboard-designed palettes/designs, reusable across events.
//!
//! A custom theme carries the invitation `design` + `tokens` (the same key set
//! as the built-in themes) and the scanner's `scannerTokens` (`--color-*`
//! names). Events reference one via `event.customThemeId`; the public payload
//! and the scanner snapshot carry the data so both apps render it with zero
//! code changes. Deleting a theme falls back to the event's base theme.

use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct CustomTheme {
    pub id: Uuid,
    pub name: String,
    pub design: Value,
    pub tokens: Value,
    pub scanner_tokens: Value,
    /// Layout template: the section config applied when the theme is assigned.
    pub sections: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeInput {
    pub name: String,
    #[serde(default)]
    pub design: Value,
    #[serde(default)]
    pub tokens: Value,
    #[serde(default)]
    pub scanner_tokens: Value,
    /// Layout template (array of {key, sortOrder, enabled, config}).
    #[serde(default)]
    pub sections: Value,
}

fn validate(input: &ThemeInput) -> ApiResult<()> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(ApiError::bad_request(
            "invalid_name",
            "Nama tema wajib diisi (maks. 60 karakter).",
        ));
    }
    if !input.design.is_object() || !input.tokens.is_object() || !input.scanner_tokens.is_object() {
        return Err(ApiError::bad_request(
            "invalid_payload",
            "design, tokens, dan scannerTokens harus berupa objek.",
        ));
    }
    if !input.sections.is_array() {
        return Err(ApiError::bad_request("invalid_payload", "sections harus berupa array."));
    }
    Ok(())
}

/// `GET /v1/custom-themes` — every custom theme (any authenticated admin).
pub async fn list(State(state): State<AppState>, AdminUser(_): AdminUser) -> ApiResult<Json<Value>> {
    let themes = sqlx::query_as::<_, CustomTheme>(
        r#"SELECT "id", "name", "design", "tokens", "scannerTokens" AS scanner_tokens, "sections",
                  "createdAt" AT TIME ZONE 'UTC' AS created_at, "updatedAt" AT TIME ZONE 'UTC' AS updated_at
           FROM "custom_theme" ORDER BY "name""#,
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({ "themes": themes })))
}

/// `POST /v1/custom-themes` — create a custom theme.
pub async fn create(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Json(body): Json<ThemeInput>,
) -> ApiResult<Json<Value>> {
    validate(&body)?;
    let id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO "custom_theme" ("id", "name", "design", "tokens", "scannerTokens", "sections", "created_by")
           VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
    )
    .bind(id)
    .bind(body.name.trim())
    .bind(&body.design)
    .bind(&body.tokens)
    .bind(&body.scanner_tokens)
    .bind(&body.sections)
    .bind(admin.id)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "ok": true, "id": id })))
}

/// `PUT /v1/custom-themes/{id}` — update a custom theme.
pub async fn update(
    State(state): State<AppState>,
    AdminUser(_): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ThemeInput>,
) -> ApiResult<Json<Value>> {
    validate(&body)?;
    let upd = sqlx::query(
        r#"UPDATE "custom_theme" SET "name" = $1, "design" = $2, "tokens" = $3,
              "scannerTokens" = $4, "sections" = $5, "updatedAt" = now() WHERE "id" = $6"#,
    )
    .bind(body.name.trim())
    .bind(&body.design)
    .bind(&body.tokens)
    .bind(&body.scanner_tokens)
    .bind(&body.sections)
    .bind(id)
    .execute(&state.db)
    .await?;
    if upd.rows_affected() == 0 {
        return Err(ApiError::not_found("Tema tidak ditemukan."));
    }
    Ok(Json(json!({ "ok": true })))
}

/// `DELETE /v1/custom-themes/{id}` — delete; events fall back to their base theme.
pub async fn delete(
    State(state): State<AppState>,
    AdminUser(_): AdminUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let upd = sqlx::query(r#"DELETE FROM "custom_theme" WHERE "id" = $1"#)
        .bind(id)
        .execute(&state.db)
        .await?;
    if upd.rows_affected() == 0 {
        return Err(ApiError::not_found("Tema tidak ditemukan."));
    }
    Ok(Json(json!({ "ok": true })))
}

/// `PUT /v1/events/{id}/theme` — assign (or clear) an event's custom theme.
pub async fn set_event_theme(
    State(state): State<AppState>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SetEventThemeBody>,
) -> ApiResult<Json<Value>> {
    admin.require_event(&state, id, crate::auth::Role::Organizer).await?;
    let theme_id = body.custom_theme_id;
    if let Some(tid) = theme_id {
        let exists: Option<Uuid> = sqlx::query_scalar(r#"SELECT "id" FROM "custom_theme" WHERE "id" = $1"#)
            .bind(tid)
            .fetch_optional(&state.db)
            .await?;
        if exists.is_none() {
            return Err(ApiError::bad_request("unknown_theme", "Tema kustom tidak ditemukan."));
        }
    }
    sqlx::query(r#"UPDATE "event" SET "customThemeId" = $1, "updatedAt" = now() WHERE "id" = $2"#)
        .bind(theme_id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true, "customThemeId": theme_id })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetEventThemeBody {
    /// Custom theme id, or null to clear (fall back to the base theme).
    pub custom_theme_id: Option<Uuid>,
}
