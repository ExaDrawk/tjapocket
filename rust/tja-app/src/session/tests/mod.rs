use super::*;

mod dan;
mod judge;
mod options;
mod playback;
mod render;
mod results;

const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n";

fn bgm() -> DecodedAudio {
    DecodedAudio {
        samples: vec![0.1; 48000 * 2 * 5],
        channels: 2,
        sample_rate: 48000,
    }
}
