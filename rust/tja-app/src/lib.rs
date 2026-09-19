//! tja-app: session orchestration + platform bridge (Android JNI cdylib).

pub mod session;

pub use session::{CreateError, Session};

#[cfg(target_os = "android")]
mod jni_bridge;
