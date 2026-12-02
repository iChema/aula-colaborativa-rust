use laravel::http::middleware::LimitBody;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::api::{auth, classrooms, sessions, whiteboards};
use crate::routes::channels;

pub fn routes(route: &mut Router) {
    route.prefix("/v1").group(|route| {
        route
            .post("/token", auth::store_token)
            .middleware(Throttle::per_minute(5).bucket("api-token-login"));
        route.group(register_protected);
    });
}

pub fn web_auth_routes(route: &mut Router) {
    route.get("/sanctum/csrf-cookie", auth::csrf_cookie);
    route
        .post("/login", auth::web_login)
        .middleware(Throttle::per_minute(5).bucket("web-login"));
    route.post("/logout", auth::web_logout);
}

fn register_protected(route: &mut Router) {
    route.get("/me", auth::me);
    route.delete("/token", auth::destroy_token);
    route.get("/classrooms", classrooms::index);
    route.get("/classrooms/{classroom}/sessions", classrooms::sessions);
    route.post("/classrooms/{classroom}/sessions", sessions::open);
    route.get("/sessions/{session}", sessions::show);
    route.post("/sessions/{session}/participants/me", sessions::join);
    route.delete("/sessions/{session}/participants/me", sessions::leave);
    route.patch("/sessions/{session}/close", sessions::close);
    route.get("/whiteboards/{whiteboard}/lease", whiteboards::lease_status);
    route.post("/whiteboards/{whiteboard}/lease", whiteboards::lease_acquire);
    route.post("/whiteboards/{whiteboard}/lease/recover", whiteboards::lease_recover);
    route.put("/whiteboards/{whiteboard}/lease", whiteboards::lease_renew);
    route.delete("/whiteboards/{whiteboard}/lease", whiteboards::lease_release);
    route
        .post("/whiteboards/{whiteboard}/strokes", whiteboards::store_stroke)
        .middleware(LimitBody::bytes(65_536));
    route.get("/whiteboards/{whiteboard}/changes", whiteboards::changes);
    route.post("/whiteboards/{whiteboard}/clear", whiteboards::clear);
    route
        .post("/broadcasting/auth", channels::api_handler())
        .scope_bindings();
}
