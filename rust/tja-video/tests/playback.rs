//! The narrow window: on a host without a decoder an open is refused and the caller keeps running.

use tja_video::{Player, VideoError};

#[cfg(not(all(target_os = "android", feature = "media")))]
#[test]
fn without_the_decoder_an_open_is_refused_and_the_caller_keeps_running() {
    // No decoder on this target: any path answers Unsupported, the file is not touched.
    let Err(error) = Player::open(std::path::Path::new("clip.mp4")) else {
        panic!("opening must be refused without the decoder")
    };
    assert!(matches!(error, VideoError::Unsupported(_)), "{error}");
}
