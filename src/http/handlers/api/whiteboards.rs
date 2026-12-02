use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::db;
use laravel::prelude::*;
use rand::Rng;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::events::{WhiteboardCleared, WhiteboardStrokeCommitted};
use crate::models::User;

const LEASE_SECONDS: i64 = 30;
const PAGE_SIZE: i64 = 200;

#[derive(Clone)]
struct BoardContext {
    session_id: i64,
    status: String,
    active_slot: Option<i64>,
    role: String,
}

struct LeaseRow {
    user_id: Option<i64>,
    token_ciphertext: Option<String>,
    generation: i64,
    expires_at: i64,
}

enum LeaseOutcome {
    Granted {
        token: String,
        generation: i64,
        expires_at: i64,
        replayed: bool,
    },
    Queued(Option<i64>),
    Closed,
    NotPresent,
    Forbidden,
    NotFound,
    Unavailable,
}

#[laravel::input]
#[derive(Serialize)]
#[serde(deny_unknown_fields)]
pub struct BoardPoint {
    #[validate(min_value(0), max_value(1))]
    x: f64,
    #[validate(min_value(0), max_value(1))]
    y: f64,
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub struct LeaseInput {
    #[validate(required, max_length(64))]
    token: String,
    #[validate(min_value(1))]
    generation: i64,
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub struct StrokeInput {
    #[validate(required, max_length(36))]
    client_stroke_id: String,
    #[validate(required, max_length(64))]
    lease_token: String,
    #[validate(min_value(1))]
    generation: i64,
    points: Vec<BoardPoint>,
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub struct ClearInput {
    #[validate(required, max_length(36))]
    client_clear_id: String,
    #[validate(required, max_length(5))]
    confirmation: String,
}

#[laravel::query]
pub struct ChangesQuery {
    #[validate(min_value(0))]
    after_version: i64,
}

pub async fn lease_status(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
) -> laravel::Result<Response> {
    let Some(context) = board_context(whiteboard_id, user.id).await? else {
        return Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible."));
    };
    if !is_open(&context) {
        return Ok(api_error(StatusCode::GONE, "La sesión está cerrada."));
    }

    let now = now_epoch();
    let lease = db::query!(
        "SELECT user_id, generation, expires_at FROM whiteboard_leases WHERE whiteboard_id = {whiteboard_id}"
    )
    .select_one()
    .await?;
    let (owner, expires_at) = if let Some(lease) = lease {
        let owner_id: Option<i64> = lease.try_get("user_id")?;
        let lease_expiry: i64 = lease.try_get("expires_at")?;
        if let Some(owner_id) = owner_id.filter(|_| lease_expiry > now) {
            let owner = db::query!("SELECT id, name FROM users WHERE id = {owner_id}")
                .select_one()
                .await?;
            let owner = match owner {
                Some(owner) => {
                    let id: i64 = owner.try_get("id")?;
                    let name: String = owner.try_get("name")?;
                    Some(json!({ "id": id, "name": name }))
                }
                None => None,
            };
            (owner, Some(lease_expiry))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let queue_position = queue_position(whiteboard_id, user.id).await?;
    Ok(Json(json!({
        "data": {
            "state": "open",
            "owner": owner,
            "expires_at": expires_at,
            "queue_position": queue_position,
        }
    }))
    .into_response()
    .with_header("cache-control", "no-store"))
}

pub async fn lease_acquire(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
) -> laravel::Result<Response> {
    let outcome = acquire_lease(user.id, whiteboard_id, false).await?;
    Ok(lease_response(outcome))
}

pub async fn lease_recover(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
) -> laravel::Result<Response> {
    let outcome = acquire_lease(user.id, whiteboard_id, true).await?;
    Ok(lease_response(outcome))
}

pub async fn lease_renew(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
    Valid(input): Valid<LeaseInput>,
) -> laravel::Result<Response> {
    if !valid_token(&input.token) {
        return Ok(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "El token del turno no es válido.",
        ));
    }

    let outcome = db::transaction(async |_| {
        let Some(context) = board_context(whiteboard_id, user.id).await? else {
            return Ok("not_found");
        };
        if !is_open(&context) {
            return Ok("closed");
        }
        if !is_present(whiteboard_id, user.id).await? {
            return Ok("not_present");
        }

        let now = now_epoch();
        let token_hash = sha256(&input.token);
        let user_id = user.id;
        let generation = input.generation;
        let expires_at = now + LEASE_SECONDS;
        let changed = db::query!(
            "UPDATE whiteboard_leases SET expires_at = {expires_at} \
             WHERE whiteboard_id = {whiteboard_id} AND user_id = {user_id} AND token_hash = {token_hash} \
             AND generation = {generation} AND expires_at > {now}"
        )
        .update()
        .await?;
        Ok(if changed == 1 { "renewed" } else { "conflict" })
    })
    .await?;

    match outcome {
        "renewed" => Ok(
            Json(json!({ "data": { "renewed": true, "expires_at": now_epoch() + LEASE_SECONDS } }))
                .into_response()
                .with_header("cache-control", "no-store"),
        ),
        "closed" => Ok(api_error(StatusCode::GONE, "La sesión está cerrada.")),
        "not_present" => Ok(api_error(
            StatusCode::CONFLICT,
            "Debes estar en la sesión para renovar el turno.",
        )),
        "not_found" => Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible.")),
        _ => Ok(
            Json(json!({ "renewed": false, "message": "El turno venció o cambió de propietario." }))
                .with_status(StatusCode::CONFLICT)
                .into_response(),
        ),
    }
}

pub async fn lease_release(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
    Valid(input): Valid<LeaseInput>,
) -> laravel::Result<Response> {
    if !valid_token(&input.token) {
        return Ok(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "El token del turno no es válido.",
        ));
    }

    let outcome = db::transaction(async |_| {
        let Some(context) = board_context(whiteboard_id, user.id).await? else {
            return Ok("not_found");
        };
        if !is_open(&context) {
            return Ok("closed");
        }

        let now = now_epoch();
        let token_hash = sha256(&input.token);
        let user_id = user.id;
        let generation = input.generation;
        let changed = db::query!(
            "UPDATE whiteboard_leases SET user_id = NULL, token_hash = NULL, token_ciphertext = NULL, expires_at = {now} \
             WHERE whiteboard_id = {whiteboard_id} AND user_id = {user_id} AND token_hash = {token_hash} \
             AND generation = {generation} AND expires_at > {now}"
        )
        .update()
        .await?;
        Ok(if changed == 1 { "released" } else { "conflict" })
    })
    .await?;

    match outcome {
        "released" => Ok(Json(json!({ "data": { "released": true } }))
            .into_response()
            .with_header("cache-control", "no-store")),
        "closed" => Ok(api_error(StatusCode::GONE, "La sesión está cerrada.")),
        "not_found" => Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible.")),
        _ => Ok(
            Json(json!({ "released": false, "message": "El turno venció o cambió de propietario." }))
                .with_status(StatusCode::CONFLICT)
                .into_response(),
        ),
    }
}

enum AppendOutcome {
    Created(Value),
    Replayed(Value),
    IdempotencyConflict,
    Closed,
    NotPresent,
    NotFound,
    LeaseConflict,
}

enum ClearOutcome {
    Created(Value),
    Replayed(Value),
    Closed,
    NotPresent,
    Forbidden,
    NotFound,
}

pub async fn store_stroke(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
    Valid(input): Valid<StrokeInput>,
) -> laravel::Result<Response> {
    if !valid_uuid(&input.client_stroke_id)
        || !valid_token(&input.lease_token)
        || input.points.is_empty()
        || input.points.len() > 1000
        || input.points.iter().any(|point| {
            !point.x.is_finite()
                || !point.y.is_finite()
                || !(0.0..=1.0).contains(&point.x)
                || !(0.0..=1.0).contains(&point.y)
        })
    {
        return Ok(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "El trazo no cumple el contrato de entrada.",
        ));
    }

    let points = serde_json::to_value(&input.points)?;
    let encoded_points = serde_json::to_string(&points)?;
    let payload_hash = sha256(&encoded_points);
    let client_stroke_id = input.client_stroke_id.clone();
    let lease_token_hash = sha256(&input.lease_token);
    let generation = input.generation;
    let user_id = user.id;

    let outcome = db::transaction(async |_| {
        let Some(context) = board_context(whiteboard_id, user_id).await? else {
            return Ok(AppendOutcome::NotFound);
        };
        let session_id = context.session_id;
        let session = db::query!(
            "SELECT status, active_slot FROM classroom_sessions WHERE id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let session_status: String = session.try_get("status")?;
        let active_slot: Option<i64> = session.try_get("active_slot")?;
        if session_status != "open" || active_slot != Some(1) {
            return Ok(AppendOutcome::Closed);
        }

        if !is_present(whiteboard_id, user_id).await? {
            return Ok(AppendOutcome::NotPresent);
        }

        let now = now_epoch();
        let lease = db::query!(
            "SELECT user_id, token_hash, generation, expires_at FROM whiteboard_leases WHERE whiteboard_id = {whiteboard_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(lease) = lease else {
            return Ok(AppendOutcome::LeaseConflict);
        };
        let lease_owner: Option<i64> = lease.try_get("user_id")?;
        let stored_token_hash: Option<String> = lease.try_get("token_hash")?;
        let stored_generation: i64 = lease.try_get("generation")?;
        let expires_at: i64 = lease.try_get("expires_at")?;
        if lease_owner != Some(user_id)
            || stored_generation != generation
            || expires_at <= now
            || stored_token_hash.as_deref() != Some(lease_token_hash.as_str())
        {
            return Ok(AppendOutcome::LeaseConflict);
        }

        let board = db::query!(
            "SELECT version FROM whiteboards WHERE id = {whiteboard_id} AND classroom_session_id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let existing = db::query!(
            "SELECT version, points, payload_hash, created_at FROM whiteboard_strokes \
             WHERE whiteboard_id = {whiteboard_id} AND user_id = {user_id} AND client_stroke_id = {client_stroke_id}"
        )
        .select_one()
        .await?;
        if let Some(existing) = existing {
            let existing_hash: Option<String> = existing.try_get("payload_hash")?;
            if existing_hash.as_deref() != Some(payload_hash.as_str()) {
                return Ok(AppendOutcome::IdempotencyConflict);
            }
            let version: i64 = existing.try_get("version")?;
            let created_at: laravel::time::Timestamp = existing.try_get("created_at")?;
            return Ok(AppendOutcome::Replayed(json!({
                "type": "stroke",
                "client_stroke_id": client_stroke_id,
                "client_clear_id": null,
                "version": version,
                "points": points,
                "created_at": created_at,
            })));
        }

        let current_version: i64 = board.try_get("version")?;
        let version = current_version + 1;
        let now_timestamp = laravel::now().timestamp();
        db::query!(
            "INSERT INTO whiteboard_strokes (whiteboard_id, user_id, operation_type, client_stroke_id, client_clear_id, version, points, payload_hash, created_at) \
             VALUES ({whiteboard_id}, {user_id}, 'stroke', {client_stroke_id}, NULL, {version}, {points}, {payload_hash}, {now_timestamp})"
        )
        .insert()
        .await?;
        db::query!(
            "UPDATE whiteboards SET version = {version}, updated_at = {now_timestamp} WHERE id = {whiteboard_id}"
        )
        .update()
        .await?;

        Ok(AppendOutcome::Created(json!({
            "type": "stroke",
            "client_stroke_id": client_stroke_id,
            "client_clear_id": null,
            "version": version,
            "points": points,
            "created_at": now_timestamp,
        })))
    })
    .await?;

    match outcome {
        AppendOutcome::Created(stroke) => {
            let version = stroke["version"].as_i64().unwrap_or_default();
            WhiteboardStrokeCommitted {
                board_id: whiteboard_id,
                version,
                client_stroke_id,
                points,
            }
            .dispatch()
            .await?;
            crate::jobs::CompactWhiteboard { whiteboard_id }.dispatch().await?;
            Ok((StatusCode::CREATED, Json(json!({ "data": stroke })))
                .into_response()
                .with_header("cache-control", "no-store"))
        }
        AppendOutcome::Replayed(stroke) => Ok(Json(json!({ "data": stroke, "replayed": true }))
            .into_response()
            .with_header("cache-control", "no-store")),
        AppendOutcome::IdempotencyConflict => Ok((
            StatusCode::CONFLICT,
            Json(
                json!({ "code": "IDEMPOTENCY_CONFLICT", "message": "El identificador ya se usó con otro contenido." }),
            ),
        )
            .into_response()),
        AppendOutcome::Closed => Ok(api_error(StatusCode::GONE, "La sesión está cerrada.")),
        AppendOutcome::NotPresent => Ok(api_error(
            StatusCode::CONFLICT,
            "Debes estar en la sesión para escribir.",
        )),
        AppendOutcome::NotFound => Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible.")),
        AppendOutcome::LeaseConflict => Ok(api_error(
            StatusCode::CONFLICT,
            "El turno venció o cambió de propietario.",
        )),
    }
}

pub async fn clear(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
    Valid(input): Valid<ClearInput>,
) -> laravel::Result<Response> {
    if !valid_uuid(&input.client_clear_id) || input.confirmation != "CLEAR" {
        return Ok(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Confirma la limpieza y proporciona un UUID válido.",
        ));
    }

    let client_clear_id = input.client_clear_id.clone();
    let user_id = user.id;
    let outcome = db::transaction(async |_| {
        let Some(context) = board_context(whiteboard_id, user_id).await? else {
            return Ok(ClearOutcome::NotFound);
        };
        let session_id = context.session_id;
        let session = db::query!(
            "SELECT status, active_slot FROM classroom_sessions WHERE id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let session_status: String = session.try_get("status")?;
        let active_slot: Option<i64> = session.try_get("active_slot")?;
        if session_status != "open" || active_slot != Some(1) {
            return Ok(ClearOutcome::Closed);
        }
        if context.role != "instructor" {
            return Ok(ClearOutcome::Forbidden);
        }
        if !is_present(whiteboard_id, user_id).await? {
            return Ok(ClearOutcome::NotPresent);
        }

        let board = db::query!(
            "SELECT version FROM whiteboards WHERE id = {whiteboard_id} AND classroom_session_id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let existing = db::query!(
            "SELECT version, created_at FROM whiteboard_strokes WHERE whiteboard_id = {whiteboard_id} AND user_id = {user_id} AND client_clear_id = {client_clear_id}"
        )
        .select_one()
        .await?;
        if let Some(existing) = existing {
            let version: i64 = existing.try_get("version")?;
            let created_at: laravel::time::Timestamp = existing.try_get("created_at")?;
            return Ok(ClearOutcome::Replayed(json!({
                "type": "clear", "client_clear_id": client_clear_id, "version": version, "points": [], "created_at": created_at,
            })));
        }

        let current_version: i64 = board.try_get("version")?;
        let version = current_version + 1;
        let now = laravel::now().timestamp();
        db::query!(
            "INSERT INTO whiteboard_strokes (whiteboard_id, user_id, operation_type, client_stroke_id, client_clear_id, version, points, payload_hash, created_at) \
             VALUES ({whiteboard_id}, {user_id}, 'clear', NULL, {client_clear_id}, {version}, NULL, NULL, {now})"
        )
        .insert()
        .await?;
        db::query!(
            "UPDATE whiteboards SET version = {version}, updated_at = {now} WHERE id = {whiteboard_id}"
        )
        .update()
        .await?;

        Ok(ClearOutcome::Created(json!({
            "type": "clear", "client_clear_id": client_clear_id, "version": version, "points": [], "created_at": now,
        })))
    })
    .await?;

    match outcome {
        ClearOutcome::Created(operation) => {
            let version = operation["version"].as_i64().unwrap_or_default();
            WhiteboardCleared {
                board_id: whiteboard_id,
                version,
            }
            .dispatch()
            .await?;
            crate::jobs::CompactWhiteboard { whiteboard_id }.dispatch().await?;
            Ok((StatusCode::CREATED, Json(json!({ "data": operation })))
                .into_response()
                .with_header("cache-control", "no-store"))
        }
        ClearOutcome::Replayed(operation) => Ok(Json(json!({ "data": operation, "replayed": true }))
            .into_response()
            .with_header("cache-control", "no-store")),
        ClearOutcome::Closed => Ok(api_error(StatusCode::GONE, "La sesión está cerrada.")),
        ClearOutcome::NotPresent => Ok(api_error(
            StatusCode::CONFLICT,
            "Debes estar en la sesión para limpiar.",
        )),
        ClearOutcome::Forbidden => Ok(api_error(
            StatusCode::FORBIDDEN,
            "Solo el instructor puede limpiar el pizarrón.",
        )),
        ClearOutcome::NotFound => Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible.")),
    }
}

pub async fn changes(
    Authenticated(user): Authenticated<User>,
    Params(whiteboard_id): Params<i64>,
    Query(query): Query<ChangesQuery>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let Some(context) = board_context(whiteboard_id, user_id).await? else {
        return Ok(api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible."));
    };
    if !is_open(&context) {
        return Ok(api_error(StatusCode::GONE, "La sesión está cerrada."));
    }
    if !is_present(whiteboard_id, user_id).await? {
        return Ok(api_error(
            StatusCode::CONFLICT,
            "Debes estar en la sesión para consultar cambios.",
        ));
    }

    let board = db::query!("SELECT version FROM whiteboards WHERE id = {whiteboard_id}")
        .select_one()
        .await?
        .or_abort(404)?;
    let observed_version: i64 = board.try_get("version")?;
    if query.after_version > observed_version {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "code": "RESYNC_REQUIRED", "message": "El historial no permite continuar desde esa versión; se requiere resincronizar." })),
        )
            .into_response());
    }

    compact_whiteboard(whiteboard_id).await?;

    let board = db::query!("SELECT version FROM whiteboards WHERE id = {whiteboard_id}")
        .select_one()
        .await?
        .or_abort(404)?;
    let current_version: i64 = board.try_get("version")?;
    let last_clear = db::query!(
        "SELECT version, client_clear_id, created_at FROM whiteboard_strokes \
         WHERE whiteboard_id = {whiteboard_id} AND operation_type = 'clear' AND version <= {current_version} \
         ORDER BY version DESC LIMIT 1"
    )
    .select_one()
    .await?;
    let last_clear_version = match last_clear.as_ref() {
        Some(row) => Some(row.try_get::<i64>("version")?),
        None => None,
    };

    let snapshot_row = db::query!(
        "SELECT version, content FROM whiteboard_snapshots WHERE whiteboard_id = {whiteboard_id} AND slot = 'current'"
    )
    .select_one()
    .await?;
    let snapshot = if let Some(row) = snapshot_row {
        let version: i64 = row.try_get("version")?;
        let content: Value = row.try_get("content")?;
        if version > query.after_version && version <= current_version {
            valid_snapshot(content, version, last_clear_version)
        } else {
            None
        }
    } else {
        None
    };
    let include_clear_marker =
        snapshot.is_none() && last_clear_version.is_some_and(|version| query.after_version < version);
    let cursor = snapshot
        .as_ref()
        .and_then(|value| value.get("version").and_then(Value::as_i64))
        .or_else(|| include_clear_marker.then_some(last_clear_version).flatten())
        .unwrap_or(query.after_version);
    let page_size = PAGE_SIZE - i64::from(include_clear_marker);

    let rows = db::query!(
        "SELECT operation_type, client_stroke_id, client_clear_id, version, points, created_at \
         FROM whiteboard_strokes WHERE whiteboard_id = {whiteboard_id} AND version > {cursor} \
         AND version <= {current_version} ORDER BY version LIMIT 201"
    )
    .select()
    .await?;
    let has_more = rows.len() as i64 > page_size;
    let mut operations = Vec::with_capacity(rows.len().min(page_size as usize) + usize::from(include_clear_marker));
    if include_clear_marker {
        if let Some(row) = last_clear.as_ref() {
            let version: i64 = row.try_get("version")?;
            let client_clear_id: Option<String> = row.try_get("client_clear_id")?;
            let created_at: laravel::time::Timestamp = row.try_get("created_at")?;
            operations.push(json!({
                "type": "clear",
                "client_stroke_id": null,
                "client_clear_id": client_clear_id,
                "version": version,
                "points": [],
                "created_at": created_at,
            }));
        }
    }
    for row in rows.into_iter().take(page_size as usize) {
        let operation_type: String = row.try_get("operation_type")?;
        let client_stroke_id: Option<String> = row.try_get("client_stroke_id")?;
        let client_clear_id: Option<String> = row.try_get("client_clear_id")?;
        let version: i64 = row.try_get("version")?;
        let points: Option<Value> = row.try_get("points")?;
        let created_at: laravel::time::Timestamp = row.try_get("created_at")?;
        operations.push(json!({
            "type": operation_type,
            "client_stroke_id": client_stroke_id,
            "client_clear_id": client_clear_id,
            "version": version,
            "points": points.unwrap_or_else(|| json!([])),
            "created_at": created_at,
        }));
    }

    let mut expected_version = cursor + 1;
    for operation in operations.iter().skip(usize::from(include_clear_marker)) {
        if operation["version"].as_i64() != Some(expected_version) {
            return Ok((
                StatusCode::CONFLICT,
                Json(json!({ "code": "RESYNC_REQUIRED", "message": "El historial no permite continuar desde esa versión; se requiere resincronizar." })),
            )
                .into_response());
        }
        expected_version += 1;
    }
    let last_covered_version = operations
        .last()
        .and_then(|operation| operation["version"].as_i64())
        .unwrap_or(cursor);
    if (operations.is_empty() && cursor < current_version) || (!has_more && last_covered_version != current_version) {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "code": "RESYNC_REQUIRED", "message": "El historial no permite continuar desde esa versión; se requiere resincronizar." })),
        )
            .into_response());
    }

    let mut data = json!({
        "current_version": current_version,
        "changes": operations,
        "has_more": has_more,
    });
    if let Some(snapshot) = snapshot {
        data["snapshot"] = snapshot;
    }

    Ok(Json(json!({ "data": data }))
        .into_response()
        .with_header("cache-control", "no-store"))
}

fn valid_snapshot(content: Value, version: i64, last_clear_version: Option<i64>) -> Option<Value> {
    let content_clear_version = match content.get("last_clear_version")? {
        Value::Null => None,
        value => Some(value.as_i64()?),
    };
    if content_clear_version != last_clear_version
        || content_clear_version.is_some_and(|clear_version| clear_version > version)
    {
        return None;
    }

    let strokes = content.get("strokes")?.as_array()?;
    let mut visible_strokes = Vec::with_capacity(strokes.len());
    for stroke in strokes {
        let client_stroke_id = stroke.get("client_stroke_id")?.as_str()?;
        let stroke_version = stroke.get("version")?.as_i64()?;
        let points = stroke.get("points")?.as_array()?;
        if stroke_version > version
            || points.iter().any(|point| {
                !point.get("x").is_some_and(Value::is_number) || !point.get("y").is_some_and(Value::is_number)
            })
        {
            return None;
        }
        visible_strokes.push(json!({
            "client_stroke_id": client_stroke_id,
            "version": stroke_version,
            "points": points,
        }));
    }

    Some(json!({
        "version": version,
        "last_clear_version": content_clear_version,
        "strokes": visible_strokes,
    }))
}

pub async fn compact_whiteboard(whiteboard_id: i64) -> laravel::Result<()> {
    let board = db::query!("SELECT version FROM whiteboards WHERE id = {whiteboard_id}")
        .select_one()
        .await?;
    let Some(board) = board else {
        return Ok(());
    };
    let observed_version: i64 = board.try_get("version")?;
    let current_snapshot = db::query!(
        "SELECT version FROM whiteboard_snapshots WHERE whiteboard_id = {whiteboard_id} AND slot = 'current'"
    )
    .select_one()
    .await?;
    if current_snapshot
        .as_ref()
        .map(|snapshot| snapshot.try_get::<i64>("version"))
        .transpose()?
        .is_some_and(|version| version >= observed_version)
    {
        return Ok(());
    }

    db::transaction(async |_| {
        let board = db::query!(
            "SELECT version FROM whiteboards WHERE id = {whiteboard_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(board) = board else {
            return Ok(());
        };
        let board_version: i64 = board.try_get("version")?;

        let current = db::query!(
            "SELECT version, content, created_at FROM whiteboard_snapshots \
             WHERE whiteboard_id = {whiteboard_id} AND slot = 'current' FOR UPDATE"
        )
        .select_one()
        .await?;
        let previous = if current.is_none() {
            db::query!(
                "SELECT version, content, created_at FROM whiteboard_snapshots \
                 WHERE whiteboard_id = {whiteboard_id} AND slot = 'previous' FOR UPDATE"
            )
            .select_one()
            .await?
        } else {
            None
        };
        let (cursor, mut content, created_at) = if let Some(row) = current.as_ref().or(previous.as_ref()) {
            (
                row.try_get::<i64>("version")?,
                row.try_get::<Value>("content")?,
                row.try_get::<laravel::time::Timestamp>("created_at")?,
            )
        } else {
            (0, json!({ "last_clear_version": null, "strokes": [] }), laravel::now().timestamp())
        };

        if board_version <= cursor {
            if current.is_none() {
                db::query!(
                    "INSERT INTO whiteboard_snapshots (whiteboard_id, slot, version, content, created_at, updated_at) \
                     VALUES ({whiteboard_id}, 'current', {cursor}, {content}, {created_at}, {created_at})"
                )
                .insert()
                .await?;
            }
            return Ok(());
        }

        let rows = db::query!(
            "SELECT operation_type, client_stroke_id, version, points FROM whiteboard_strokes \
             WHERE whiteboard_id = {whiteboard_id} AND version > {cursor} AND version <= {board_version} \
             ORDER BY version LIMIT 1001"
        )
        .select()
        .await?;
        if rows.is_empty() {
            return Ok(());
        }

        let mut expected_version = cursor + 1;
        let mut snapshot_version = cursor;
        for row in rows.iter().take(1000) {
            let operation_type: String = row.try_get("operation_type")?;
            let version: i64 = row.try_get("version")?;
            if version != expected_version {
                return Ok(());
            }
            if operation_type == "clear" {
                content = json!({ "last_clear_version": version, "strokes": [] });
            } else if operation_type == "stroke" {
                let Some(client_stroke_id) = row.try_get::<Option<String>>("client_stroke_id")? else {
                    return Ok(());
                };
                let Some(points) = row.try_get::<Option<Value>>("points")? else {
                    return Ok(());
                };
                let Some(strokes) = content.get_mut("strokes").and_then(Value::as_array_mut) else {
                    return Ok(());
                };
                strokes.push(json!({
                    "client_stroke_id": client_stroke_id,
                    "version": version,
                    "points": points,
                }));
            } else {
                return Ok(());
            }
            snapshot_version = version;
            expected_version += 1;
        }

        let now = laravel::now().timestamp();
        if let Some(current) = current.as_ref() {
            let current_version: i64 = current.try_get("version")?;
            let current_content: Value = current.try_get("content")?;
            let current_created_at: laravel::time::Timestamp = current.try_get("created_at")?;
            db::query!(
                "INSERT INTO whiteboard_snapshots (whiteboard_id, slot, version, content, created_at, updated_at) \
                 VALUES ({whiteboard_id}, 'previous', {current_version}, {current_content}, {current_created_at}, {now}) \
                 ON DUPLICATE KEY UPDATE version = VALUES(version), content = VALUES(content), updated_at = VALUES(updated_at)"
            )
            .insert()
            .await?;
        }
        db::query!(
            "INSERT INTO whiteboard_snapshots (whiteboard_id, slot, version, content, created_at, updated_at) \
             VALUES ({whiteboard_id}, 'current', {snapshot_version}, {content}, {created_at}, {now}) \
             ON DUPLICATE KEY UPDATE version = VALUES(version), content = VALUES(content), updated_at = VALUES(updated_at)"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

async fn acquire_lease(user_id: i64, whiteboard_id: i64, recover: bool) -> laravel::Result<LeaseOutcome> {
    db::transaction(async |_| {
        let Some(context) = board_context(whiteboard_id, user_id).await? else {
            return Ok(LeaseOutcome::NotFound);
        };
        if !is_open(&context) {
            return Ok(LeaseOutcome::Closed);
        }
        if recover && context.role != "instructor" {
            return Ok(LeaseOutcome::Forbidden);
        }
        if !recover && !is_present(whiteboard_id, user_id).await? {
            return Ok(LeaseOutcome::NotPresent);
        }

        db::query!(
            "INSERT IGNORE INTO whiteboard_leases (whiteboard_id, user_id, token_hash, token_ciphertext, generation, expires_at) VALUES ({whiteboard_id}, NULL, NULL, NULL, 0, 0)"
        )
        .insert()
        .await?;

        let row = db::query!(
            "SELECT user_id, token_ciphertext, generation, expires_at FROM whiteboard_leases WHERE whiteboard_id = {whiteboard_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let lease = LeaseRow {
            user_id: row.try_get("user_id")?,
            token_ciphertext: row.try_get("token_ciphertext")?,
            generation: row.try_get("generation")?,
            expires_at: row.try_get("expires_at")?,
        };
        let now = now_epoch();

        if lease.expires_at > now {
            if lease.user_id == Some(user_id) {
                if let Some(ciphertext) = &lease.token_ciphertext {
                    if let Ok(token) = crypt::decrypt_string(ciphertext) {
                        return Ok(LeaseOutcome::Granted {
                            token,
                            generation: lease.generation,
                            expires_at: lease.expires_at,
                            replayed: true,
                        });
                    }
                }
            } else if !recover {
                enqueue(whiteboard_id, user_id).await?;
                return Ok(LeaseOutcome::Queued(queue_position(whiteboard_id, user_id).await?));
            }
        }

        if recover {
            return grant_lease(whiteboard_id, user_id, lease.generation, now, false).await;
        }

        enqueue(whiteboard_id, user_id).await?;
        loop {
            let next = db::query!(
                "SELECT id, user_id FROM whiteboard_lease_queue WHERE whiteboard_id = {whiteboard_id} ORDER BY id LIMIT 1 FOR UPDATE"
            )
            .select_one()
            .await?;
            let Some(next) = next else {
                return Ok(LeaseOutcome::Unavailable);
            };
            let queue_id: i64 = next.try_get("id")?;
            let next_user_id: i64 = next.try_get("user_id")?;
            let present = is_present(whiteboard_id, next_user_id).await?;
            if !present {
                db::query!("DELETE FROM whiteboard_lease_queue WHERE id = {queue_id}")
                    .delete()
                    .await?;
                continue;
            }

            db::query!("DELETE FROM whiteboard_lease_queue WHERE id = {queue_id}")
                .delete()
                .await?;
            let grant = grant_lease(whiteboard_id, next_user_id, lease.generation, now, false).await?;
            if next_user_id == user_id {
                return Ok(grant);
            }
            return Ok(LeaseOutcome::Queued(queue_position(whiteboard_id, user_id).await?));
        }
    })
    .await
}

async fn grant_lease(
    whiteboard_id: i64,
    user_id: i64,
    current_generation: i64,
    now: i64,
    replayed: bool,
) -> laravel::Result<LeaseOutcome> {
    let token = hex::encode(rand::rng().random::<[u8; 32]>());
    let token_hash = sha256(&token);
    let token_ciphertext = crypt::encrypt_string(&token)?;
    let generation = current_generation + 1;
    let expires_at = now + LEASE_SECONDS;
    db::query!(
        "UPDATE whiteboard_leases SET user_id = {user_id}, token_hash = {token_hash}, token_ciphertext = {token_ciphertext}, generation = {generation}, expires_at = {expires_at} WHERE whiteboard_id = {whiteboard_id}"
    )
    .update()
    .await?;

    Ok(LeaseOutcome::Granted {
        token,
        generation,
        expires_at,
        replayed,
    })
}

async fn enqueue(whiteboard_id: i64, user_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT IGNORE INTO whiteboard_lease_queue (whiteboard_id, user_id, created_at, updated_at) VALUES ({whiteboard_id}, {user_id}, {now}, {now})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn queue_position(whiteboard_id: i64, user_id: i64) -> laravel::Result<Option<i64>> {
    let row = db::query!(
        "SELECT id FROM whiteboard_lease_queue WHERE whiteboard_id = {whiteboard_id} AND user_id = {user_id}"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let queue_id: i64 = row.try_get("id")?;
    let count: i64 = db::query!(
        "SELECT COUNT(*) FROM whiteboard_lease_queue WHERE whiteboard_id = {whiteboard_id} AND id <= {queue_id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    Ok(Some(count))
}

fn lease_response(outcome: LeaseOutcome) -> Response {
    match outcome {
        LeaseOutcome::Granted {
            token,
            generation,
            expires_at,
            replayed,
        } => (
            if replayed { StatusCode::OK } else { StatusCode::CREATED },
            Json(json!({
                "data": {
                    "state": "granted",
                    "token": token,
                    "generation": generation,
                    "expires_at": expires_at,
                    "replayed": replayed,
                }
            })),
        )
            .into_response()
            .with_header("cache-control", "no-store"),
        LeaseOutcome::Queued(position) => (
            StatusCode::ACCEPTED,
            Json(json!({ "data": { "queued": true, "position": position } })),
        )
            .into_response()
            .with_header("cache-control", "no-store"),
        LeaseOutcome::Closed => api_error(StatusCode::GONE, "La sesión está cerrada."),
        LeaseOutcome::NotPresent => api_error(
            StatusCode::CONFLICT,
            "Debes estar en la sesión para solicitar el turno.",
        ),
        LeaseOutcome::Forbidden => api_error(StatusCode::FORBIDDEN, "Solo el instructor puede recuperar el turno."),
        LeaseOutcome::NotFound => api_error(StatusCode::NOT_FOUND, "Pizarrón no disponible."),
        LeaseOutcome::Unavailable => api_error(StatusCode::CONFLICT, "Turno no disponible."),
    }
}

async fn board_context(whiteboard_id: i64, user_id: i64) -> laravel::Result<Option<BoardContext>> {
    let row = db::query!(
        "SELECT cs.id AS session_id, cs.classroom_id, cs.status, cs.active_slot, cm.role \
         FROM whiteboards wb \
         JOIN classroom_sessions cs ON cs.id = wb.classroom_session_id \
         JOIN classroom_memberships cm ON cm.classroom_id = cs.classroom_id AND cm.user_id = {user_id} \
         WHERE wb.id = {whiteboard_id}"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    Ok(Some(BoardContext {
        session_id: row.try_get("session_id")?,
        status: row.try_get("status")?,
        active_slot: row.try_get("active_slot")?,
        role: row.try_get("role")?,
    }))
}

fn is_open(context: &BoardContext) -> bool {
    context.status == "open" && context.active_slot == Some(1)
}

async fn is_present(whiteboard_id: i64, user_id: i64) -> laravel::Result<bool> {
    let row = db::query!(
        "SELECT sp.id FROM session_participations sp \
         JOIN whiteboards wb ON wb.classroom_session_id = sp.classroom_session_id \
         WHERE wb.id = {whiteboard_id} AND sp.user_id = {user_id} AND sp.left_at IS NULL"
    )
    .select_one()
    .await?;
    Ok(row.is_some())
}

fn now_epoch() -> i64 {
    laravel::now().timestamp().as_second()
}

fn sha256(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

fn valid_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].iter().all(|index| bytes[*index] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit())
}

fn api_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}
