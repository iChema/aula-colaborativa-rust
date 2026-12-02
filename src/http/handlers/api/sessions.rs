use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::NoContent;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::User;

enum OpenOutcome {
    Created(i64),
    AlreadyOpen,
    Forbidden,
    NotFound,
}

pub async fn open(
    Authenticated(user): Authenticated<User>,
    Params(classroom_id): Params<i64>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let outcome = db::transaction(async |_| {
        let classroom = db::query!(
            "SELECT id FROM classrooms WHERE id = {classroom_id} FOR UPDATE"
        )
        .select_one()
        .await?;

        if classroom.is_none() {
            return Ok(OpenOutcome::NotFound);
        }

        let membership = db::query!(
            "SELECT role FROM classroom_memberships WHERE classroom_id = {classroom_id} AND user_id = {user_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(membership) = membership else {
            return Ok(OpenOutcome::NotFound);
        };
        let role: String = membership.try_get("role")?;

        if role != "instructor" {
            return Ok(OpenOutcome::Forbidden);
        }

        let active = db::query!(
            "SELECT id FROM classroom_sessions WHERE classroom_id = {classroom_id} AND status = 'open' AND active_slot = 1 FOR UPDATE"
        )
        .select_one()
        .await?;

        if active.is_some() {
            return Ok(OpenOutcome::AlreadyOpen);
        }

        let now = laravel::now().timestamp();
        let session_id = db::query!(
            "INSERT INTO classroom_sessions (classroom_id, status, active_slot, opened_at, closed_at, created_at, updated_at) VALUES ({classroom_id}, 'open', 1, {now}, NULL, {now}, {now})"
        )
        .insert_returning_id()
        .await?
        .unwrap_or_default();
        db::query!(
            "INSERT INTO whiteboards (classroom_session_id, version, created_at, updated_at) VALUES ({session_id}, 0, {now}, {now})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO session_participations (classroom_session_id, user_id, joined_at, left_at, created_at, updated_at) VALUES ({session_id}, {user_id}, {now}, NULL, {now}, {now})"
        )
        .insert()
        .await?;

        Ok(OpenOutcome::Created(session_id))
    })
    .await?;

    match outcome {
        OpenOutcome::Created(session_id) => {
            let data = session_payload(session_id, true).await?;
            Ok((StatusCode::CREATED, Json(json!({ "data": data })))
                .into_response()
                .with_header("cache-control", "no-store"))
        }
        OpenOutcome::AlreadyOpen => Ok((
            StatusCode::CONFLICT,
            Json(json!({ "message": "La sala ya tiene una sesión abierta." })),
        )
            .into_response()),
        OpenOutcome::Forbidden => Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Solo el instructor puede abrir la sesión." })),
        )
            .into_response()),
        OpenOutcome::NotFound => {
            Ok((StatusCode::NOT_FOUND, Json(json!({ "message": "Sala no disponible." }))).into_response())
        }
    }
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let membership = db::query!(
        "SELECT cs.id FROM classroom_sessions cs \
         JOIN classroom_memberships cm ON cm.classroom_id = cs.classroom_id \
         WHERE cs.id = {session_id} AND cm.user_id = {user_id}"
    )
    .select_one()
    .await?;

    if membership.is_none() {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({ "message": "Sesión no disponible." })),
        )
            .into_response());
    }

    let data = session_payload(session_id, true).await?;
    Ok(Json(json!({ "data": data }))
        .into_response()
        .with_header("cache-control", "no-store"))
}

pub async fn join(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let outcome = db::transaction(async |_| {
        let session = db::query!(
            "SELECT classroom_id, status, active_slot FROM classroom_sessions WHERE id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(session) = session else {
            return Ok("not_found");
        };
        let classroom_id: i64 = session.try_get("classroom_id")?;
        let status: String = session.try_get("status")?;
        let active_slot: Option<i64> = session.try_get("active_slot")?;

        let membership = db::query!(
            "SELECT id FROM classroom_memberships WHERE classroom_id = {classroom_id} AND user_id = {user_id} FOR UPDATE"
        )
        .select_one()
        .await?;

        if membership.is_none() {
            return Ok("not_found");
        }
        if status != "open" || active_slot != Some(1) {
            return Ok("closed");
        }

        let now = laravel::now().timestamp();
        db::query!(
            "INSERT INTO session_participations (classroom_session_id, user_id, joined_at, left_at, created_at, updated_at) \
             VALUES ({session_id}, {user_id}, {now}, NULL, {now}, {now}) \
             ON DUPLICATE KEY UPDATE joined_at = VALUES(joined_at), left_at = NULL, updated_at = VALUES(updated_at)"
        )
        .insert()
        .await?;

        Ok("joined")
    })
    .await?;

    match outcome {
        "joined" => {
            let participation = db::query!(
                "SELECT id, classroom_session_id, user_id, joined_at, left_at, created_at, updated_at \
                 FROM session_participations WHERE classroom_session_id = {session_id} AND user_id = {user_id}"
            )
            .select_one()
            .await?
            .or_abort(404)?;
            let id: i64 = participation.try_get("id")?;
            let classroom_session_id: i64 = participation.try_get("classroom_session_id")?;
            let joined_at: Option<laravel::time::Timestamp> = participation.try_get("joined_at")?;
            let left_at: Option<laravel::time::Timestamp> = participation.try_get("left_at")?;
            let created_at: Option<laravel::time::Timestamp> = participation.try_get("created_at")?;
            let updated_at: Option<laravel::time::Timestamp> = participation.try_get("updated_at")?;
            Ok((
                StatusCode::OK,
                Json(json!({
                    "data": {
                        "id": id,
                        "classroom_session_id": classroom_session_id,
                        "user_id": user_id,
                        "joined_at": joined_at,
                        "left_at": left_at,
                        "created_at": created_at,
                        "updated_at": updated_at,
                    }
                })),
            )
                .into_response()
                .with_header("cache-control", "no-store"))
        }
        "closed" => Ok((StatusCode::GONE, Json(json!({ "message": "La sesión está cerrada." }))).into_response()),
        _ => Ok((
            StatusCode::NOT_FOUND,
            Json(json!({ "message": "Sesión no disponible." })),
        )
            .into_response()),
    }
}

pub async fn leave(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
) -> laravel::Result<NoContent> {
    let user_id = user.id;
    db::transaction(async |_| {
        let session = db::query!(
            "SELECT classroom_id FROM classroom_sessions WHERE id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .or_abort(404)?;
        let classroom_id: i64 = session.try_get("classroom_id")?;
        let membership = db::query!(
            "SELECT id FROM classroom_memberships WHERE classroom_id = {classroom_id} AND user_id = {user_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        if membership.is_none() {
            laravel::abort!(404);
        }

        let now = laravel::now().timestamp();
        db::query!(
            "UPDATE session_participations SET left_at = {now}, updated_at = {now} \
             WHERE classroom_session_id = {session_id} AND user_id = {user_id} AND left_at IS NULL"
        )
        .update()
        .await?;
        db::query!(
            "DELETE FROM whiteboard_lease_queue WHERE user_id = {user_id} AND whiteboard_id IN \
             (SELECT id FROM whiteboards WHERE classroom_session_id = {session_id})"
        )
        .delete()
        .await?;
        db::query!(
            "UPDATE whiteboard_leases SET user_id = NULL, token_hash = NULL, token_ciphertext = NULL, generation = generation + 1, expires_at = {now} \
             WHERE user_id = {user_id} AND whiteboard_id IN (SELECT id FROM whiteboards WHERE classroom_session_id = {session_id})"
        )
        .update()
        .await?;

        Ok(())
    })
    .await?;

    Ok(NoContent)
}

pub async fn close(
    Authenticated(user): Authenticated<User>,
    Params(session_id): Params<i64>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let outcome = db::transaction(async |_| {
        let session = db::query!(
            "SELECT classroom_id, status FROM classroom_sessions WHERE id = {session_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(session) = session else {
            return Ok("not_found");
        };
        let classroom_id: i64 = session.try_get("classroom_id")?;
        let status: String = session.try_get("status")?;

        let membership = db::query!(
            "SELECT role FROM classroom_memberships WHERE classroom_id = {classroom_id} AND user_id = {user_id} FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(membership) = membership else {
            return Ok("not_found");
        };
        let role: String = membership.try_get("role")?;
        if role != "instructor" {
            return Ok("forbidden");
        }
        if status == "closed" {
            return Ok("closed");
        }

        let now = laravel::now().timestamp();
        db::query!(
            "UPDATE classroom_sessions SET status = 'closed', active_slot = NULL, closed_at = {now}, updated_at = {now} WHERE id = {session_id}"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE session_participations SET left_at = {now}, updated_at = {now} WHERE classroom_session_id = {session_id} AND left_at IS NULL"
        )
        .update()
        .await?;
        db::query!(
            "DELETE FROM whiteboard_lease_queue WHERE whiteboard_id IN (SELECT id FROM whiteboards WHERE classroom_session_id = {session_id})"
        )
        .delete()
        .await?;
        db::query!(
            "UPDATE whiteboard_leases SET user_id = NULL, token_hash = NULL, token_ciphertext = NULL, generation = generation + 1, expires_at = {now} \
             WHERE whiteboard_id IN (SELECT id FROM whiteboards WHERE classroom_session_id = {session_id})"
        )
        .update()
        .await?;

        Ok("closed")
    })
    .await?;

    match outcome {
        "closed" => {
            let data = session_payload(session_id, false).await?;
            Ok(Json(json!({ "data": data }))
                .into_response()
                .with_header("cache-control", "no-store"))
        }
        "forbidden" => Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Solo el instructor puede cerrar la sesión." })),
        )
            .into_response()),
        _ => Ok((
            StatusCode::NOT_FOUND,
            Json(json!({ "message": "Sesión no disponible." })),
        )
            .into_response()),
    }
}

async fn session_payload(session_id: i64, include_participants: bool) -> laravel::Result<Value> {
    let session = db::query!(
        "SELECT id, classroom_id, status, opened_at, closed_at FROM classroom_sessions WHERE id = {session_id}"
    )
    .select_one()
    .await?
    .or_abort(404)?;
    let id: i64 = session.try_get("id")?;
    let classroom_id: i64 = session.try_get("classroom_id")?;
    let status: String = session.try_get("status")?;
    let opened_at: Option<laravel::time::Timestamp> = session.try_get("opened_at")?;
    let closed_at: Option<laravel::time::Timestamp> = session.try_get("closed_at")?;
    let board = db::query!("SELECT id FROM whiteboards WHERE classroom_session_id = {session_id}")
        .select_one()
        .await?;
    let whiteboard_id: Option<i64> = match board {
        Some(row) => Some(row.try_get("id")?),
        None => None,
    };

    let mut data = json!({
        "id": id,
        "classroom_id": classroom_id,
        "status": status,
        "opened_at": opened_at,
        "closed_at": closed_at,
        "whiteboard_id": whiteboard_id,
    });

    if include_participants && status == "open" {
        let rows = db::query!(
            "SELECT u.id, u.name, cm.role, sp.joined_at FROM session_participations sp \
             JOIN users u ON u.id = sp.user_id \
             JOIN classroom_memberships cm ON cm.classroom_id = {classroom_id} AND cm.user_id = sp.user_id \
             WHERE sp.classroom_session_id = {session_id} AND sp.left_at IS NULL ORDER BY u.name"
        )
        .select()
        .await?;
        let mut participants = Vec::with_capacity(rows.len());
        for row in rows {
            let id: i64 = row.try_get("id")?;
            let name: String = row.try_get("name")?;
            let role: String = row.try_get("role")?;
            let joined_at: Option<laravel::time::Timestamp> = row.try_get("joined_at")?;
            participants.push(json!({ "id": id, "name": name, "role": role, "joined_at": joined_at }));
        }
        data["participants"] = json!(participants);
    }

    Ok(data)
}
