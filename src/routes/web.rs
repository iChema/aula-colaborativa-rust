use laravel::prelude::*;

use crate::http::handlers::welcome;
use crate::routes::api;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);
    api::web_auth_routes(route);

    route.fallback(async || laravel::abort(404));
}
