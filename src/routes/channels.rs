use laravel::auth::Authenticated;
use laravel::broadcast::Channels;
use laravel::db;
use laravel::prelude::*;

use crate::models::User;

pub fn routes(channel: &mut Channels) {
    register_board_channel(channel);
}

pub fn api_handler() -> Channels {
    let mut channels = Channels::default();
    register_board_channel(&mut channels);
    channels
}

fn register_board_channel(channel: &mut Channels) {
    channel.private("board.{whiteboard}", authorize_board);
}

async fn authorize_board(
    Params(whiteboard_id): Params<i64>,
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<bool> {
    let user_id = user.id;
    let membership = db::query!(
        "SELECT wb.id FROM whiteboards wb \
         JOIN classroom_sessions cs ON cs.id = wb.classroom_session_id \
         JOIN classroom_memberships cm ON cm.classroom_id = cs.classroom_id \
         JOIN session_participations sp ON sp.classroom_session_id = cs.id \
         WHERE wb.id = {whiteboard_id} AND cm.user_id = {user_id} AND sp.user_id = {user_id} \
         AND sp.left_at IS NULL AND cs.status = 'open' AND cs.active_slot = 1"
    )
    .select_one()
    .await?;

    Ok(membership.is_some())
}
