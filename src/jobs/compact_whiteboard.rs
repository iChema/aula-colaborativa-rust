use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct CompactWhiteboard {
    pub whiteboard_id: i64,
}

#[job(
    debounce_for = 15.seconds(),
    max_wait = 30.seconds(),
    tries = 5,
    backoff = [1.seconds(), 5.seconds(), 15.seconds(), 60.seconds()],
)]
impl CompactWhiteboard {
    fn debounce_id(&self) -> i64 {
        self.whiteboard_id
    }

    async fn handle(self) -> laravel::Result<()> {
        crate::http::handlers::api::whiteboards::compact_whiteboard(self.whiteboard_id).await
    }
}
