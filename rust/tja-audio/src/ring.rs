//! Single-producer / single-consumer PCM frame ring (PLAN #12:
//! decode thread → ring → realtime callback). The callback side never
//! allocates, locks or logs; it only drains.
//!
//! # Safety contract for `UnsafeCell`
//! *なぜ必要か*: the realtime callback must drain through a shared `&self`
//! without locks or allocation; the buffer is the one piece of shared
//! mutable state between the mix thread and the audio callback.
//! *安全性条件*: the producer writes only the frame range it claimed from
//! the write cursor (`[w, w+count)` mod capacity), the consumer reads only
//! `[r, r+count)` below the acquire-load of the write cursor; the two
//! ranges stay disjoint because `used ≤ capacity` is enforced before any
//! copy. Each side is used from exactly one thread (SPSC).
//! *保証者*: `push` / `pop` are the only functions touching the cell; both
//! clamp `count` against the acquire-loaded opposite cursor before writing.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct SpscRing {
    buf: UnsafeCell<Box<[f32]>>,
    capacity_frames: usize,
    channels: usize,
    write: AtomicUsize,
    read: AtomicUsize,
}

// See the safety contract above: cursor monotonicity + disjoint ranges.
unsafe impl Sync for SpscRing {}

fn copy_ring(
    dst: &mut [f32],
    dst_frame: usize,
    src: &[f32],
    src_frame: usize,
    count: usize,
    channels: usize,
) {
    if count == 0 {
        return;
    }
    let len = count * channels;
    let dst_off = dst_frame * channels;
    let src_off = src_frame * channels;
    dst[dst_off..dst_off + len].copy_from_slice(&src[src_off..src_off + len]);
}

impl SpscRing {
    /// `capacity_frames` is per-channel; the buffer stores interleaved audio.
    pub fn new(channels: usize, capacity_frames: usize) -> SpscRing {
        assert!(channels >= 1);
        SpscRing {
            buf: UnsafeCell::new(vec![0.0; channels * capacity_frames].into_boxed_slice()),
            capacity_frames,
            channels,
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    pub fn available_frames(&self) -> usize {
        let w = self.write.load(Ordering::Acquire);
        let r = self.read.load(Ordering::Acquire);
        w.wrapping_sub(r) % (2 * self.capacity_frames)
    }

    pub fn free_frames(&self) -> usize {
        self.capacity_frames - self.available_frames()
    }

    /// Producer: push interleaved frames. Returns frames actually accepted.
    /// Runs on the decode/mix thread (never in the audio callback).
    pub fn push(&self, interleaved: &[f32]) -> usize {
        let frame_count = interleaved.len() / self.channels;
        let w = self.write.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        let used = w.wrapping_sub(r) % (2 * self.capacity_frames);
        let cap = frame_count.min(self.capacity_frames - used);
        let buf = unsafe { &mut *self.buf.get() };
        let start_frame = w % self.capacity_frames;
        let first = cap.min(self.capacity_frames - start_frame);
        copy_ring(buf, start_frame, interleaved, 0, first, self.channels);
        copy_ring(buf, 0, interleaved, first, cap - first, self.channels);
        let written = cap;
        if written > 0 {
            self.write.store(w.wrapping_add(written), Ordering::Release);
        }
        written
    }

    /// Consumer: drain up to `out.len()/channels` frames into `out`.
    /// Realtime-safe: no allocation, no lock, no syscall. Underrun leaves
    /// the remainder zeroed.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let frame_count = out.len() / self.channels;
        let r = self.read.load(Ordering::Relaxed);
        let w = self.write.load(Ordering::Acquire);
        let used = w.wrapping_sub(r) % (2 * self.capacity_frames);
        let cap = frame_count.min(used);
        let buf = unsafe { &*self.buf.get() };
        let start_frame = r % self.capacity_frames;
        let first = cap.min(self.capacity_frames - start_frame);
        copy_ring(out, 0, buf, start_frame, first, self.channels);
        copy_ring(out, first, buf, 0, cap - first, self.channels);
        for slot in out[(cap * self.channels)..].iter_mut() {
            *slot = 0.0;
        }
        if cap > 0 {
            self.read.store(r.wrapping_add(cap), Ordering::Release);
        }
        cap
    }

    /// Drop every buffered frame (seek / restart). Only valid when the
    /// producer is quiescent (called from the control path between fills).
    pub fn clear(&self) {
        self.read
            .store(self.write.load(Ordering::Acquire), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_pop_roundtrip_across_the_wrap() {
        let ring = SpscRing::new(2, 8);
        let input: Vec<f32> = (0..24).map(|i| i as f32).collect(); // 12 frames
        assert_eq!(ring.push(&input), 8); // capacity 8 frames
        let mut out = vec![0.0f32; 24];
        assert_eq!(ring.pop(&mut out), 8);
        assert_eq!(&out[..16], &input[..16]);

        // push the remaining 4 frames (wraps the ring), then read them back
        assert_eq!(ring.push(&input[16..]), 4);
        let mut out2 = vec![1.0f32; 24];
        assert_eq!(ring.pop(&mut out2), 4);
        assert_eq!(&out2[..8], &input[16..]);
        assert_eq!(ring.pop(&mut out2), 0); // underrun → zeros
        assert!(out2.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn overflow_pushes_only_what_fits() {
        let ring = SpscRing::new(1, 4);
        assert_eq!(ring.push(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]), 4);
        assert_eq!(ring.free_frames(), 0);
    }

    #[test]
    fn clear_drops_pending_audio() {
        let ring = SpscRing::new(1, 4);
        ring.push(&[1.0, 2.0, 3.0, 4.0]);
        ring.clear();
        assert_eq!(ring.available_frames(), 0);
    }
}
