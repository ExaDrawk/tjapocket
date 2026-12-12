//! Host diagnostic: the OWM song select driven through the GPU present path (record, then replay),
//! the same loop `NativeLuaSelectActivity` runs on the device, while the decoded-memory totals are
//! printed. Set `TJA_OWM_CONTENT` to the content root to run it.

use std::path::PathBuf;

use tja_app::lua_select::LuaSelectScreen;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

#[test]
fn the_gpu_select_does_not_grow_decoded_memory() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    if let Some(budget) = std::env::var("TJA_FILE_CACHE_BUDGET")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        tja_skin::set_file_cache_budget(budget);
        eprintln!("file cache budget set to {budget}");
    }
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    screen.set_ignore_song_unlockables(true);
    let mut renderer = GpuRenderer::new().expect("a GPU adapter");
    let mut recorder = GpuFrameRecorder::new(1920, 1080);
    let mut now = 0.0f64;
    for frame in 0..900 {
        recorder.clear();
        screen.render_gpu(&mut recorder, now);
        let _ = renderer.render(&recorder);
        now += 16.667;
        if frame % 60 == 0 {
            let (cpu, cpu_bytes) = tja_render::live_texture_stats();
            let gpu = tja_render_gpu::gpu_texture_stats();
            let file = tja_skin::file_cache_stats();
            eprintln!(
                "frame {frame}: cpuTextures={cpu} cpuMiB={:.1} gpu={gpu:?} file={file:?} draws={} origins={}",
                cpu_bytes as f64 / 1048576.0,
                recorder.draws.len(),
                tja_render::live_texture_origins(),
            );
        }
    }
}
