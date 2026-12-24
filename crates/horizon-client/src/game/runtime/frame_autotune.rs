//! What the settings' automatic modes decide from each rendered frame: GPU Culling's Auto
//! (`autotune`) and Dynamic Resolution (`dynamic_resolution`). `SlowdownWatch` only watches: it
//! logs a frame rate that fell far at unchanged settings.

use horizon_client::autotune::GpuCullingAuto;
use horizon_client::dynamic_resolution::{DynamicResolution, Pace};
use horizon_client::gfx::Renderer;
use horizon_client::graphics::{GpuCullingMode, Graphics};
use horizon_client::perf_overlay::FrameGraph;
use std::collections::VecDeque;

/// One rendered frame of `r`, its CPU and whole time in milliseconds. `settled`: the player is
/// in a world that has loaded, the only frames either mode counts (a chunk load's slow frames
/// would read as a slow scene).
pub(super) fn observe(
    g: &Graphics,
    settled: bool,
    (culling, dynamic): (&mut GpuCullingAuto, &mut DynamicResolution),
    graph: &mut FrameGraph,
    r: &mut Renderer,
    (cpu_ms, frame_ms): (f32, f32),
) {
    // The performance overlay names the scale while it moves on its own.
    graph.dynamic_scale = g
        .dynamic_resolution
        .then(|| dynamic.scale(g.resolution_scale));
    if !settled {
        return;
    }
    let gpu_ms = r.gpu_times.last().copied();
    // GPU Culling's Auto, only where it can be switched.
    if g.gpu_culling == GpuCullingMode::Auto
        && horizon_client::graphics::gpu_culling_offer()
            .reason()
            .is_none()
        && let Some(on) = culling.observe(cpu_ms, gpu_ms, frame_ms)
    {
        log::info!(
            "Horizon: GPU Culling Auto turns it {} ({})",
            if on { "on" } else { "off" },
            culling.state()
        );
        if r.set_gpu_culling(on).is_err() {
            culling.reset();
        }
    }
    // Dynamic Resolution: gentle while a shader pack runs (its history starts over at each
    // change), quick for Horizon's own renderer.
    if g.dynamic_resolution {
        let pace = if r.shader_pack_kind().is_some() {
            Pace::Gentle
        } else {
            Pace::Quick
        };
        if let Some(scale) =
            dynamic.observe(gpu_ms, frame_ms, g.resolution_scale, g.target_fps, pace)
        {
            // Debug only: it changes as often as the scene does, which would flood the log.
            log::debug!("Horizon: Dynamic Resolution sets the world to {scale}%");
            apply_world_post(r, g, scale);
        }
    }
}

/// The world's resolution scale in percent: Dynamic Resolution's where it is on, else the
/// setting's.
pub(super) fn world_scale(g: &Graphics, dynamic: &DynamicResolution) -> u32 {
    if g.dynamic_resolution {
        dynamic.scale(g.resolution_scale)
    } else {
        g.resolution_scale
    }
}

/// The world's post-processing settings, at the resolution scale `scale` (percent).
pub(super) fn apply_world_post(r: &mut Renderer, g: &Graphics, scale: u32) {
    r.set_world_post(
        scale as f32 / 100.0,
        g.fxaa,
        g.taa,
        g.upscaling.ratio(),
        g.upscaling_sharpness as f32 / 100.0,
    );
}

/// The frame time one verdict covers, in milliseconds.
const WINDOW_MS: f32 = 10_000.0;
/// Verdicts kept: ten minutes.
const HISTORY: usize = 60;
/// Verdicts in a row that must be slow, so a short look at a heavy scene doesn't count.
const SLOW_WINDOWS: usize = 3;
/// Verdicts needed before those to know what is usual.
const USUAL_WINDOWS: usize = 6;
/// How many times the usual time is a slowdown.
const TIMES_SLOWER: f32 = 5.0;
/// Below this many milliseconds a frame is still playable, however fast it was before.
const SLOW_MS: f32 = 33.0;
/// How long the passes are timed before the line is written, in milliseconds.
const TIMING_MS: f32 = 5_000.0;

/// What must stay the same for two times to compare: the settings, the render distance, the
/// dimension, the image's size and the shader pack's load (`Renderer::pack_loads`).
type Setup = (Graphics, i32, &'static str, [u32; 2], u32, bool);

/// Notices, once per run, that the game got far slower than it was in the last ten minutes with
/// nothing changed, and logs what a bug report needs: such a slowdown is gone after a restart, and
/// players rarely have the F3 screen or a capture of it.
#[derive(Default)]
pub(super) struct SlowdownWatch {
    setup: Option<Setup>,
    /// The CPU, GPU and waiting times since the last verdict, and the frame time they cover.
    window: [Vec<f32>; 3],
    window_ms: f32,
    /// Each verdict's medians, oldest first.
    history: VecDeque<[f32; 3]>,
    /// The slowdown found, and for how long the passes are timed yet.
    found: Option<(Slowdown, f32)>,
    done: bool,
}

/// The usual and the present medians of a frame's CPU, GPU and waiting time, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slowdown {
    usual: [f32; 3],
    now: [f32; 3],
}

impl SlowdownWatch {
    /// Whether the renderer should time its passes, for the line.
    pub(super) fn times_passes(&self) -> bool {
        self.found.is_some()
    }

    /// Another world is another baseline.
    pub(super) fn leave_world(&mut self) {
        *self = Self {
            done: self.done,
            ..Self::default()
        };
    }

    /// One presented frame of `r`: its CPU and whole time in milliseconds, or `None` for one that
    /// doesn't count (a screen open, a window in the background, an idle player).
    pub(super) fn frame(
        &mut self,
        (g, render_distance, dimension, vsync): (&Graphics, i32, &'static str, bool),
        r: &Renderer,
        times: Option<(f32, f32)>,
    ) {
        if self.done {
            return;
        }
        let Some((cpu_ms, frame_ms)) = times else {
            self.interrupt();
            return;
        };
        let size = [r.config.width, r.config.height];
        let pack = r.pack_loads();
        let same = self.setup.as_ref().is_some_and(|s| {
            s.0 == *g
                && (s.1, s.2, s.3, s.4, s.5) == (render_distance, dimension, size, pack, vsync)
        });
        if !same {
            *self = Self {
                setup: Some((g.clone(), render_distance, dimension, size, pack, vsync)),
                ..Self::default()
            };
        }
        let wait_ms = r.last_wait.as_secs_f32() * 1000.0;
        let times = [Some(cpu_ms), r.gpu_times.last().copied(), Some(wait_ms)];
        if let Some(slowdown) = self.observe(times, frame_ms) {
            log::warn!("Horizon: {}", slowdown_line(slowdown, r));
        }
    }

    /// The game is not being played now: passes being timed for the line stop costing time. The
    /// next verdict starts them again if it is still slow then.
    fn interrupt(&mut self) {
        if self.found.take().is_some() {
            self.window.iter_mut().for_each(Vec::clear);
        }
    }

    /// One frame's CPU, GPU (where it was read) and waiting time; a slowdown once its passes were
    /// timed.
    fn observe(&mut self, times: [Option<f32>; 3], frame_ms: f32) -> Option<Slowdown> {
        if self.done {
            return None;
        }
        for (window, time) in self.window.iter_mut().zip(times) {
            window.extend(time);
        }
        if let Some((slowdown, left_ms)) = &mut self.found {
            *left_ms -= frame_ms;
            if *left_ms > 0.0 {
                return None;
            }
            // A burst can straddle the three windows and end before capture starts.
            // Keep the one report for a capture that actually measured the slowdown.
            let captured = self.window.each_mut().map(|w| median(w));
            if !(0..3)
                .any(|i| slowdown.is_slow(i, slowdown.now[i]) && slowdown.is_slow(i, captured[i]))
            {
                self.interrupt();
                return None;
            }
            let slowdown = *slowdown;
            *self = Self {
                done: true,
                ..Self::default()
            };
            return Some(slowdown);
        }
        self.window_ms += frame_ms;
        if self.window_ms < WINDOW_MS {
            return None;
        }
        self.window_ms = 0.0;
        self.history.push_back(self.window.each_mut().map(|w| {
            let middle = median(w);
            w.clear();
            middle
        }));
        if self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.found = self.slowdown().map(|s| (s, TIMING_MS));
        None
    }

    /// The last verdicts against the ones before them, if any of the three times is far slower.
    fn slowdown(&self) -> Option<Slowdown> {
        let before = self.history.len().checked_sub(SLOW_WINDOWS)?;
        if before < USUAL_WINDOWS {
            return None;
        }
        let of = |range: std::ops::Range<usize>, i: usize| -> Vec<f32> {
            self.history.range(range).map(|m| m[i]).collect()
        };
        let usual = [0, 1, 2].map(|i| median(&mut of(0..before, i)));
        // The quickest of them: every one has to be slow.
        let now = [0, 1, 2].map(|i| {
            let recent = of(before..self.history.len(), i);
            recent.into_iter().fold(f32::INFINITY, f32::min)
        });
        // A usual time of 0 was never measured.
        let slowdown = Slowdown { usual, now };
        (0..3)
            .any(|i| slowdown.is_slow(i, now[i]))
            .then_some(slowdown)
    }
}

impl Slowdown {
    fn is_slow(&self, i: usize, ms: f32) -> bool {
        self.usual[i] > 0.0 && ms >= SLOW_MS && ms >= self.usual[i] * TIMES_SLOWER
    }
}

/// The middle value; 0 of none (a GPU whose times can't be read).
fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f32::total_cmp).1
}

/// The log's line: the times, then the slowest passes and what holds memory.
fn slowdown_line(Slowdown { usual, now }: Slowdown, r: &Renderer) -> String {
    let mb = |bytes: u64| bytes / (1024 * 1024);
    let mut passes = r.own_pass_times();
    passes.extend(r.shader_pass_times());
    passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let passes: Vec<_> = passes
        .iter()
        .take(12)
        .map(|(name, ms)| format!("{name} {ms:.2}"))
        .collect();
    let video = r.gpu_memory_by_label().map_or("unknown".to_owned(), |m| {
        let labels: Vec<_> = m
            .labels
            .iter()
            .take(6)
            .map(|(name, bytes)| format!("{name} {}", mb(*bytes)))
            .collect();
        format!(
            "{} of {} MB used ({})",
            mb(m.allocated),
            mb(m.reserved),
            labels.join(", ")
        )
    });
    let resident = horizon_threads::process_memory::resident_bytes()
        .map_or("unknown".to_owned(), |b| format!("{} MB", mb(b)));
    format!(
        "the game got much slower at the same settings. Milliseconds a frame, usual -> now: \
         CPU {:.1} -> {:.1}, GPU {:.1} -> {:.1}, waiting {:.1} -> {:.1}. Slowest GPU passes: {}. \
         Video memory: {video}. Process memory: {resident}",
        usual[0],
        now[0],
        usual[1],
        now[1],
        usual[2],
        now[2],
        if passes.is_empty() {
            "not timed".to_owned()
        } else {
            passes.join(", ")
        },
    )
}

#[cfg(test)]
mod tests {
    use super::SlowdownWatch;

    /// `seconds` of frames whose GPU time is `gpu_ms`; how many slowdowns were reported.
    fn play(watch: &mut SlowdownWatch, seconds: u32, gpu_ms: f32) -> usize {
        let frame_ms = gpu_ms.max(4.0);
        let frames = (seconds as f32 * 1000.0 / frame_ms).ceil() as usize;
        (0..frames)
            .filter(|_| {
                watch
                    .observe([Some(2.0), Some(gpu_ms), Some(0.1)], frame_ms)
                    .is_some()
            })
            .count()
    }

    #[test]
    fn recovery_before_capture_preserves_the_report_for_a_later_slowdown() {
        let mut watch = SlowdownWatch::default();
        assert_eq!(play(&mut watch, 60, 3.0), 0);
        for (frames, gpu) in [(49, 3.0), (202, 60.0), (99, 3.0)] {
            for _ in 0..frames {
                assert_eq!(watch.observe([None, Some(gpu), None], 100.0), None);
            }
        }
        assert!(!watch.times_passes());
        assert_eq!(play(&mut watch, 60, 60.0), 1);
    }

    #[test]
    fn a_lasting_slowdown_is_reported_once_and_a_short_one_never() {
        let mut watch = SlowdownWatch::default();
        assert_eq!(play(&mut watch, 300, 3.0), 0);
        // A short look at something heavy.
        assert_eq!(play(&mut watch, 15, 60.0), 0);
        assert_eq!(play(&mut watch, 60, 3.0), 0);
        // Seven times slower, but still a good frame rate.
        assert_eq!(play(&mut watch, 60, 21.0), 0);
        assert_eq!(play(&mut watch, 60, 3.0), 0);
        assert!(!watch.times_passes());
        // It stays slow: its passes are timed, but not while the game is paused.
        while !watch.times_passes() {
            assert_eq!(play(&mut watch, 1, 60.0), 0);
        }
        watch.interrupt();
        assert!(!watch.times_passes());
        // Back in the game it is still slow: timed again, then reported.
        assert_eq!(play(&mut watch, 60, 60.0), 1);
        assert!(!watch.times_passes());
        assert_eq!(play(&mut watch, 300, 3.0), 0);
        assert_eq!(play(&mut watch, 60, 60.0), 0);
    }
}
