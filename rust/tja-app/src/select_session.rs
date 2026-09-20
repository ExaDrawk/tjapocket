//! Song select session: the OpenTaiko song-select scene driven by the Rust
//! skin loader. The shell only forwards navigation input and blits frames.

use tja_skin::{genre_index, SelectSkin, SongBar};

pub struct SelectSession {
    skin: SelectSkin,
    songs: Vec<SongBar>,
    paths: Vec<String>,
    cursor: usize,
}

impl SelectSession {
    /// `entries` are (title, TJA genre, level, course index, course label, chart path).
    pub fn new(
        skin_dir: &std::path::Path,
        entries: Vec<(String, String, i32, i32, String, String)>,
    ) -> SelectSession {
        let skin = SelectSkin::load(skin_dir).unwrap_or_else(|e| {
            eprintln!("tja-skin select: {e}");
            SelectSkin::empty()
        });
        let songs = entries
            .iter()
            .map(|(title, genre, level, course_index, course, _)| SongBar {
                title: title.clone(),
                genre: genre_index(genre),
                level: *level,
                course_index: *course_index,
                course: course.clone(),
            })
            .collect();
        let paths = entries.into_iter().map(|(_, _, _, _, _, path)| path).collect();
        SelectSession { skin, songs, paths, cursor: 0 }
    }

    pub fn move_cursor(&mut self, delta: i32) {
        if self.songs.is_empty() {
            return;
        }
        let len = self.songs.len() as i32;
        let next = self.cursor as i32 + delta;
        let next = ((next % len) + len) % len;
        self.cursor = next as usize;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Chart path of the selected song.
    pub fn decide(&self) -> Option<String> {
        self.paths.get(self.cursor).cloned()
    }

    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize, now_ms: f64) {
        // Aspect-fit the 1920x1080 skin space into the buffer.
        let gs = (width as f32 / 1920.0).min(height as f32 / 1080.0);
        let mut frame = tja_render::Frame::new(pixels, width, height);
        frame.fill(0xFF10_10_10);
        self.skin.draw(&mut frame, gs, &self.songs, self.cursor, now_ms);
    }
}
