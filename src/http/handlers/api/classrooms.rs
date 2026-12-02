use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::User;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let user_id = user.id;
    let rows = db::query!(
        "SELECT c.id, c.name, m.role, s.id AS active_session_id, s.opened_at AS session_opened_at \
         FROM classrooms c \
         JOIN classroom_memberships m ON m.classroom_id = c.id \
         LEFT JOIN classroom_sessions s ON s.classroom_id = c.id AND s.status = 'open' AND s.active_slot = 1 \
         WHERE m.user_id = {user_id} ORDER BY c.name"
    )
    .select()
    .await?;

    let mut classrooms = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let role: String = row.try_get("role")?;
        let active_session_id: Option<i64> = row.try_get("active_session_id")?;
        let session_opened_at: Option<laravel::time::Timestamp> = row.try_get("session_opened_at")?;
        classrooms.push(json!({
            "id": id,
            "name": name,
            "role": role,
            "active_session_id": active_session_id,
            "session_opened_at": session_opened_at,
        }));
    }

    Ok(Json(json!({ "data": classrooms })))
}

pub async fn sessions(
    Authenticated(user): Authenticated<User>,
    Params(classroom_id): Params<i64>,
) -> laravel::Result<Response> {
    let user_id = user.id;
    let membership =
        db::query!("SELECT id FROM classroom_memberships WHERE classroom_id = {classroom_id} AND user_id = {user_id}")
            .select_one()
            .await?;

    if membership.is_none() {
        return Ok((StatusCode::NOT_FOUND, Json(json!({ "message": "Sala no disponible." }))).into_response());
    }

    let rows = db::query!(
        "SELECT s.id, s.classroom_id, s.status, s.opened_at, \
         (SELECT COUNT(*) FROM session_participations p WHERE p.classroom_session_id = s.id AND p.left_at IS NULL) AS participant_count \
         FROM classroom_sessions s WHERE s.classroom_id = {classroom_id} AND s.status = 'open' AND s.active_slot = 1"
    )
    .select()
    .await?;

    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let classroom_id: i64 = row.try_get("classroom_id")?;
        let status: String = row.try_get("status")?;
        let opened_at: Option<laravel::time::Timestamp> = row.try_get("opened_at")?;
        let participant_count: i64 = row.try_get("participant_count")?;
        sessions.push(json!({
            "id": id,
            "classroom_id": classroom_id,
            "status": status,
            "opened_at": opened_at,
            "participant_count": participant_count,
        }));
    }

    Ok(Json(json!({ "data": sessions })).into_response())
}
