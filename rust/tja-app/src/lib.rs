//! tja-app: session orchestration + platform bridge (Android JNI cdylib).

#[cfg(any(target_os = "android", test))]
mod android_pixels;
mod chara_host;
pub mod cutscene;
mod debug_log;
pub mod difficulty_session;
#[cfg(any(target_os = "android", test))]
mod drum_audio;
mod gameplay_video;
#[cfg(any(target_os = "android", test))]
mod input_delivery;
pub mod lua_cutscene;
pub mod lua_dan;
mod lua_data;
pub mod lua_process;
pub mod lua_result;
pub mod lua_select;
pub mod lua_sound;
mod lua_stage;
pub mod menu_audio;
mod play_options;
pub mod select_session;
pub mod session;
mod skin_audio;

pub use difficulty_session::DifficultySession;
pub use select_session::SelectSession;
pub use session::{CreateError, Session};

#[cfg(target_os = "android")]
mod jni_bridge;
#[cfg(target_os = "android")]
mod jni_gameplay_gpu;
#[cfg(target_os = "android")]
mod jni_lua_cutscene;
#[cfg(target_os = "android")]
mod jni_lua_gpu;
#[cfg(target_os = "android")]
mod jni_lua_result;
#[cfg(target_os = "android")]
mod jni_lua_screens;
#[cfg(target_os = "android")]
mod lua_handles;
