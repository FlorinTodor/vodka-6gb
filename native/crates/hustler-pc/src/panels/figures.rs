// VODKA Continued, 2026-12-28. Show F9 with the normal renderer's own panel (larp-overlay), and name this renderer on it.
// VODKA Continued, 2026-12-27. Label the effective VRAM budget on F9.
//! How the game runs, in a corner of the picture: the panel is the one the normal renderer shows (`larp-overlay`), with this renderer's numbers.
use larp_overlay::perf::{Cpu, FrameGeneration, FrameWarp, Full, Lows, Pipelines};
use larp_overlay::{Limiter, PerfView, Picture, Size, Vram};

/// The numbers. Whatever is not known has no line.
#[derive(Clone, Default, Debug)]
pub(super) struct Figures {
    /// How long a frame took on average in the last second (milliseconds, as all of them here).
    pub(super) frame: Option<f32>,
    /// So many frames the screen gets for one of the engine's, where some are generated between them, and by whom.
    pub(super) shown: Option<(f32, &'static str)>,
    /// ... on average the slowest hundredth of the frames of the last minute, the slowest thousandth, and the longest.
    pub(super) slow: Option<[f32; 3]>,
    /// The frames of the graph, one after the other.
    pub(super) last: Vec<f32>,
    /// The size that is drawn and the size it becomes, while something upscales.
    pub(super) sizes: Option<([u32; 2], [u32; 2])>,
    /// How busy the graphics card is (percent), and its memory: what the game has of it, and what it may have.
    pub(super) card: Option<f32>,
    pub(super) card_memory: Option<[u64; 2]>,
    /// The PC's memory the card uses as well: what the game has of it, and what it may have.
    pub(super) shared: Option<[u64; 2]>,
    /// How busy the processor is: with the game, with everything. And the game's busiest thread, of one processor.
    pub(super) processor: Option<[f32; 2]>,
    pub(super) thread: Option<f32>,
    /// Ordinary memory: what the game has of it, and what the PC has.
    pub(super) memory: Option<[u64; 2]>,
    /// Pipelines made, and those that are to be made.
    pub(super) pipelines: (u64, u64),
    pub(super) warp: Option<(String, bool)>,
}

/// The graph is of the last twelve seconds, and of no more frames than this. (Both as in the normal renderer.)
const GRAPH_MS: f32 = 12_000.0;
const GRAPH_MOST: usize = 3072;
/// Fewer frames than this say nothing of a slowest hundredth.
const LOWS_FROM: usize = 100;
/// Shared memory below this is ordinary traffic between the PC and its card.
const SHARED_FROM: u64 = 1 << 29;

/// The last frames that take so long together, and how many they are.
fn within(times: &[f32], ms: f32) -> &[f32] {
    let mut sum = 0.0;
    let frames = times.iter().rev().take_while(|&&t| {
        let more = sum < ms;
        sum += t;
        more
    });
    &times[times.len() - frames.count()..]
}

impl Figures {
    /// What the times of the last minute's frames say, the oldest first.
    pub(super) fn of_frames(times: &[f32]) -> Figures {
        let mean = |of: &[f32]| of.iter().sum::<f32>() / of.len() as f32;
        let recent = within(times, 1000.0);
        let graph = within(times, GRAPH_MS);
        let mut sorted = times.to_vec();
        sorted.sort_unstable_by(|a, b| b.total_cmp(a));
        let slowest = |part: usize| mean(&sorted[..sorted.len().div_ceil(part)]);
        Figures {
            frame: (!recent.is_empty()).then(|| mean(recent)),
            slow: (sorted.len() >= LOWS_FROM).then(|| [slowest(100), slowest(1000), sorted[0]]),
            last: graph[graph.len().saturating_sub(GRAPH_MOST)..].to_vec(),
            ..Figures::default()
        }
    }

    /// The panel: all of it, or only how fast the game runs.
    pub(super) fn view(self, all: bool, limiter: Option<Limiter>) -> PerfView {
        let fps = self.frame.filter(|&ms| ms > 0.0).map(|ms| 1000.0 / ms);
        let generated = |(ratio, by): (f32, &str)| {
            (ratio >= 1.05).then_some(FrameGeneration { backend: by.into(), ratio: ratio.min(9.9), fps: (fps? * ratio).min(9999.0) })
        };
        PerfView {
            version: version().into(),
            renderer: Some("Native"),
            fps,
            frame_ms: self.frame,
            frames_ms: self.last,
            frame_generation: self.shown.and_then(generated),
            render: self.sizes,
            lows: self.slow.map(|[one_percent_ms, tenth_percent_ms, longest_ms]| Lows { one_percent_ms, tenth_percent_ms, longest_ms }),
            limiter,
            full: all.then(|| {
                let [ram, ram_total] = self.memory.unwrap_or_default();
                Box::new(Full {
                    gpu_percent: self.card,
                    copied_mb: None,
                    cpu: self.processor.map(|[own, pc]| Cpu { own, pc, busiest_thread: self.thread }),
                    ram,
                    ram_total,
                    vram: self.card_memory.map(|[used, budget]| Vram { used, budget, ..Vram::default() }),
                    shared: self.shared.filter(|&[used, _]| used >= SHARED_FROM).map(|[used, budget]| (used, budget)),
                    frame_warp: self.warp.map(|(text, problem)| FrameWarp::Note { text, problem }),
                    pipelines: Pipelines { ready: self.pipelines.0, making: 0, queued: self.pipelines.1 },
                })
            }),
        }
    }
}

/// The version of Vodka Continued this belongs to.
fn version() -> &'static str {
    const PROGRAM: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps/larp/Cargo.toml"));
    PROGRAM.lines().find_map(|line| line.strip_prefix("version = \"")?.split('"').next()).unwrap_or_default()
}

/// Where the panel lies and how large it is, as in the normal renderer (`larp-gpu`, `overlay/fit.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub(super) at: [u32; 2],
    pub(super) size: [u32; 2],
    pub(super) scale: f32,
}

/// `top`: how much of the picture's upper end is taken. None where it cannot be read.
pub(super) fn fit(picture: [u32; 2], top: u32, size: Size, zoom: f32, position: u8) -> Option<Fit> {
    let [width, height] = [picture[0], picture[1].checked_sub(top)?];
    let unit = picture[1] as f32 / 720.0;
    let inset = (11.0 * unit).round() as u32;
    let scale = (0.64 * unit * zoom)
        .max(11.0 / 13.5)
        .min(width.checked_sub(2 * inset)? as f32 / size.width)
        .min(height.checked_sub(2 * inset)? as f32 / size.height);
    if !scale.is_finite() || scale < 0.5 {
        return None;
    }
    let [w, h] = [size.width, size.height].map(|n| (n * scale).round() as u32);
    let x = match position {
        1 | 3 => width - inset - w,
        4 | 5 => (width - w) / 2,
        _ => inset,
    };
    let y = if matches!(position, 2 | 3 | 5) { height - inset - h } else { inset };
    Some(Fit { at: [x, y + top], size: [w, h], scale })
}

/// A picture of the panel as [`super::Pane`] has its texels.
pub(super) fn texels(picture: &Picture) -> Vec<u32> {
    let texel = |(&[r, g, b], &a): (&[u8; 3], &u8)| u32::from_le_bytes([b, g, r, a]);
    picture.pixels.iter().zip(&picture.alpha).map(texel).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_second_and_the_slowest_frames_of_a_minute() {
        // A minute of sixty a second, of which three frames are late, then a second of a hundred.
        let mut times = vec![1000.0 / 60.0; 3600];
        (times[7], times[900], times[1800]) = (300.0, 60.0, 90.0);
        times.extend([10.0; 100]);
        let f = Figures::of_frames(&times);
        assert_eq!(f.frame, Some(10.0));
        let [hundredth, thousandth, longest] = f.slow.unwrap();
        // Thirty-seven of 3700, and four.
        let usual = 1000.0 / 60.0;
        assert!((hundredth - (450.0 + 34.0 * usual) / 37.0).abs() < 1e-2, "{hundredth}");
        assert!((thousandth - (450.0 + usual) / 4.0).abs() < 1e-2, "{thousandth}");
        // (Eleven seconds of sixty and one of a hundred.)
        assert!(longest == 300.0 && (759..=762).contains(&f.last.len()), "{longest} {}", f.last.len());
        // One frame longer than a second is the last second's; and before the first there is nothing.
        assert_eq!(Figures::of_frames(&[5.0, 2000.0]).frame, Some(2000.0));
        let none = Figures::of_frames(&[]);
        assert!(none.frame.is_none() && none.slow.is_none() && none.last.is_empty());
        assert_eq!(Figures::of_frames(&[0.1; 20_000]).last.len(), GRAPH_MOST);
    }

    #[test]
    fn it_is_the_normal_panel_and_says_native() {
        let mut f = Figures::of_frames(&[20.0; 100]);
        f.sizes = Some(([2560, 1440], [3840, 2160]));
        let small = f.clone().view(false, None);
        assert_eq!((small.renderer, small.fps, small.render), (Some("Native"), Some(50.0), f.sizes));
        assert!(small.full.is_none() && small.frame_generation.is_none() && small.lows.is_some());
        assert!(small.version.starts_with(|c: char| c.is_ascii_digit()) && small.version.contains('.'), "{}", small.version);
        f.shown = Some((3.0, "FSR"));
        f.card_memory = Some([11 << 30, 10 << 30]);
        f.processor = Some([41.6, 55.0]);
        f.thread = Some(88.0);
        f.memory = Some([13 << 30, 32 << 30]);
        f.shared = Some([1 << 28, 16 << 30]);
        f.pipelines = (4069, 12);
        let all = f.clone().view(true, None);
        let generated = all.frame_generation.as_ref().unwrap();
        assert_eq!((generated.backend.as_str(), generated.ratio, generated.fps), ("FSR", 3.0, 150.0));
        let full = all.full.as_ref().unwrap();
        assert_eq!((full.ram, full.ram_total, full.shared), (13 << 30, 32 << 30, None), "a little shared memory is no news");
        assert_eq!(full.cpu, Some(Cpu { own: 41.6, pc: 55.0, busiest_thread: Some(88.0) }));
        assert_eq!(full.pipelines, Pipelines { ready: 4069, making: 0, queued: 12 });
        assert!(all.size().height > small.size().height);
        // One frame for one is no generation, and without a frame there are no numbers.
        f.shown = Some((1.0, "FSR"));
        assert!(f.view(true, None).frame_generation.is_none());
        let none = Figures { shown: Some((2.0, "DLSS")), ..Figures::default() }.view(true, None);
        assert!(none.fps.is_none() && none.frame_generation.is_none());
    }

    #[test]
    fn it_lies_whole_in_the_picture_below_what_is_at_the_top() {
        let sizes = [Size::new(280.0, 192.0), Size::new(316.0, 700.0)];
        for picture in [[640, 480], [1280, 720], [1920, 1200], [2560, 1440], [3440, 1440], [3840, 2160]] {
            for (size, position, zoom, top) in sizes.iter().flat_map(|&s| (0..=5).flat_map(move |p| [0.5, 1.0, 2.5].into_iter().flat_map(move |z| [0, 90].map(|t| (s, p, z, t))))) {
                let Some(f) = fit(picture, top, size, zoom, position) else { continue };
                assert!(f.at[1] >= top && (0..2).all(|i| f.at[i] + f.size[i] <= picture[i]), "{picture:?} {f:?}");
            }
        }
        // At 1440p it is where the normal renderer has it.
        let f = fit([2560, 1440], 0, sizes[0], 1.0, 0).unwrap();
        assert_eq!((f.at, f.scale), ([22, 22], 1.28));
        assert_eq!(fit([2560, 1440], 0, sizes[0], 1.0, 1).unwrap().at, [2560 - 22 - 358, 22]);
        assert_eq!(fit([100, 40], 0, sizes[0], 1.0, 0), None);
        assert_eq!(fit([1280, 720], 721, sizes[0], 1.0, 0), None);
    }

    #[test]
    fn a_texel_has_blue_first_and_how_much_it_covers_last() {
        let picture = Picture { width: 2, height: 1, pixels: vec![[1, 2, 3], [0; 3]], alpha: vec![4, 0], corner: 0 };
        assert_eq!(texels(&picture), [0x0401_0203, 0]);
    }
}
