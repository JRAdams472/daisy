use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use pattern_kernel::evaluate::{evaluate_pattern, validate_definition, EvaluationOptions};
use pattern_kernel::geometry::Vec2;
use pattern_schema::PatternDefinition;
use serde::{Deserialize, Serialize};
use sqlx::types::Json as SqlJson;
use sqlx::{FromRow, PgPool};
use std::collections::BTreeMap;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::app::{AppState, AuthUser};
use crate::error::ApiError;

#[derive(FromRow)]
pub struct PatternRow {
    pub id: i64,
    pub author_user_id: i64,
    pub owner_user_id: Option<i64>,
    pub status: String,
    pub name: String,
    pub definition: SqlJson<PatternDefinition>,
    pub reject_reason: Option<String>,
    pub submitted_at: Option<OffsetDateTime>,
    pub reviewed_at: Option<OffsetDateTime>,
    pub reviewed_by_user_id: Option<i64>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternResponse {
    pub id: i64,
    pub author_user_id: i64,
    pub owner_user_id: Option<i64>,
    pub status: String,
    pub name: String,
    pub definition: PatternDefinition,
    pub reject_reason: Option<String>,
    pub submitted_at: Option<String>,
    pub reviewed_at: Option<String>,
    pub reviewed_by_user_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<PatternRow> for PatternResponse {
    fn from(row: PatternRow) -> Self {
        Self {
            id: row.id,
            author_user_id: row.author_user_id,
            owner_user_id: row.owner_user_id,
            status: row.status,
            name: row.name,
            definition: row.definition.0,
            reject_reason: row.reject_reason,
            submitted_at: optional_timestamp(row.submitted_at),
            reviewed_at: optional_timestamp(row.reviewed_at),
            reviewed_by_user_id: row.reviewed_by_user_id,
            created_at: timestamp(row.created_at),
            updated_at: timestamp(row.updated_at),
        }
    }
}

fn timestamp(value: OffsetDateTime) -> String {
    value
        .format(&Rfc3339)
        .unwrap_or_else(|_| "invalid timestamp".to_string())
}

fn optional_timestamp(value: Option<OffsetDateTime>) -> Option<String> {
    value.map(timestamp)
}

#[derive(Deserialize)]
pub struct DefinitionRequest {
    pub definition: PatternDefinition,
}

#[derive(Deserialize)]
pub struct RejectRequest {
    pub reason: String,
}

fn clean_reason(reason: &str) -> Result<String, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "rejection reason is required".to_string(),
        ));
    }
    if reason.chars().count() > 1000 {
        return Err(ApiError::BadRequest(
            "rejection reason is too long".to_string(),
        ));
    }
    Ok(reason.to_string())
}

fn canonical_validation_profile() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("armscyeDepth".to_string(), 210.0),
        ("backWaistLength".to_string(), 410.0),
        ("backWidth".to_string(), 344.0),
        ("bodyRise".to_string(), 280.0),
        ("bust".to_string(), 880.0),
        ("chest".to_string(), 324.0),
        ("dart".to_string(), 70.0),
        ("hip".to_string(), 940.0),
        ("hipDepth".to_string(), 206.0),
        ("neckSize".to_string(), 370.0),
        ("shoulder".to_string(), 122.5),
        ("sizeIndex".to_string(), 12.0),
        ("skirtLength".to_string(), 600.0),
        ("trouserBottom".to_string(), 220.0),
        ("waist".to_string(), 680.0),
        ("waistToFloor".to_string(), 1040.0),
    ])
}

fn validate_payload(definition: &PatternDefinition) -> Result<(), ApiError> {
    let name = definition.meta.name.trim();
    if name.is_empty() {
        return Err(ApiError::BadRequest("pattern name is required".to_string()));
    }
    if name.chars().count() > 200 {
        return Err(ApiError::BadRequest("pattern name is too long".to_string()));
    }
    validate_definition(definition).map_err(ApiError::validation)?;
    let mut fixture_definition = definition.clone();
    let canonical_profile = canonical_validation_profile();
    for (name, parameter) in &mut fixture_definition.parameters {
        if parameter.default_mm.is_none() && parameter.expr.is_none() {
            if let Some(value) = canonical_profile.get(name) {
                parameter.default_mm = Some(*value);
            }
        }
    }
    let evaluation = evaluate_pattern(&fixture_definition, &EvaluationOptions::default())
        .map_err(ApiError::validation)?;
    // Geometric piece validation (schema doc §8.2): self-intersecting piece
    // boundaries are rejected at submission so meaningless production
    // geometry can never enter the system.
    pattern_kernel::pieces::validate_pieces_geometric(&fixture_definition, &evaluation)
        .map_err(ApiError::validation)?;
    Ok(())
}

async fn fetch_pattern(pool: &PgPool, id: i64) -> Result<Option<PatternRow>, ApiError> {
    sqlx::query_as::<_, PatternRow>("SELECT * FROM patterns WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)
}

fn visible_to(row: &PatternRow, user: &AuthUser) -> bool {
    row.status == "approved" || row.owner_user_id == Some(user.id)
}

fn require_admin(user: &AuthUser) -> Result<(), ApiError> {
    if user.is_admin {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

async fn owned_private_pattern(
    pool: &PgPool,
    id: i64,
    user: &AuthUser,
) -> Result<PatternRow, ApiError> {
    let row = fetch_pattern(pool, id)
        .await?
        .ok_or(ApiError::NotFound("pattern not found"))?;
    if !visible_to(&row, user) {
        return Err(ApiError::NotFound("pattern not found"));
    }
    if row.owner_user_id != Some(user.id) {
        return Err(ApiError::Forbidden);
    }
    if row.status != "private" {
        return Err(ApiError::Conflict("only private patterns can be changed"));
    }
    Ok(row)
}

pub async fn create_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(request): Json<DefinitionRequest>,
) -> Result<(StatusCode, Json<PatternResponse>), ApiError> {
    let mut definition = request.definition;
    definition.meta.author_user_id = Some(user.id as u64);
    validate_payload(&definition)?;
    let name = definition.meta.name.trim().to_string();
    let row = sqlx::query_as::<_, PatternRow>(
        "INSERT INTO patterns (author_user_id, owner_user_id, status, name, definition) \
         VALUES ($1, $1, 'private', $2, $3) RETURNING *",
    )
    .bind(user.id)
    .bind(name)
    .bind(SqlJson(definition))
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

pub async fn list_patterns(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<PatternResponse>>, ApiError> {
    let rows = sqlx::query_as::<_, PatternRow>(
        "SELECT * FROM patterns WHERE status = 'approved' OR owner_user_id = $1 ORDER BY id",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn get_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<PatternResponse>, ApiError> {
    let row = fetch_pattern(&state.pool, id)
        .await?
        .filter(|row| visible_to(row, &user))
        .ok_or(ApiError::NotFound("pattern not found"))?;
    Ok(Json(row.into()))
}

pub async fn update_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(request): Json<DefinitionRequest>,
) -> Result<Json<PatternResponse>, ApiError> {
    owned_private_pattern(&state.pool, id, &user).await?;
    let mut definition = request.definition;
    definition.meta.author_user_id = Some(user.id as u64);
    validate_payload(&definition)?;
    let name = definition.meta.name.trim().to_string();
    let row = sqlx::query_as::<_, PatternRow>(
        "UPDATE patterns SET definition = $1, name = $2, updated_at = now() \
         WHERE id = $3 AND owner_user_id = $4 AND status = 'private' RETURNING *",
    )
    .bind(SqlJson(definition))
    .bind(name)
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict("pattern state changed during update"))?;
    Ok(Json(row.into()))
}

pub async fn delete_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    owned_private_pattern(&state.pool, id, &user).await?;
    let result = sqlx::query(
        "DELETE FROM patterns WHERE id = $1 AND owner_user_id = $2 AND status = 'private'",
    )
    .bind(id)
    .bind(user.id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 1 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::Conflict("pattern state changed during delete"))
    }
}

pub async fn submit_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<PatternResponse>, ApiError> {
    let row = owned_private_pattern(&state.pool, id, &user).await?;
    validate_payload(&row.definition.0)?;
    let updated = sqlx::query_as::<_, PatternRow>(
        "UPDATE patterns SET status = 'pending', submitted_at = now(), reviewed_at = NULL, \
         reviewed_by_user_id = NULL, reject_reason = NULL, updated_at = now() \
         WHERE id = $1 AND owner_user_id = $2 AND status = 'private' RETURNING *",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict("pattern state changed during submit"))?;
    Ok(Json(updated.into()))
}

pub async fn rescind_pattern(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<PatternResponse>, ApiError> {
    let row = fetch_pattern(&state.pool, id)
        .await?
        .filter(|row| visible_to(row, &user))
        .ok_or(ApiError::NotFound("pattern not found"))?;
    if row.owner_user_id != Some(user.id) {
        return Err(ApiError::Forbidden);
    }
    if row.status != "pending" {
        return Err(ApiError::Conflict(
            "only pending submissions can be rescinded",
        ));
    }
    let updated = sqlx::query_as::<_, PatternRow>(
        "UPDATE patterns SET status = 'private', submitted_at = NULL, updated_at = now() \
         WHERE id = $1 AND owner_user_id = $2 AND status = 'pending' RETURNING *",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict("pattern state changed during rescind"))?;
    Ok(Json(updated.into()))
}

pub async fn list_submission_queue(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<PatternResponse>>, ApiError> {
    require_admin(&user)?;
    let rows = sqlx::query_as::<_, PatternRow>(
        "SELECT * FROM patterns WHERE status = 'pending' ORDER BY submitted_at ASC, id ASC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn approve_submission(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<PatternResponse>, ApiError> {
    require_admin(&user)?;
    let row = fetch_pattern(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("submission not found"))?;
    if row.status != "pending" {
        return Err(ApiError::Conflict(
            "only pending submissions can be approved",
        ));
    }
    validate_payload(&row.definition.0)?;
    let updated = sqlx::query_as::<_, PatternRow>(
        "UPDATE patterns SET status = 'approved', owner_user_id = NULL, submitted_at = NULL, \
         reviewed_at = now(), reviewed_by_user_id = $1, reject_reason = NULL, updated_at = now() \
         WHERE id = $2 AND status = 'pending' RETURNING *",
    )
    .bind(user.id)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict(
        "submission state changed during approval",
    ))?;
    Ok(Json(updated.into()))
}

pub async fn reject_submission(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(request): Json<RejectRequest>,
) -> Result<Json<PatternResponse>, ApiError> {
    require_admin(&user)?;
    let reason = clean_reason(&request.reason)?;
    let row = fetch_pattern(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("submission not found"))?;
    if row.status != "pending" {
        return Err(ApiError::Conflict(
            "only pending submissions can be rejected",
        ));
    }
    let updated = sqlx::query_as::<_, PatternRow>(
        "UPDATE patterns SET status = 'private', submitted_at = NULL, reviewed_at = now(), \
         reviewed_by_user_id = $1, reject_reason = $2, updated_at = now() \
         WHERE id = $3 AND status = 'pending' RETURNING *",
    )
    .bind(user.id)
    .bind(reason)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict(
        "submission state changed during rejection",
    ))?;
    Ok(Json(updated.into()))
}

#[derive(FromRow)]
pub struct ProposalRow {
    pub id: i64,
    pub pattern_id: i64,
    pub proposer_user_id: i64,
    pub definition: SqlJson<PatternDefinition>,
    pub status: String,
    pub reject_reason: Option<String>,
    pub created_at: OffsetDateTime,
    pub reviewed_at: Option<OffsetDateTime>,
    pub reviewed_by_user_id: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalResponse {
    pub id: i64,
    pub pattern_id: i64,
    pub proposer_user_id: i64,
    pub definition: PatternDefinition,
    pub status: String,
    pub reject_reason: Option<String>,
    pub created_at: String,
    pub reviewed_at: Option<String>,
    pub reviewed_by_user_id: Option<i64>,
}

impl From<ProposalRow> for ProposalResponse {
    fn from(row: ProposalRow) -> Self {
        Self {
            id: row.id,
            pattern_id: row.pattern_id,
            proposer_user_id: row.proposer_user_id,
            definition: row.definition.0,
            status: row.status,
            reject_reason: row.reject_reason,
            created_at: timestamp(row.created_at),
            reviewed_at: optional_timestamp(row.reviewed_at),
            reviewed_by_user_id: row.reviewed_by_user_id,
        }
    }
}

pub async fn create_proposal(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(pattern_id): Path<i64>,
    Json(request): Json<DefinitionRequest>,
) -> Result<(StatusCode, Json<ProposalResponse>), ApiError> {
    let target = fetch_pattern(&state.pool, pattern_id)
        .await?
        .filter(|row| visible_to(row, &user))
        .ok_or(ApiError::NotFound("pattern not found"))?;
    if target.status != "approved" {
        return Err(ApiError::Conflict(
            "edit proposals require an approved canonical pattern",
        ));
    }
    let mut definition = request.definition;
    definition.meta.author_user_id = Some(user.id as u64);
    validate_payload(&definition)?;
    let row = sqlx::query_as::<_, ProposalRow>(
        "INSERT INTO pattern_edit_proposals (pattern_id, proposer_user_id, definition, status) \
         VALUES ($1, $2, $3, 'pending') RETURNING *",
    )
    .bind(pattern_id)
    .bind(user.id)
    .bind(SqlJson(definition))
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

pub async fn list_proposal_queue(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<ProposalResponse>>, ApiError> {
    require_admin(&user)?;
    let rows = sqlx::query_as::<_, ProposalRow>(
        "SELECT * FROM pattern_edit_proposals WHERE status = 'pending' ORDER BY created_at ASC, id ASC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn approve_proposal(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<ProposalResponse>, ApiError> {
    require_admin(&user)?;
    let mut tx = state.pool.begin().await?;
    let proposal = sqlx::query_as::<_, ProposalRow>(
        "SELECT * FROM pattern_edit_proposals WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound("proposal not found"))?;
    if proposal.status != "pending" {
        return Err(ApiError::Conflict("only pending proposals can be approved"));
    }
    let definition = proposal.definition.0.clone();
    validate_payload(&definition)?;
    let name = definition.meta.name.trim().to_string();
    let pattern_result = sqlx::query(
        "UPDATE patterns SET definition = $1, name = $2, updated_at = now() \
         WHERE id = $3 AND status = 'approved'",
    )
    .bind(SqlJson(definition))
    .bind(name)
    .bind(proposal.pattern_id)
    .execute(&mut *tx)
    .await?;
    if pattern_result.rows_affected() != 1 {
        return Err(ApiError::Conflict(
            "canonical pattern state changed during proposal approval",
        ));
    }
    let updated = sqlx::query_as::<_, ProposalRow>(
        "UPDATE pattern_edit_proposals SET status = 'approved', reviewed_at = now(), \
         reviewed_by_user_id = $1, reject_reason = NULL \
         WHERE id = $2 AND status = 'pending' RETURNING *",
    )
    .bind(user.id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::Conflict("proposal state changed during approval"))?;
    tx.commit().await?;
    Ok(Json(updated.into()))
}

pub async fn reject_proposal(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(request): Json<RejectRequest>,
) -> Result<Json<ProposalResponse>, ApiError> {
    require_admin(&user)?;
    let reason = clean_reason(&request.reason)?;
    let existing =
        sqlx::query_as::<_, ProposalRow>("SELECT * FROM pattern_edit_proposals WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(ApiError::NotFound("proposal not found"))?;
    if existing.status != "pending" {
        return Err(ApiError::Conflict("only pending proposals can be rejected"));
    }
    let updated = sqlx::query_as::<_, ProposalRow>(
        "UPDATE pattern_edit_proposals SET status = 'rejected', reviewed_at = now(), \
         reviewed_by_user_id = $1, reject_reason = $2 \
         WHERE id = $3 AND status = 'pending' RETURNING *",
    )
    .bind(user.id)
    .bind(reason)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::Conflict(
        "proposal state changed during rejection",
    ))?;
    Ok(Json(updated.into()))
}

const MAX_DELTA_POINTS: usize = 256;
const MAX_DELTA_ABS_MM: f64 = 1000.0;

#[derive(FromRow)]
pub struct DeltaRow {
    pub id: i64,
    pub pattern_id: i64,
    pub user_id: i64,
    pub point_deltas: SqlJson<BTreeMap<String, Vec2>>,
    pub base_updated_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaResponse {
    pub id: i64,
    pub pattern_id: i64,
    pub point_deltas: BTreeMap<String, Vec2>,
    pub base_updated_at: String,
    pub stale: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl DeltaResponse {
    fn for_pattern(row: DeltaRow, pattern: &PatternRow) -> Self {
        Self {
            id: row.id,
            pattern_id: row.pattern_id,
            stale: row.base_updated_at != pattern.updated_at,
            base_updated_at: timestamp(row.base_updated_at),
            point_deltas: row.point_deltas.0,
            created_at: timestamp(row.created_at),
            updated_at: timestamp(row.updated_at),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaRequest {
    pub point_deltas: BTreeMap<String, Vec2>,
}

fn validate_delta_payload(
    target: &PatternDefinition,
    deltas: &BTreeMap<String, Vec2>,
) -> Result<(), ApiError> {
    if deltas.len() > MAX_DELTA_POINTS {
        return Err(ApiError::BadRequest(format!(
            "alteration overlays are limited to {MAX_DELTA_POINTS} points"
        )));
    }
    for (name, delta) in deltas {
        if !target.points.contains_key(name) {
            return Err(ApiError::BadRequest(format!(
                "alteration delta targets unknown point {name}"
            )));
        }
        if !delta.x.is_finite() || !delta.y.is_finite() {
            return Err(ApiError::BadRequest(format!(
                "alteration delta for {name} must be finite"
            )));
        }
        if delta.x.abs() > MAX_DELTA_ABS_MM || delta.y.abs() > MAX_DELTA_ABS_MM {
            return Err(ApiError::BadRequest(format!(
                "alteration delta for {name} exceeds the {MAX_DELTA_ABS_MM} mm fitting limit"
            )));
        }
    }
    Ok(())
}

async fn fetch_visible_canonical_pattern(
    pool: &PgPool,
    id: i64,
    user: &AuthUser,
) -> Result<PatternRow, ApiError> {
    let row = fetch_pattern(pool, id)
        .await?
        .filter(|row| visible_to(row, user))
        .ok_or(ApiError::NotFound("pattern not found"))?;
    if row.status != "approved" {
        return Err(ApiError::Conflict(
            "alteration overlays require an approved canonical pattern",
        ));
    }
    Ok(row)
}

async fn fetch_delta(
    pool: &PgPool,
    pattern_id: i64,
    user_id: i64,
) -> Result<Option<DeltaRow>, ApiError> {
    sqlx::query_as::<_, DeltaRow>(
        "SELECT * FROM pattern_deltas WHERE pattern_id = $1 AND user_id = $2",
    )
    .bind(pattern_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)
}

pub async fn get_pattern_delta(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<Json<DeltaResponse>, ApiError> {
    let target = fetch_visible_canonical_pattern(&state.pool, id, &user).await?;
    let row = fetch_delta(&state.pool, id, user.id)
        .await?
        .ok_or(ApiError::NotFound("alteration overlay not found"))?;
    Ok(Json(DeltaResponse::for_pattern(row, &target)))
}

pub async fn put_pattern_delta(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
    Json(request): Json<DeltaRequest>,
) -> Result<Json<DeltaResponse>, ApiError> {
    let target = fetch_visible_canonical_pattern(&state.pool, id, &user).await?;
    validate_delta_payload(&target.definition.0, &request.point_deltas)?;
    let row = sqlx::query_as::<_, DeltaRow>(
        "INSERT INTO pattern_deltas (pattern_id, user_id, point_deltas, base_updated_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (pattern_id, user_id) DO UPDATE SET \
         point_deltas = EXCLUDED.point_deltas, \
         base_updated_at = EXCLUDED.base_updated_at, \
         updated_at = now() \
         RETURNING *",
    )
    .bind(id)
    .bind(user.id)
    .bind(SqlJson(request.point_deltas))
    .bind(target.updated_at)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(DeltaResponse::for_pattern(row, &target)))
}

pub async fn delete_pattern_delta(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    fetch_visible_canonical_pattern(&state.pool, id, &user).await?;
    let result = sqlx::query("DELETE FROM pattern_deltas WHERE pattern_id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 1 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound("alteration overlay not found"))
    }
}
