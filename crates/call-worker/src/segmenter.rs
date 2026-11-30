//! The person mask for the background effects (ADR-0068): blur and pictures
//! need to know which pixels show the person.
//!
//! The segmenter is tract running the MediaPipe Selfie Segmenter (landscape)
//! in ONNX form. The model is embedded in the worker binary, so the worker
//! opens no file for it (`third_party/mediapipe-selfie-segmenter/README.md`
//! has its source, SHA-256 and licence). [`Segmenter`] is the interface: the
//! session and `effects.rs` know nothing of tract. No LiveKit and no OS types.
//!
//! One mask takes four steps, all on the capture thread:
//!
//! 1. scale the I420 picture to the model input, 256x144, and convert it to
//!    RGB in the range 0 to 1, planar (NCHW) as the model wants;
//! 2. run the optimised plan;
//! 3. check the answer: one finite value for each input pixel;
//! 4. write it into the [`Mask`] as 0 to 255.
//!
//! Any failure gives `false` and the caller drops the picture, so no picture
//! goes out without its effect. The scratch tensor is made once for each
//! segmenter and reused. tract itself still allocates inside a run (the
//! activations and the output); that is the library's and was not removed.

use std::sync::{Arc, OnceLock};

use std::collections::HashMap;

use tract_onnx::prelude::{Framework, InferenceModelExt, TDim, TValue, Tensor, tvec};
use tract_onnx::tract_core::internal::{SimpleState, TypedFact, TypedOp, TypedSimplePlan};

use crate::effects::{Mask, Planes};

/// Makes one person mask for one camera picture.
pub trait Segmenter: Send {
    /// Writes the mask of `picture` into `out`: 0 is background, 255 is the
    /// person, at any size that [`Mask::resize`] allows. `false` when it
    /// cannot: the caller then drops the picture, so no picture goes out
    /// without its effect.
    fn mask(&mut self, picture: &Planes<'_>, out: &mut Mask) -> bool;
}

/// Whether this worker can make person masks: whether the embedded model
/// loaded. It decides what the worker reports in `Devices` and which effects
/// it accepts, so when the model does not load, blur and the pictures are
/// refused and a camera that needs them stays off (`EffectUnavailable`). The
/// first call parses and optimises the model, which takes tens of
/// milliseconds; each worker mode calls [`prepare`] before its event loop,
/// so no call on the loop does that work.
pub fn available() -> bool {
    shared_plan().is_some()
}

/// Loads the model on a blocking thread and gives [`available`]. A worker
/// mode that may use the camera awaits it before its event loop, so later
/// calls of [`available`] and [`open`] only read the loaded plan.
pub async fn prepare() -> bool {
    tokio::task::spawn_blocking(available)
        .await
        .unwrap_or(false)
}

/// A segmenter for one camera feed, or `None` when the model does not load.
/// The model is parsed and optimised once for the process. Each segmenter
/// then has its own state and scratch tensor; after [`prepare`] this is
/// all that a call does.
pub fn open() -> Option<Box<dyn Segmenter>> {
    let plan = shared_plan()?;
    TractSegmenter::new(plan).map(|segmenter| Box::new(segmenter) as Box<dyn Segmenter>)
}

/// The embedded model: MediaPipe Selfie Segmenter (landscape), float32.
const MODEL: &[u8] = include_bytes!("../../../third_party/mediapipe-selfie-segmenter/model.onnx");

/// The model input: `pixel_values`, `[1, 3, 144, 256]`, float32, RGB planar,
/// 0 to 1.
const INPUT_WIDTH: usize = 256;
const INPUT_HEIGHT: usize = 144;
const INPUT_PIXELS: usize = INPUT_WIDTH * INPUT_HEIGHT;

type Plan = TypedSimplePlan;
type State = SimpleState<TypedFact, Box<dyn TypedOp>>;

/// The optimised plan, made once. `None` when the model did not load, or
/// when no feed state and input can be made from it: making them depends
/// only on the plan, so one try here means [`open`] gives a segmenter
/// whenever [`available`] is true.
fn shared_plan() -> Option<&'static Arc<Plan>> {
    static PLAN: OnceLock<Option<Arc<Plan>>> = OnceLock::new();
    PLAN.get_or_init(|| {
        load_plan()
            .ok()
            .filter(|plan| TractSegmenter::new(plan).is_some())
    })
    .as_ref()
}

/// Parses the embedded model with a fixed input shape and optimises it. The
/// input shape is fixed, so tract plans every buffer now, not on a picture.
fn load_plan() -> Result<Arc<Plan>, tract_onnx::prelude::TractError> {
    let model = tract_onnx::onnx().model_for_read(&mut &MODEL[..])?;
    // The file names its batch size `batch_size` and fixes the rest of the
    // input. Setting that symbol to 1 gives every tensor a fixed shape.
    let batch = model.symbols.sym("batch_size");
    let model = model
        .into_typed()?
        .set_symbols(&HashMap::from([(batch, TDim::Val(1))]))?
        .into_optimized()?;
    TypedSimplePlan::new(model)
}

struct TractSegmenter {
    state: State,
    /// The input tensor. A run shares it only while it goes; `Arc::get_mut`
    /// then gives it back for the next picture.
    input: Arc<Tensor>,
    scaler: Scaler,
}

impl TractSegmenter {
    fn new(plan: &Arc<Plan>) -> Option<Self> {
        Some(Self {
            state: plan.spawn().ok()?,
            input: Arc::new(new_input()?),
            scaler: Scaler::default(),
        })
    }
}

fn new_input() -> Option<Tensor> {
    Tensor::zero::<f32>(&[1, 3, INPUT_HEIGHT, INPUT_WIDTH]).ok()
}

/// Two source samples and the weight of the second one.
#[derive(Clone, Copy, Default)]
struct Tap {
    first: usize,
    second: usize,
    weight: f32,
}

impl Tap {
    /// The taps for output position `at` of `out` positions over `source`
    /// samples: the sample centres line up, and the edges repeat.
    fn new(at: usize, out: usize, source: usize) -> Self {
        let position =
            ((at as f32 + 0.5) * source as f32 / out as f32 - 0.5).clamp(0.0, (source - 1) as f32);
        let first = position as usize;
        Self {
            first,
            second: (first + 1).min(source - 1),
            weight: position - first as f32,
        }
    }
}

/// Scales an I420 picture to the model input and converts it to RGB. It
/// keeps the column taps for the last picture width.
struct Scaler {
    luma_columns: [Tap; INPUT_WIDTH],
    chroma_columns: [Tap; INPUT_WIDTH],
    /// The luma width that the tables are for.
    columns_for: usize,
}

impl Default for Scaler {
    fn default() -> Self {
        Self {
            luma_columns: [Tap::default(); INPUT_WIDTH],
            chroma_columns: [Tap::default(); INPUT_WIDTH],
            columns_for: 0,
        }
    }
}

impl Scaler {
    /// Fills `target`, three planes one after the other (red, green, blue),
    /// with `picture` scaled to 256x144 (the aspect ratio is not kept: the
    /// camera picture is 16:9 or close, and `effects.rs` scales the mask
    /// back). `false` when `target` has the wrong length or a row is missing
    /// (never after `Planes::new`).
    fn fill(&mut self, picture: &Planes<'_>, target: &mut [f32]) -> bool {
        let (luma, u, v) = (picture.luma(), picture.u(), picture.v());
        if target.len() != INPUT_PIXELS * 3 {
            return false;
        }
        if self.columns_for != picture.size().0 {
            for (at, tap) in self.luma_columns.iter_mut().enumerate() {
                *tap = Tap::new(at, INPUT_WIDTH, luma.width());
            }
            for (at, tap) in self.chroma_columns.iter_mut().enumerate() {
                *tap = Tap::new(at, INPUT_WIDTH, u.width());
            }
            self.columns_for = picture.size().0;
        }
        let (red, rest) = target.split_at_mut(INPUT_PIXELS);
        let (green, blue) = rest.split_at_mut(INPUT_PIXELS);
        for row in 0..INPUT_HEIGHT {
            let luma_row = Tap::new(row, INPUT_HEIGHT, luma.height());
            let chroma_row = Tap::new(row, INPUT_HEIGHT, u.height());
            let (Some(y0), Some(y1), Some(u0), Some(u1), Some(v0), Some(v1)) = (
                luma.row(luma_row.first),
                luma.row(luma_row.second),
                u.row(chroma_row.first),
                u.row(chroma_row.second),
                v.row(chroma_row.first),
                v.row(chroma_row.second),
            ) else {
                return false;
            };
            let start = row * INPUT_WIDTH;
            for column in 0..INPUT_WIDTH {
                let (lc, cc) = (self.luma_columns[column], self.chroma_columns[column]);
                let y = bilinear(y0, y1, lc, luma_row.weight);
                let cb = bilinear(u0, u1, cc, chroma_row.weight);
                let cr = bilinear(v0, v1, cc, chroma_row.weight);
                let [r, g, b] = to_rgb(y, cb, cr);
                red[start + column] = r;
                green[start + column] = g;
                blue[start + column] = b;
            }
        }
        true
    }
}

/// One sample from two rows: bilinear between the rows and the columns. The
/// taps are in range because `Planes::new` checked the rows and the tables
/// are made for this width.
fn bilinear(upper: &[u8], lower: &[u8], column: Tap, row_weight: f32) -> f32 {
    let at = |row: &[u8]| {
        let (a, b) = (f32::from(row[column.first]), f32::from(row[column.second]));
        a + (b - a) * column.weight
    };
    let top = at(upper);
    top + (at(lower) - top) * row_weight
}

/// BT.601 limited range, the inverse of the conversion in `effects.rs`,
/// scaled to 0 to 1.
fn to_rgb(y: f32, cb: f32, cr: f32) -> [f32; 3] {
    let y = 1.164 * (y - 16.0);
    let (cb, cr) = (cb - 128.0, cr - 128.0);
    [y + 1.596 * cr, y - 0.392 * cb - 0.813 * cr, y + 2.017 * cb]
        .map(|value| (value / 255.0).clamp(0.0, 1.0))
}

impl Segmenter for TractSegmenter {
    fn mask(&mut self, picture: &Planes<'_>, out: &mut Mask) -> bool {
        // The previous run gave its handle back, so this is the only one. If
        // not, make a new tensor: slower, and still right.
        if Arc::get_mut(&mut self.input).is_none() {
            let Some(fresh) = new_input() else {
                return false;
            };
            self.input = Arc::new(fresh);
        }
        let Some(tensor) = Arc::get_mut(&mut self.input) else {
            return false;
        };
        let Ok(mut view) = tensor.try_as_plain_ram_mut() else {
            return false;
        };
        let Ok(target) = view.as_slice_mut::<f32>() else {
            return false;
        };
        if !self.scaler.fill(picture, target) {
            return false;
        }
        let Ok(outputs) = self
            .state
            .run(tvec![TValue::from_const(self.input.clone())])
        else {
            return false;
        };
        write_mask(&outputs, out)
    }
}

/// Checks the model's answer and writes it into `out` as 0 to 255. `false`
/// for any other shape or a value that is not a number.
fn write_mask(outputs: &[TValue], out: &mut Mask) -> bool {
    let [alphas] = outputs else {
        return false;
    };
    if alphas.shape() != [1, 1, INPUT_HEIGHT, INPUT_WIDTH] {
        return false;
    }
    let Ok(view) = alphas.try_as_plain_ram() else {
        return false;
    };
    let Ok(alphas) = view.as_slice::<f32>() else {
        return false;
    };
    if alphas.len() != INPUT_PIXELS
        || alphas.iter().any(|alpha| !alpha.is_finite())
        || !out.resize(INPUT_WIDTH as u32, INPUT_HEIGHT as u32)
    {
        return false;
    }
    let data = out.data_mut();
    if data.len() != INPUT_PIXELS {
        return false;
    }
    for (byte, alpha) in data.iter_mut().zip(alphas) {
        *byte = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    true
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use sha2::{Digest, Sha256};

    use persephone_call_protocol::{Background, BlurStrength, ColourFilter, VideoEffect};

    use super::*;
    use crate::effects::Effects;

    /// The SHA-256 of `third_party/mediapipe-selfie-segmenter/model.onnx`,
    /// from the README there.
    const MODEL_SHA256: &str = "7a0adcfdb1715d3b0ff0f61486d8a181c33f4a208343a5abfccbc6540e872d24";

    /// An owned I420 picture with padding at the end of each row.
    struct Picture {
        width: u32,
        height: u32,
        y: Vec<u8>,
        u: Vec<u8>,
        v: Vec<u8>,
    }

    impl Picture {
        const PAD: u32 = 5;

        /// Luma from `luma(x, y)`, chroma `u` and `v`. Padding bytes are 0,
        /// which no sample test below could mistake for picture data.
        fn new(width: u32, height: u32, luma: impl Fn(usize, usize) -> u8, u: u8, v: u8) -> Self {
            let stride = (width + Self::PAD) as usize;
            let mut y = vec![0; stride * height as usize];
            for row in 0..height as usize {
                for x in 0..width as usize {
                    y[row * stride + x] = luma(x, row);
                }
            }
            let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
            let chroma_stride = (cw + Self::PAD) as usize;
            let plane = |value: u8| {
                let mut data = vec![0; chroma_stride * ch as usize];
                for row in 0..ch as usize {
                    data[row * chroma_stride..row * chroma_stride + cw as usize].fill(value);
                }
                data
            };
            let (u, v) = (plane(u), plane(v));
            Self {
                width,
                height,
                y,
                u,
                v,
            }
        }

        fn grey(width: u32, height: u32, luma: u8) -> Self {
            Self::new(width, height, |_, _| luma, 128, 128)
        }

        fn planes(&mut self) -> Planes<'_> {
            let stride = self.width + Self::PAD;
            let chroma_stride = self.width.div_ceil(2) + Self::PAD;
            Planes::new(
                self.width,
                self.height,
                &mut self.y,
                stride,
                &mut self.u,
                chroma_stride,
                &mut self.v,
                chroma_stride,
            )
            .expect("a valid picture")
        }
    }

    fn rgb_of(picture: &mut Picture) -> Vec<f32> {
        let mut target = vec![-1.0; INPUT_PIXELS * 3];
        assert!(Scaler::default().fill(&picture.planes(), &mut target));
        target
    }

    /// GIVEN the model file in `third_party`
    /// WHEN its bytes are hashed
    /// THEN the hash is the one the README records.
    #[test]
    fn given_the_embedded_model_when_hashed_then_it_matches_the_readme() {
        let hash = Sha256::digest(MODEL);
        let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, MODEL_SHA256);
        assert_eq!(MODEL.len(), 462_338);
    }

    /// GIVEN this build
    /// WHEN the segmenter is asked for
    /// THEN it is available and opens, so the report agrees with `open`.
    #[test]
    fn given_this_build_when_asked_then_a_segmenter_opens() {
        assert!(available());
        assert_eq!(open().is_some(), available());
    }

    /// GIVEN a worker mode before its event loop
    /// WHEN it prepares the segmenter on a blocking thread
    /// THEN the model is loaded, and what `prepare` gives is what
    /// `available` and `open` give after it.
    #[test]
    fn given_a_worker_when_prepared_then_the_loaded_model_decides_availability() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let prepared = runtime.block_on(prepare());
        assert!(prepared, "the embedded model loads");
        assert_eq!(available(), prepared);
        assert_eq!(open().is_some(), prepared);
    }

    /// GIVEN black and white pictures in limited range
    /// WHEN they are scaled to the model input
    /// THEN every red, green and blue value is 0 or 1, planar, with no
    /// padding byte in it.
    #[test]
    fn given_black_and_white_when_scaled_then_the_input_is_zero_and_one() {
        let black = rgb_of(&mut Picture::grey(640, 360, 16));
        let white = rgb_of(&mut Picture::grey(640, 360, 235));
        assert!(black.iter().all(|value| *value == 0.0));
        assert!(white.iter().all(|value| (*value - 1.0).abs() < 0.002));
    }

    /// GIVEN a picture that is dark on the left half and bright on the right
    /// WHEN it is scaled, also from a size that is not 16:9 and is odd
    /// THEN the left of each row is dark and the right is bright in every
    /// colour plane.
    #[test]
    fn given_two_halves_when_scaled_then_the_halves_stay_in_place() {
        for (width, height) in [(640, 360), (480, 360), (321, 181), (2, 2)] {
            let half = width as usize / 2;
            let mut picture = Picture::new(
                width,
                height,
                |x, _| if x < half { 16 } else { 235 },
                128,
                128,
            );
            let input = rgb_of(&mut picture);
            for plane in input.chunks(INPUT_PIXELS) {
                for row in plane.chunks(INPUT_WIDTH) {
                    assert!(row[4] < 0.1, "{width}x{height}: left {}", row[4]);
                    assert!(row[INPUT_WIDTH - 5] > 0.9, "{width}x{height}: right");
                }
            }
        }
    }

    /// GIVEN a picture with red chroma
    /// WHEN it is scaled
    /// THEN red is above green and blue.
    #[test]
    fn given_red_chroma_when_scaled_then_red_leads() {
        let input = rgb_of(&mut Picture::new(640, 360, |_, _| 81, 90, 240));
        let at = |plane: usize| input[plane * INPUT_PIXELS + 1000];
        assert!(at(0) > 0.9 && at(1) < 0.2 && at(2) < 0.2, "{}", at(0));
    }

    /// GIVEN a picture of 640x360 with a bright band in the middle
    /// WHEN a mask is made twice
    /// THEN it is `true` both times, the mask is 256x144 in 0 to 255, and the
    /// input tensor goes back to the segmenter after each run, so no new one
    /// is made for the next picture.
    #[test]
    fn given_a_picture_when_masked_twice_then_the_scratch_tensor_is_kept() {
        let mut segmenter = TractSegmenter::new(shared_plan().expect("the model loads")).unwrap();
        let mut picture = Picture::new(
            640,
            360,
            |_, y| if (150..210).contains(&y) { 220 } else { 60 },
            128,
            128,
        );
        let mut mask = Mask::default();
        let first = Arc::as_ptr(&segmenter.input);
        for _ in 0..2 {
            assert!(segmenter.mask(&picture.planes(), &mut mask));
            assert_eq!(Arc::strong_count(&segmenter.input), 1);
            assert_eq!(Arc::as_ptr(&segmenter.input), first);
        }
        assert_eq!(mask.size(), (INPUT_WIDTH, INPUT_HEIGHT));
        assert_eq!(mask.data_mut().len(), INPUT_PIXELS);
    }

    /// GIVEN pictures of other sizes, even and odd, down to 2x2
    /// WHEN masks are made
    /// THEN each one works and gives the same mask size.
    #[test]
    fn given_other_sizes_when_masked_then_each_gives_a_mask() {
        let mut segmenter = open().expect("the model loads");
        let mut mask = Mask::default();
        for (width, height) in [(640, 360), (320, 240), (333, 187), (2, 2), (640, 2)] {
            let mut picture = Picture::grey(width, height, 120);
            assert!(
                segmenter.mask(&picture.planes(), &mut mask),
                "{width}x{height}"
            );
            assert_eq!(mask.size(), (INPUT_WIDTH, INPUT_HEIGHT));
        }
    }

    /// GIVEN answers that are not a 144x256 mask of numbers
    /// WHEN they are checked
    /// THEN each is refused, and a good one is written as 0 to 255.
    #[test]
    fn given_bad_answers_when_checked_then_none_gives_a_mask() {
        let value = |shape: &[usize], fill: f32| {
            vec![TValue::from(
                Tensor::from_shape(shape, &vec![fill; shape.iter().product()]).unwrap(),
            )]
        };
        let mut mask = Mask::default();
        let shape = [1, 1, INPUT_HEIGHT, INPUT_WIDTH];
        assert!(!write_mask(&value(&[1, 1, 144, 255], 0.5), &mut mask));
        assert!(!write_mask(&value(&[1, 144, 256], 0.5), &mut mask));
        assert!(!write_mask(&value(&shape, f32::NAN), &mut mask));
        assert!(!write_mask(&value(&shape, f32::INFINITY), &mut mask));
        assert!(!write_mask(&[], &mut mask));
        let two = [value(&shape, 0.5), value(&shape, 0.5)].concat();
        assert!(!write_mask(&two, &mut mask));
        assert!(write_mask(&value(&shape, 1.5), &mut mask));
        assert!(mask.data_mut().iter().all(|byte| *byte == 255));
        assert!(write_mask(&value(&shape, 0.0), &mut mask));
        assert!(mask.data_mut().iter().all(|byte| *byte == 0));
        assert!(write_mask(&value(&shape, 0.5), &mut mask));
        assert!(mask.data_mut().iter().all(|byte| *byte == 128));
    }

    /// Measurement for ADR-0068: the model load time and the time for one
    /// mask at 640x360. Run it in release, on the machine to measure:
    /// `cargo test --release -p persephone-call-worker -- --ignored --nocapture measure_mask_time`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_mask_time() {
        const PICTURES: usize = 600;
        let started = Instant::now();
        let plan = load_plan().expect("the model loads");
        let load = started.elapsed();
        let mut segmenter = TractSegmenter::new(&plan).unwrap();
        let mut mask = Mask::default();
        let mut effects = Effects::new();
        let blur = VideoEffect {
            background: Background::Blur(BlurStrength::new(50).unwrap()),
            filter: ColourFilter::Warm,
        };
        let mut times = Vec::with_capacity(PICTURES);
        let mut composite = Vec::with_capacity(PICTURES);
        let mut first = None;
        for n in 0..PICTURES {
            // A moving gradient, so no picture repeats.
            let mut picture = Picture::new(
                640,
                360,
                |x, y| (16 + (x + y * 2 + n * 7) % 220) as u8,
                (96 + n % 64) as u8,
                (96 + n % 50) as u8,
            );
            let mut planes = picture.planes();
            let started = Instant::now();
            assert!(segmenter.mask(&planes, &mut mask));
            let time = started.elapsed();
            first.get_or_insert(time);
            times.push(time);
            // Blur 50 percent and a colour filter, as `CameraEffects` would.
            let started = Instant::now();
            effects.apply(blur, &mut planes, Some(&mask)).unwrap();
            composite.push(started.elapsed());
        }
        let first = first.unwrap();
        let rest = &mut times[1..];
        rest.sort();
        let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
        let mean = rest.iter().map(|time| ms(*time)).sum::<f64>() / rest.len() as f64;
        let p95 = ms(rest[rest.len() * 95 / 100]);
        composite.remove(0);
        composite.sort();
        let composite_mean =
            composite.iter().map(|time| ms(*time)).sum::<f64>() / composite.len() as f64;
        let composite_p95 = ms(composite[composite.len() * 95 / 100]);
        let cpu = std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default();
        println!(
            "MEASURED blur 50 percent and a filter on the same pictures: mean {composite_mean:.2} ms, p95 {composite_p95:.2} ms"
        );
        println!(
            "MEASURED load {:.1} ms; first mask {:.1} ms; then {} masks: mean {mean:.2} ms, p50 {:.2} ms, p95 {p95:.2} ms, max {:.2} ms; profile {}; cpu {cpu}",
            ms(load),
            ms(first),
            rest.len(),
            ms(rest[rest.len() / 2]),
            ms(*rest.last().unwrap()),
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
        );
    }
}
