use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::db;
use laravel::prelude::*;
use sha2::{Digest, Sha256};

use crate::models::User;

#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };

        let Some((token_id, token)) = token.split_once('|') else {
            return Ok(None);
        };
        let Ok(token_id) = token_id.parse::<i64>() else {
            return Ok(None);
        };
        let token_hash = hex::encode(Sha256::digest(token.as_bytes()));
        let tokenable_type = r"App\Models\User";
        let now = laravel::now().timestamp();
        let row = db::query!(
            "SELECT tokenable_id FROM personal_access_tokens \
             WHERE id = {token_id} AND tokenable_type = {tokenable_type} AND token = {token_hash} \
             AND (expires_at IS NULL OR expires_at > {now})"
        )
        .select_one()
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let user_id: i64 = row.try_get("tokenable_id")?;
        User::find(user_id).await
    }
}
