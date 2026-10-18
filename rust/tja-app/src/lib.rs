//! tja-app: session orchestration + platform bridge (Android JNI cdylib).

pub mod difficulty_session;
#[cfg(any(target_os = "android", test))]
mod input_delivery;
#[cfg(any(target_os = "android",test))]
mod android_pixels;
pub mod menu_audio;
mod play_options;
pub mod select_session;
pub mod session;
#[cfg(any(target_os="android",test))]
mod drum_audio;
mod skin_audio;

pub use difficulty_session::DifficultySession;
pub use select_session::SelectSession;
pub use session::{CreateError, Session};

#[cfg(target_os = "android")]
mod jni_bridge;
