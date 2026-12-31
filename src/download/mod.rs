pub mod http;
pub mod video;

/// How a running download ended. The engine applies this to the item unless it was removed.
#[derive(Debug, Clone)]
pub enum RunOutcome {
    Done,
    Paused,
    Failed(String),
}
