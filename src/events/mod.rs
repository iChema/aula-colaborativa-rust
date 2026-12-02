use laravel::event::Event;
use serde_json::Value;

#[derive(Event)]
pub struct ExampleEvent {
    pub id: u64,
}
#[derive(Event)]
#[event(broadcast(private = "board.{board_id}", name = "board.stroke.committed"))]
pub struct WhiteboardStrokeCommitted {
    pub board_id: i64,
    pub version: i64,
    pub client_stroke_id: String,
    pub points: Value,
}

#[derive(Event)]
#[event(broadcast(private = "board.{board_id}", name = "board.cleared"))]
pub struct WhiteboardCleared {
    pub board_id: i64,
    pub version: i64,
}
