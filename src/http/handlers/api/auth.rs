use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::http::{NoContent, Response};
use laravel::prelude::*;
use rand::Rng;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct LoginInput {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required)]
    pub password: Password,
}

pub async fn csrf_cookie() -> NoContent {
    NoContent
}

pub async fn web_login(auth: Auth<User>, Valid(input): Valid<LoginInput>) -> laravel::Result<Response> {
    let Some(user) = auth.validate(&input.email, &input.password).await? else {
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "Credenciales inválidas." })),
        )
            .into_response()
            .with_header("cache-control", "no-store"));
    };

    auth.login(&user).await?;

    Ok(NoContent.with_header("cache-control", "no-store"))
}

pub async fn web_logout(auth: Auth<User>) -> laravel::Result<Response> {
    auth.logout().await?;

    Ok(Json(json!({ "message": "Sesión cerrada." }))
        .into_response()
        .with_header("cache-control", "no-store"))
}

pub async fn store_token(Valid(input): Valid<LoginInput>) -> laravel::Result<Response> {
    let user = User::first_where(User::email.eq(input.email.clone())).await?;
    let dummy_hash = PasswordHash::from("$2y$12$eT9goIl.GAnEb5fddANjv.myVFixS25umG0KAfzwy3pP38Moo3iF.");
    let valid = if let Some(user) = &user {
        hash::check(&input.password, &user.password).await
    } else {
        hash::check(&input.password, &dummy_hash).await
    };

    let Some(user) = user.filter(|_| valid) else {
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "Credenciales inválidas." })),
        )
            .into_response()
            .with_header("cache-control", "no-store"));
    };

    let token = hex::encode(rand::rng().random::<[u8; 20]>());
    let token_hash = hex::encode(Sha256::digest(token.as_bytes()));
    let tokenable_type = r"App\Models\User";
    let abilities = json!(["*"]).to_string();
    let now = laravel::now().timestamp();
    let expires_at = now.plus(24.hours());
    let user_id = user.id;

    let Some(token_id) = db::query!(
        "INSERT INTO personal_access_tokens (tokenable_type, tokenable_id, name, token, abilities, expires_at, created_at, updated_at) \
         VALUES ({tokenable_type}, {user_id}, 'mobile', {token_hash}, {abilities}, {expires_at}, {now}, {now})"
    )
    .insert_returning_id()
    .await?
    else {
        return Ok((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "message": "No se pudo crear el token." })),
        )
            .into_response());
    };

    Ok((
        StatusCode::OK,
        Json(json!({
            "token": format!("{token_id}|{token}"),
            "expires_at": expires_at,
            "user": { "id": user.id, "name": user.name, "email": user.email },
        })),
    )
        .into_response()
        .with_header("cache-control", "no-store"))
}

pub async fn me(Authenticated(user): Authenticated<User>) -> Json<Value> {
    Json(json!({ "data": { "id": user.id, "name": user.name, "email": user.email } }))
}

pub async fn destroy_token(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    if let Some((token_id, token)) = request.bearer_token().and_then(|token| token.split_once('|')) {
        if let Ok(token_id) = token_id.parse::<i64>() {
            let token_hash = hex::encode(Sha256::digest(token.as_bytes()));
            let user_id = user.id;
            db::query!("DELETE FROM personal_access_tokens WHERE id = {token_id} AND tokenable_id = {user_id} AND token = {token_hash}")
                .delete()
                .await?;
        }
    }

    Ok(Json(json!({ "message": "Sesión cerrada." })).into_response())
}
