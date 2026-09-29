//! tja-app: session orchestration + platform bridge (Android JNI cdylib).

pub mod difficulty_session;
pub mod select_session;
pub mod session;

pub use difficulty_session::DifficultySession;
pub use select_session::SelectSession;
pub use session::{CreateError, Session};

#[cfg(target_os = "android")]
mod jni_bridge;
