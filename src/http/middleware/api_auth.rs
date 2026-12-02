use laravel::auth::Authenticate;
use laravel::http::middleware::PreventRequestForgery;
use laravel::http::{Next, Request, Response, middleware};

use crate::http::guards::ApiTokens;

#[middleware]
pub async fn authenticate_api_user(request: Request, next: Next) -> laravel::Result<Response> {
    if request.path() == "/api/v1/token" {
        return Ok(next.run(request).await);
    }

    if request.bearer_token().is_some() {
        Authenticate::via::<ApiTokens>().handle(request, next).await
    } else {
        Authenticate.handle(request, next).await
    }
}

#[middleware]
pub async fn protect_api_csrf(request: Request, next: Next) -> laravel::Result<Response> {
    if request.bearer_token().is_some() {
        return Ok(next.run(request).await);
    }

    PreventRequestForgery::new()
        .except(["api/v1/token"])
        .handle(request, next)
        .await
}
