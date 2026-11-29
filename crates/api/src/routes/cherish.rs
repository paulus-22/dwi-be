//! Cherish the Moment — a PIN-protected public attendance + selfie gallery.
//!
//! `GET /v1/public/events/{slug}/cherish` returns every guest (with optional
//! first check-in: time, door scanner, headcount, group member; the selfie;
//! and the message they left on the RSVP). `download` streams a zip of all
//! selfies. Both require the event's `cherishPin`. The PIN is never exposed
//! through the public event payload.

use std::io::{Cursor, Write};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use chrono::{DateTime, Utc};
use dwi_domain::normalize_invite_code;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::views::guest_category;

#[derive(Deserialize)]
pub struct PinQuery {
    pin: Option<String>,
}

/// `GET /public/events/{slug}/cherish/photo?pin=…&code=…` — one guest's selfie.
#[derive(Deserialize)]
pub struct PhotoQuery {
    pin: Option<String>,
    code: String,
}

/// Body for the admin `PUT /events/{id}/cherish` — set or clear the PIN.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetCherishBody {
    /// New PIN (trimmed); empty/absent clears it and disables the page.
    #[serde(default)]
    pub pin: Option<String>,
}

/// Load an event's (id, cherish_pin). Errors with 404 when the event isn't
/// published or has no PIN (feature disabled).
async fn event_cherish(state: &AppState, slug: &str) -> ApiResult<(Uuid, String)> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        r#"SELECT "id", "cherishPin" FROM "event" WHERE "slug" = $1 AND "status" = 'PUBLISHED'"#,
    )
    .bind(slug)
    .fetch_optional(&state.db)
    .await?;
    row.filter(|(_, p)| !p.trim().is_empty())
        .ok_or_else(|| ApiError::not_found("Halaman Cerita Belum diaktifkan."))
}

fn check_pin(got: &Option<String>, expected: &str) -> ApiResult<()> {
    if got.as_deref().map(str::trim) == Some(expected) {
        Ok(())
    } else {
        Err(ApiError::forbidden("PIN tidak valid."))
    }
}

#[derive(sqlx::FromRow)]
struct CherishRow {
    code: String,
    household_name: String,
    category: Option<String>,
    is_walk_in: bool,
    attended_at: Option<DateTime<Utc>>,
    headcount: Option<i32>,
    is_override: Option<bool>,
    device: Option<String>,
    member_name: Option<String>,
    message: Option<String>,
    respondent_name: Option<String>,
    photo_key: Option<String>,
    photo_at: Option<DateTime<Utc>>,
}

const GALLERY_SQL: &str = r#"
  SELECT g."token" AS code, g."householdName" AS household_name, g."category",
         g."isWalkIn" AS is_walk_in,
         s."occurred_at" AS attended_at, s."headcount", s."override" AS is_override,
         d."name" AS device, ci."memberName" AS member_name,
         r."message", r."respondentName" AS respondent_name,
         sp."object_key" AS photo_key, sp."occurred_at" AS photo_at
  FROM "guest" g
  LEFT JOIN LATERAL (
      SELECT se."id", se."occurred_at", se."headcount", se."override", se."device_id"
      FROM "scanner_event" se
      WHERE se."event_id" = $1 AND se."kind" = 'CHECK_IN'
        AND (se."guest_id" = g."id" OR se."guest_code" = g."token")
      ORDER BY se."occurred_at" ASC LIMIT 1
  ) s ON true
  LEFT JOIN "scanner_device" d ON d."id" = s."device_id"
  LEFT JOIN "check_in" ci ON ci."id" = s."id"
  -- One row per selfie: a family guest may take several face photos at the
  -- door (each its own scanner_photo), and the wall should show them ALL,
  -- not just the latest. Guests with no photo still get one (null) row.
  LEFT JOIN "scanner_photo" sp ON sp."event_id" = $1 AND sp."hidden_at" IS NULL
      AND (sp."guest_id" = g."id" OR sp."guest_code" = g."token")
  LEFT JOIN "rsvp" r ON r."guestId" = g."id"
  WHERE g."eventId" = $1
  ORDER BY sp."occurred_at" DESC NULLS LAST, g."householdName"
"#;

/// `GET /v1/public/events/{slug}/cherish?pin=…` — the pinned gallery payload.
pub async fn gallery(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<PinQuery>,
) -> ApiResult<Json<Value>> {
    let (id, pin) = event_cherish(&state, &slug).await?;
    check_pin(&q.pin, &pin)?;

    let rows: Vec<CherishRow> = sqlx::query_as(GALLERY_SQL).bind(id).fetch_all(&state.db).await?;

    let guests: Vec<Value> = rows
        .into_iter()
        .map(|g| {
            let code_cat = guest_category(&g.code, g.category.as_deref());
            let vip = code_cat == dwi_domain::CategoryCode::Vip
                || dwi_domain::to_category_code(g.category.as_deref()) == dwi_domain::CategoryCode::Vip;
            let cat = if vip { dwi_domain::CategoryCode::Vip } else { code_cat };
            let selfie = g
                .photo_key
                .as_deref()
                .map(|k| state.storage.as_ref().map(|s| s.read_url(k)));
            let attended = g.attended_at.is_some();
            let check_in = g.attended_at.map(|at| {
                json!({
                    "at": at,
                    "headcount": g.headcount,
                    "override": g.is_override.unwrap_or(false),
                    "device": g.device,
                    "memberName": g.member_name,
                })
            });
            json!({
                "code": g.code,
                "name": g.household_name,
                "category": cat.as_str(),
                "vip": vip,
                "isWalkIn": g.is_walk_in,
                "attended": attended,
                "checkIn": check_in,
                "selfie": selfie,
                "selfieAt": g.photo_at,
                "message": g.message,
                "respondentName": g.respondent_name,
            })
        })
        .collect();

    Ok(Json(json!({ "guests": guests, "count": guests.len() })))
}

/// `GET /v1/public/events/{slug}/cherish/download?pin=…` — zip of every selfie.
pub async fn download(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<PinQuery>,
) -> ApiResult<Response> {
    let (id, pin) = event_cherish(&state, &slug).await?;
    check_pin(&q.pin, &pin)?;

    let photos: Vec<(String, Option<String>, Option<DateTime<Utc>>)> = sqlx::query_as(
        r#"SELECT sp."object_key", g."householdName", sp."occurred_at"
           FROM "scanner_photo" sp
           LEFT JOIN "guest" g ON (g."id" = sp."guest_id" OR g."token" = sp."guest_code")
           WHERE sp."event_id" = $1 AND sp."hidden_at" IS NULL
           ORDER BY sp."occurred_at""#,
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    let storage = state.storage.as_ref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "storage_not_configured",
            "Penyimpanan foto belum diatur di server.",
        )
    })?;

    let client = reqwest::Client::new();
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (i, (key, name, _)) in photos.iter().enumerate() {
            let url = storage.read_url(key);
            let resp = match client.get(&url).send().await {
                Ok(r) => r,
                Err(_) => continue, // skip a failed read; don't fail the whole zip
            };
            let resp = match resp.error_for_status() {
                Ok(r) => r,
                Err(_) => continue,
            };
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(_) => continue,
            };
            let fname = format!("{}-{:03}.jpg", sanitize(name.as_deref()), i + 1);
            if zip.start_file(&fname, opts).is_err() {
                continue;
            }
            let _ = zip.write_all(&bytes);
        }
        zip.finish().map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "zip_failed", e.to_string()))?;
    }

    let body = axum::body::Body::from(out.into_inner());
    Response::builder()
        .header("content-type", "application/zip")
        .header(
            "content-disposition",
            format!("attachment; filename=\"cherish-{slug}.zip\""),
        )
        .body(body)
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "zip_response", e.to_string()))
}

fn sanitize(name: Option<&str>) -> String {
    let cleaned: String = name
        .unwrap_or("tamu")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect();
    let cleaned = cleaned.trim().replace(' ', "-");
    if cleaned.is_empty() {
        "tamu".to_string()
    } else {
        cleaned.chars().take(60).collect()
    }
}

/// `GET /v1/public/events/{slug}/cherish/photo?pin=…&code=…` — stream one
/// guest's latest selfie as an attachment (for the individual download button).
pub async fn photo(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<PhotoQuery>,
) -> ApiResult<Response> {
    let (id, pin) = event_cherish(&state, &slug).await?;
    check_pin(&q.pin, &pin)?;
    let code = normalize_invite_code(&q.code).to_string();
    if code.is_empty() {
        return Err(ApiError::bad_request("invalid_code", "Kode tidak valid."));
    }

    let row: Option<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT sp."object_key", g."householdName"
           FROM "scanner_photo" sp
           LEFT JOIN "guest" g ON (g."id" = sp."guest_id" OR g."token" = sp."guest_code")
           WHERE sp."event_id" = $1 AND sp."guest_code" = $2 AND sp."hidden_at" IS NULL
           ORDER BY sp."occurred_at" DESC LIMIT 1"#,
    )
    .bind(id)
    .bind(&code)
    .fetch_optional(&state.db)
    .await?;
    let (key, name) = row.ok_or_else(|| ApiError::not_found("Foto tidak ditemukan."))?;

    let storage = state.storage.as_ref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "storage_not_configured",
            "Penyimpanan foto belum diatur di server.",
        )
    })?;
    let url = storage.read_url(&key);
    let bytes = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "photo_read", "Gagal membaca foto."))?
        .error_for_status()
        .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "photo_read", "Gagal membaca foto."))?
        .bytes()
        .await
        .map_err(|_| ApiError::new(StatusCode::BAD_GATEWAY, "photo_read", "Gagal membaca foto."))?;

    Response::builder()
        .header("content-type", "image/jpeg")
        .header(
            "content-disposition",
            format!("attachment; filename=\"{}-selfie.jpg\"", sanitize(name.as_deref())),
        )
        .body(axum::body::Body::from(bytes.to_vec()))
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "photo_response", e.to_string()))
}
