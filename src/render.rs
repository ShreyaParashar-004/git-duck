//! A curved koi colored from its languages on a chosen body, with Classic shading and
//! transparent surroundings.
//!
//! The body and fins follow sampled curves, with shading that follows the body surface
//! and fin rays that follow each fin's direction. The head widens from a round nose
//! along a gentle slant, and short pixel whiskers angle forward from the snout.
//! Contribution totals set the size through [`crate::koi::calculate_growth_fraction`],
//! and growth slows as the fish matures. Young koi have a rounder head, larger eyes, a
//! slimmer body, and short rounded fins, and grow into the adult shape by
//! [`crate::koi::YOUNG_SHAPE_CONTRIBUTIONS`]. After [`crate::koi::ADULT_CONTRIBUTIONS`]
//! the body keeps lengthening, broadens slightly, and its fins and tail lengthen; the
//! maximum form keeps its anatomy at higher totals. Quiet days alone do not change the
//! base anatomy. The pose and framing account for the body and fins.
//!
//! Every growth level shares one native canvas the size of the [`crate::pond::PondSize`]:
//! by default the square [`FRAME_WIDTH_PIXELS`] by [`FRAME_HEIGHT_PIXELS`], which the
//! encoders in [`crate::output`] scale up exactly. Laps follow the [`crate::pond`]'s lap.
//! Anatomical proportions and where each of the coat's prints shows live here; pigments,
//! bodies, palettes, and what each print looks like in [`crate::coat`]; streak mark
//! strengths in [`crate::markings`]; poses in [`crate::motion`].

mod anatomy;
mod body;
mod curve;
mod duck;
mod eyes;
mod fins;
mod frame;
mod head;
mod mouth;
mod passes;
mod shading;
mod surface;
mod view;
mod whiskers;

use crate::behavior::Behavior;
use crate::coat::{KoiBody, KoiCoat};
use crate::koi::KoiDevelopment;
use crate::motion::{
    Course, STILL_POSE, SwimPose, calculate_stretched_swim_pose, calculate_swim_pose, frame_count,
    stretched_frame_count,
};
use crate::pond::{Lap, PondSize};

pub use duck::{DuckSwimLoop, render_duck_in};

use anatomy::{KoiAnatomy, calculate_anatomy};
use body::{build_spine, calculate_body_half_width};
use curve::measure_curve_bounds;
use fins::build_fins;
use frame::{Framing, render_pose};
use mouth::{calculate_mouth_position, calculate_mouth_radius};
use whiskers::calculate_whisker_points;

/// Width of the default pond's native canvas, at every growth level.
pub const FRAME_WIDTH_PIXELS: u32 = 256;
/// Height of the default pond's native canvas; the default pond is square.
pub const FRAME_HEIGHT_PIXELS: u32 = FRAME_WIDTH_PIXELS;

/// A renderer-owned frame the size of its pond, with row-major RGBA pixels.
#[derive(Debug, Eq, PartialEq)]
pub struct KoiFrame {
    pond_size: PondSize,
    rgba_pixels: Vec<[u8; 4]>,
}

impl KoiFrame {
    /// The pixels as bytes, row by row from the top left, four channels per pixel: red,
    /// green, blue, alpha. The length is the canvas area times four.
    pub fn as_rgba_bytes(&self) -> &[u8] {
        self.rgba_pixels.as_flattened()
    }

    /// The size of the pond the frame was drawn in, which is the frame's size.
    pub fn pond_size(&self) -> PondSize {
        self.pond_size
    }

    /// Build a default-size frame from chosen pixels, for encoder tests.
    #[cfg(test)]
    pub(crate) fn from_rgba_pixels(rgba_pixels: Vec<[u8; 4]>) -> Self {
        Self {
            pond_size: PondSize::default(),
            rgba_pixels,
        }
    }
}

/// Render the koi in a centered, fixed swimming pose, colored from its languages on
/// the caller's chosen body. Contribution totals set its size and how far its colors
/// have come in. The account seed places patches in body coordinates, so growth does
/// not reroll the pattern. Streak marks follow the development's streaks as of its
/// observation date. Identical inputs produce identical pixels without I/O, clock
/// reads, or input mutation.
pub fn render_koi(koi_development: &KoiDevelopment, koi_body: KoiBody) -> KoiFrame {
    render_koi_in(koi_development, koi_body, PondSize::default())
}

/// Render the koi as `render_koi` does, centered in a pond of the given size.
pub fn render_koi_in(
    koi_development: &KoiDevelopment,
    koi_body: KoiBody,
    pond_size: PondSize,
) -> KoiFrame {
    let koi_anatomy = calculate_anatomy(koi_development.total_contributions);
    let koi_coat = build_coat(koi_development, koi_body, &koi_anatomy);
    render_pose(
        pond_size,
        &koi_coat,
        &koi_anatomy,
        &STILL_POSE,
        Framing::CenterOnKoi,
        None,
    )
}

/// Render one frame of a behavior's seamless loop, colored like `render_koi`, in the
/// pose `motion::calculate_swim_pose` gives; frame numbers wrap around the loop of
/// `motion::frame_count(behavior)` frames. Laps circle the frame center, and longer
/// koi swim a tighter lap so every size fits. A hovering loop is framed once, centered
/// on the koi's sweep, and it moves from an edge and its drift shrinks only as far as
/// the largest koi need to keep a clear pixel from every edge. The view never follows
/// the fins, so it never shakes. Under water the koi
/// turns toward water blue and partly drops out, more with depth. Identical inputs
/// produce identical pixels without I/O, clock reads, or input mutation.
pub fn render_swim_frame(
    koi_development: &KoiDevelopment,
    koi_body: KoiBody,
    behavior: Behavior,
    frame_index: u32,
) -> KoiFrame {
    SwimLoop::new(koi_development, koi_body, behavior, PondSize::default())
        .render_frame(frame_index)
}

/// A behavior's seamless loop in a pond of any size, colored like `render_koi`. In the
/// default pond it draws exactly what `render_swim_frame` draws. In a pond that is not
/// square, laps follow the first of the day's tracks, as [`crate::pond`] draws them,
/// that keeps the whole fish a clear pixel from every edge in every frame, or the
/// circle when none does; a longer track makes a longer loop. The coat, the lap, and
/// any hover framing are worked out once, so drawing a whole loop through one
/// `SwimLoop` is faster than calling `render_swim_frame` for each frame.
pub struct SwimLoop {
    koi_coat: KoiCoat,
    behavior: Behavior,
    pond_size: PondSize,
    koi_anatomy: KoiAnatomy,
    lap: Lap,
    hover_fit: Option<HoverFit>,
}

impl SwimLoop {
    /// Prepare the day's loop of a behavior in a pond of the given size.
    pub fn new(
        koi_development: &KoiDevelopment,
        koi_body: KoiBody,
        behavior: Behavior,
        pond_size: PondSize,
    ) -> Self {
        let koi_anatomy = calculate_anatomy(koi_development.total_contributions);
        let koi_coat = build_coat(koi_development, koi_body, &koi_anatomy);
        let body_length_pixels = koi_anatomy.body_length_pixels;
        let (lap, hover_fit) = match calculate_swim_pose(behavior, 0).course {
            Course::Lap { .. } => {
                let lap = Lap::draw_day_tracks(koi_development, pond_size, body_length_pixels)
                    .find(|day_track| {
                        keeps_lap_inside(day_track, behavior, &koi_anatomy, pond_size)
                    })
                    .unwrap_or_else(|| Lap::draw_circle(pond_size, body_length_pixels));
                (lap, None)
            }
            // A hovering koi swims no lap, so its lap is never followed.
            Course::Hover { .. } => (
                Lap::draw_circle(pond_size, body_length_pixels),
                Some(fit_hover_loop(pond_size, behavior, &koi_anatomy)),
            ),
        };
        Self {
            koi_coat,
            behavior,
            pond_size,
            koi_anatomy,
            lap,
            hover_fit,
        }
    }

    /// Frames in the loop; frame numbers wrap around it.
    pub fn frame_count(&self) -> u32 {
        stretched_frame_count(self.behavior, self.lap.stretch())
    }

    /// Render one frame of the loop. Identical inputs produce identical pixels without
    /// I/O, clock reads, or input mutation.
    pub fn render_frame(&self, frame_index: u32) -> KoiFrame {
        let (swim_pose, pose_center) = self.calculate_pose_and_center(frame_index);
        render_pose(
            self.pond_size,
            &self.koi_coat,
            &self.koi_anatomy,
            &swim_pose,
            Framing::At(pose_center),
            Some(&self.lap),
        )
    }

    /// A frame's pose and the point of the pond the view centers on: the pond's center
    /// on a lap, or the hover framing moved against the pose's drift.
    fn calculate_pose_and_center(&self, frame_index: u32) -> (SwimPose, [f64; 2]) {
        let swim_pose =
            calculate_stretched_swim_pose(self.behavior, frame_index, self.lap.stretch());
        let pose_center = match (swim_pose.course, &self.hover_fit) {
            (Course::Hover { drift_pixels, .. }, Some(hover_fit)) => [0, 1].map(|axis_index| {
                hover_fit.sweep_center[axis_index]
                    - hover_fit.drift_scales[axis_index] * drift_pixels[axis_index]
            }),
            _ => LAP_VIEW_CENTER,
        };
        (swim_pose, pose_center)
    }
}

/// One framing for a whole hovering loop.
struct HoverFit {
    sweep_center: [f64; 2],
    /// Shares of the pose's drift that keep every frame inside, from zero through one.
    drift_scales: [f64; 2],
}

/// One hovering frame's bounds and how far its pose drifts from the hover center.
struct HoverFrame {
    bounds: [[f64; 2]; 2],
    drift_pixels: [f64; 2],
}

/// The coat for a development and body, with its pigment areas measured on the body
/// this anatomy draws.
fn build_coat(
    koi_development: &KoiDevelopment,
    koi_body: KoiBody,
    koi_anatomy: &KoiAnatomy,
) -> KoiCoat {
    KoiCoat::new(koi_development, koi_body, |along_fraction| {
        calculate_body_half_width(along_fraction, koi_anatomy)
    })
}

/// Frame a hovering loop: centered on everything the koi's curves and whiskers cover
/// across its frames, where hovering koi have always been centered, then moved from an
/// edge only as far as the koi's drawn shape, open mouth included, needs to keep a
/// clear pixel, with the drift on each axis shrunk to the room left.
fn fit_hover_loop(pond_size: PondSize, behavior: Behavior, koi_anatomy: &KoiAnatomy) -> HoverFit {
    let swim_poses: Vec<SwimPose> = (0..frame_count(behavior))
        .map(|frame_index| calculate_swim_pose(behavior, frame_index))
        .collect();
    let curve_frames: Vec<HoverFrame> = swim_poses
        .iter()
        .map(|swim_pose| HoverFrame {
            bounds: measure_curve_and_whisker_bounds(koi_anatomy, swim_pose),
            drift_pixels: read_drift(swim_pose),
        })
        .collect();
    let drawn_frames: Vec<HoverFrame> = swim_poses
        .iter()
        .map(|swim_pose| HoverFrame {
            bounds: measure_drawn_bounds(koi_anatomy, swim_pose, None),
            drift_pixels: read_drift(swim_pose),
        })
        .collect();
    let half_pond_sides = [
        f64::from(pond_size.width_pixels()) / 2.0,
        f64::from(pond_size.height_pixels()) / 2.0,
    ];
    let mut hover_fit = HoverFit {
        sweep_center: [0.0; 2],
        drift_scales: [1.0; 2],
    };
    for axis_index in 0..2 {
        let [curve_min, curve_max] = measure_sweep(&curve_frames, axis_index);
        let [drawn_min, drawn_max] = measure_sweep(&drawn_frames, axis_index);
        let half_room_pixels = half_pond_sides[axis_index] - EDGE_CLEARANCE_PIXELS;
        let sweep_center = ((curve_min + curve_max) / 2.0)
            .max(drawn_max - half_room_pixels)
            .min(drawn_min + half_room_pixels);
        hover_fit.sweep_center[axis_index] = sweep_center;
        hover_fit.drift_scales[axis_index] =
            scale_drift_to_room(&drawn_frames, axis_index, sweep_center, half_room_pixels);
    }
    hover_fit
}

/// The box that holds a pose's body and fin curves, and the pixel to the right of and
/// below each whisker point.
fn measure_curve_and_whisker_bounds(
    koi_anatomy: &KoiAnatomy,
    swim_pose: &SwimPose,
) -> [[f64; 2]; 2] {
    let body_spine = build_spine(koi_anatomy, swim_pose, None);
    let fin_curves = build_fins(&body_spine, koi_anatomy, swim_pose);
    let [mut min_corner, mut max_corner] =
        measure_curve_bounds(body_spine.iter().chain(fin_curves.iter().flatten()));
    for whisker_point in
        calculate_whisker_points(&body_spine, koi_anatomy, swim_pose.whisker_sway_radians)
    {
        for axis_index in 0..2 {
            min_corner[axis_index] = min_corner[axis_index].min(whisker_point[axis_index]);
            max_corner[axis_index] = max_corner[axis_index].max(whisker_point[axis_index] + 1.0);
        }
    }
    [min_corner, max_corner]
}

/// How far a hovering pose drifts from the hover center; a lapping pose does not drift.
fn read_drift(swim_pose: &SwimPose) -> [f64; 2] {
    match swim_pose.course {
        Course::Hover { drift_pixels, .. } => drift_pixels,
        Course::Lap { .. } => [0.0; 2],
    }
}

/// The lowest and highest edge, on one axis, of the frames' bounds before any drift.
fn measure_sweep(hover_frames: &[HoverFrame], axis_index: usize) -> [f64; 2] {
    let sweep_min = hover_frames
        .iter()
        .map(|hover_frame| hover_frame.bounds[0][axis_index])
        .fold(f64::INFINITY, f64::min);
    let sweep_max = hover_frames
        .iter()
        .map(|hover_frame| hover_frame.bounds[1][axis_index])
        .fold(f64::NEG_INFINITY, f64::max);
    [sweep_min, sweep_max]
}

/// The largest share of the drift, from zero through one, that keeps every frame's
/// bounds on one axis within `half_room_pixels` of `sweep_center` once it drifts.
fn scale_drift_to_room(
    hover_frames: &[HoverFrame],
    axis_index: usize,
    sweep_center: f64,
    half_room_pixels: f64,
) -> f64 {
    let mut drift_scale: f64 = 1.0;
    for hover_frame in hover_frames {
        let drift = hover_frame.drift_pixels[axis_index];
        if drift == 0.0 {
            continue;
        }
        let room_pixels = if drift > 0.0 {
            half_room_pixels - (hover_frame.bounds[1][axis_index] - sweep_center)
        } else {
            half_room_pixels + (hover_frame.bounds[0][axis_index] - sweep_center)
        };
        drift_scale = drift_scale.min(room_pixels / drift.abs());
    }
    drift_scale.clamp(0.0, 1.0)
}

/// Whether every frame of a lapping behavior's loop on `lap` keeps the koi's drawn
/// shape a clear pixel from every edge of the pond, checking frames in order and
/// stopping at the first that does not. The drawn bounds can reach up to a pixel past
/// the pixels actually painted, so a lap that clears an edge by exactly one pixel can
/// fail.
fn keeps_lap_inside(
    lap: &Lap,
    behavior: Behavior,
    koi_anatomy: &KoiAnatomy,
    pond_size: PondSize,
) -> bool {
    (0..stretched_frame_count(behavior, lap.stretch())).all(|frame_index| {
        let swim_pose = calculate_stretched_swim_pose(behavior, frame_index, lap.stretch());
        let drawn_bounds = measure_drawn_bounds(koi_anatomy, &swim_pose, Some(lap));
        is_drawn_inside_pond(drawn_bounds, LAP_VIEW_CENTER, pond_size)
    })
}

/// Where the view centers on a lapping loop: the pond's center, which laps are laid
/// out around.
const LAP_VIEW_CENTER: [f64; 2] = [0.0, 0.0];

/// The box, in pond coordinates, that holds the center of every pixel a pose paints
/// before its outline: the body and fin curves with their half widths, the pixel each
/// whisker point falls in, and the open mouth. On a lapping pose the curves follow
/// `lap`.
fn measure_drawn_bounds(
    koi_anatomy: &KoiAnatomy,
    swim_pose: &SwimPose,
    lap: Option<&Lap>,
) -> [[f64; 2]; 2] {
    // A whisker point paints the pixel it falls in, whose center is within half a pixel.
    const WHISKER_REACH_PIXELS: f64 = 0.5;
    let body_spine = build_spine(koi_anatomy, swim_pose, lap);
    let fin_curves = build_fins(&body_spine, koi_anatomy, swim_pose);
    let [mut min_corner, mut max_corner] =
        measure_curve_bounds(body_spine.iter().chain(fin_curves.iter().flatten()));
    let mut extend_bounds_around = |center_point: [f64; 2], reach_pixels: f64| {
        for axis_index in 0..2 {
            min_corner[axis_index] =
                min_corner[axis_index].min(center_point[axis_index] - reach_pixels);
            max_corner[axis_index] =
                max_corner[axis_index].max(center_point[axis_index] + reach_pixels);
        }
    };
    for whisker_point in
        calculate_whisker_points(&body_spine, koi_anatomy, swim_pose.whisker_sway_radians)
    {
        extend_bounds_around(whisker_point, WHISKER_REACH_PIXELS);
    }
    if let Some(mouth_radius_pixels) = calculate_mouth_radius(&body_spine, swim_pose.mouth_opening)
    {
        extend_bounds_around(calculate_mouth_position(&body_spine), mouth_radius_pixels);
    }
    [min_corner, max_corner]
}

/// Whether a pose whose drawn bounds are `drawn_bounds`, viewed from `pose_center`,
/// keeps its outline a clear pixel from every edge of the pond.
fn is_drawn_inside_pond(
    drawn_bounds: [[f64; 2]; 2],
    pose_center: [f64; 2],
    pond_size: PondSize,
) -> bool {
    let pond_sides = [
        f64::from(pond_size.width_pixels()),
        f64::from(pond_size.height_pixels()),
    ];
    (0..2).all(|axis_index| {
        let half_room_pixels = pond_sides[axis_index] / 2.0 - EDGE_CLEARANCE_PIXELS;
        drawn_bounds[0][axis_index] - pose_center[axis_index] >= -half_room_pixels
            && drawn_bounds[1][axis_index] - pose_center[axis_index] <= half_room_pixels
    })
}

/// How far a painted pixel's center must stay from the pond's edge: its outline pixel
/// and a clear pixel beyond it, less the half pixel between a center and its pixel's
/// edge.
const EDGE_CLEARANCE_PIXELS: f64 = 1.5;

#[cfg(test)]
mod tests {
    use super::mouth::paint_mouth;
    use super::view::FrameView;
    use super::*;
    use crate::coat::{Print, SurfacePoint};

    /// Paint only the mouth on an empty canvas centered on it, with the rim color the
    /// coat paints at the nose.
    fn paint_mouth_alone(koi_body: KoiBody, mouth_opening: f64) -> (Vec<[u8; 4]>, [u8; 4]) {
        let koi_anatomy = calculate_anatomy(1_500);
        let koi_coat = build_coat(&develop_with_contributions(1_500), koi_body, &koi_anatomy);
        let body_spine = build_spine(&koi_anatomy, &STILL_POSE, None);
        let mut rgba_pixels = vec![[0; 4]; (FRAME_WIDTH_PIXELS * FRAME_HEIGHT_PIXELS) as usize];
        let mouth_position = calculate_mouth_position(&body_spine);
        paint_mouth(
            PondSize::default(),
            &mut rgba_pixels,
            &body_spine,
            &koi_anatomy,
            &koi_coat,
            FrameView::new(PondSize::default(), mouth_position),
            mouth_opening,
        );
        let nose_point = SurfacePoint {
            along_fraction: 0.0,
            lateral_fraction: 0.0,
            length_pixels: koi_anatomy.body_length_pixels,
            half_width_pixels: body_spine[0].half_width_pixels,
            dither_threshold: 0.0,
        };
        let rim_color = koi_coat
            .paint(Print::GroundLight, &nose_point)
            .unwrap()
            .shade_ramp[0];
        (rgba_pixels, rim_color)
    }

    fn center_pixel(rgba_pixels: &[[u8; 4]]) -> [u8; 4] {
        rgba_pixels
            [(FRAME_HEIGHT_PIXELS / 2 * FRAME_WIDTH_PIXELS + FRAME_WIDTH_PIXELS / 2) as usize]
    }

    fn count_painted(rgba_pixels: &[[u8; 4]]) -> usize {
        rgba_pixels
            .iter()
            .filter(|pixel_channels| pixel_channels[3] != 0)
            .count()
    }

    #[test]
    fn the_mouth_opens_as_a_body_colored_rim_around_a_dark_opening() {
        assert_eq!(count_painted(&paint_mouth_alone(KoiBody::White, 0.1).0), 0);
        for koi_body in KoiBody::ALL {
            let (open_mouth, rim_color) = paint_mouth_alone(koi_body, 1.0);
            let ink = koi_body.select_colors().ink;
            assert_eq!(center_pixel(&open_mouth), ink);
            assert!(open_mouth.contains(&rim_color), "{koi_body:?}");
            assert!(
                open_mouth
                    .iter()
                    .all(|&pixel| pixel == [0; 4] || pixel == ink || pixel == rim_color)
            );
        }
        let half_open = count_painted(&paint_mouth_alone(KoiBody::White, 0.5).0);
        let wide_open = count_painted(&paint_mouth_alone(KoiBody::White, 1.0).0);
        assert!(0 < half_open && half_open < wide_open);
    }

    /// The history fixture's koi, grown to a chosen contribution total.
    fn develop_with_contributions(total_contributions: u64) -> KoiDevelopment {
        let account_snapshot: crate::history::AccountSnapshot =
            serde_json::from_str(include_str!("../tests/fixtures/account-with-history.json"))
                .unwrap();
        let mut koi_development = crate::koi::derive_koi_development(&account_snapshot).unwrap();
        koi_development.total_contributions = total_contributions;
        koi_development
    }

    /// The frame where the mouth opens widest, then frames spread evenly around the loop.
    fn choose_revealing_frames(swim_loop: &SwimLoop) -> Vec<u32> {
        const SPREAD_FRAME_COUNT: u32 = 4;
        let frame_count = swim_loop.frame_count();
        let widest_mouth_frame = (0..frame_count)
            .max_by(|&first_frame, &second_frame| {
                let mouth_opening = |frame_index| {
                    swim_loop
                        .calculate_pose_and_center(frame_index)
                        .0
                        .mouth_opening
                };
                mouth_opening(first_frame).total_cmp(&mouth_opening(second_frame))
            })
            .unwrap();
        let mut frame_indices = vec![widest_mouth_frame];
        frame_indices.extend(
            (0..SPREAD_FRAME_COUNT)
                .map(|spread_index| spread_index * frame_count / SPREAD_FRAME_COUNT),
        );
        frame_indices
    }

    /// Assert that every pixel a frame paints has its center within the frame's drawn
    /// bounds, or within the one outline pixel beyond them.
    fn assert_painted_within_drawn_bounds(swim_loop: &SwimLoop, frame_index: u32) {
        // An outline pixel's center is one pixel from the center of the pixel it borders.
        const OUTLINE_REACH_PIXELS: f64 = 1.0;
        let (swim_pose, pose_center) = swim_loop.calculate_pose_and_center(frame_index);
        let [min_corner, max_corner] =
            measure_drawn_bounds(&swim_loop.koi_anatomy, &swim_pose, Some(&swim_loop.lap));
        let pond_size = swim_loop.pond_size;
        let frame_view = FrameView::new(pond_size, pose_center);
        let koi_frame = swim_loop.render_frame(frame_index);
        for (pixel_index, pixel_channels) in koi_frame.rgba_pixels.iter().enumerate() {
            if pixel_channels[3] == 0 {
                continue;
            }
            let pixel_position = [
                pixel_index as u32 % pond_size.width_pixels(),
                pixel_index as u32 / pond_size.width_pixels(),
            ];
            let pixel_center = frame_view.calculate_sample_position(pixel_position);
            assert!(
                (0..2).all(|axis_index| {
                    min_corner[axis_index] - OUTLINE_REACH_PIXELS <= pixel_center[axis_index]
                        && pixel_center[axis_index] <= max_corner[axis_index] + OUTLINE_REACH_PIXELS
                }),
                "{:?} in {pond_size}, frame {frame_index}: pixel {pixel_position:?} is outside \
                 the drawn bounds",
                swim_loop.behavior
            );
        }
    }

    /// Assert that every frame of a loop keeps the koi's drawn shape a clear pixel from
    /// every edge of the pond.
    fn assert_every_frame_inside(swim_loop: &SwimLoop, account_index: u64) {
        for frame_index in 0..swim_loop.frame_count() {
            let (swim_pose, pose_center) = swim_loop.calculate_pose_and_center(frame_index);
            let drawn_bounds =
                measure_drawn_bounds(&swim_loop.koi_anatomy, &swim_pose, Some(&swim_loop.lap));
            assert!(
                is_drawn_inside_pond(drawn_bounds, pose_center, swim_loop.pond_size),
                "{:?} of account {account_index} leaves the {} pond at frame {frame_index}",
                swim_loop.behavior,
                swim_loop.pond_size
            );
        }
    }

    #[test]
    fn the_largest_koi_stays_a_clear_pixel_inside_the_thinnest_ponds_and_the_default_one() {
        const LAPPING_ACCOUNT_COUNT: u64 = 24;
        let ponds: [PondSize; 4] = ["256x256", "400x256", "2048x256", "256x2048"]
            .map(|pond_text| pond_text.parse().unwrap());
        let cases = ponds.into_iter().flat_map(|pond_size| {
            Behavior::ALL.into_iter().flat_map(move |behavior| {
                // A hovering koi swims no track, so every account hovers alike.
                let account_count = match calculate_swim_pose(behavior, 0).course {
                    Course::Lap { .. } => LAPPING_ACCOUNT_COUNT,
                    Course::Hover { .. } => 1,
                };
                (0..account_count).map(move |account_index| (pond_size, behavior, account_index))
            })
        });
        for (pond_size, behavior, account_index) in cases {
            let mut koi_development =
                develop_with_contributions(crate::koi::MAX_GROWTH_CONTRIBUTIONS);
            koi_development.identity_seed = account_index;
            let swim_loop =
                SwimLoop::new(&koi_development, KoiBody::default(), behavior, pond_size);
            assert_every_frame_inside(&swim_loop, account_index);
        }
    }

    #[test]
    fn every_painted_pixel_lies_within_the_drawn_bounds_or_one_outline_pixel_beyond() {
        // Feeding is left out: its ripples and pellets are water, not fish, and keep their
        // own clear pixel.
        let behaviors_and_ponds = [
            (Behavior::Rest, PondSize::default()),
            (Behavior::DeepRest, PondSize::default()),
            (Behavior::Cruise, PondSize::default()),
            (Behavior::Dart, "768x256".parse().unwrap()),
        ];
        let cases = [0, 20_000, crate::koi::MAX_GROWTH_CONTRIBUTIONS]
            .into_iter()
            .flat_map(|total_contributions| {
                behaviors_and_ponds
                    .map(|(behavior, pond_size)| (total_contributions, behavior, pond_size))
            });
        for (total_contributions, behavior, pond_size) in cases {
            let koi_development = develop_with_contributions(total_contributions);
            let swim_loop =
                SwimLoop::new(&koi_development, KoiBody::default(), behavior, pond_size);
            for frame_index in choose_revealing_frames(&swim_loop) {
                assert_painted_within_drawn_bounds(&swim_loop, frame_index);
            }
        }
    }

    #[test]
    fn a_pixels_sample_position_lands_back_on_that_pixels_center() {
        // Far below a pixel, and far above the rounding of positions this size.
        const ROUNDING_TOLERANCE_PIXELS: f64 = 1e-9;
        let wide_pond_size: PondSize = "768x256".parse().unwrap();
        let rounding_pose_center = [60.373789215941486, -48.62621078405852];
        let pond_sizes_and_pose_centers = [
            (PondSize::default(), [0.0, 0.0]),
            (PondSize::default(), rounding_pose_center),
            (wide_pond_size, [0.0, 0.0]),
            (wide_pond_size, rounding_pose_center),
        ];
        for (pond_size, pose_center) in pond_sizes_and_pose_centers {
            let frame_view = FrameView::new(pond_size, pose_center);
            for pixel_index in 0..pond_size.pixel_count() as u32 {
                let pixel_position = [
                    pixel_index % pond_size.width_pixels(),
                    pixel_index / pond_size.width_pixels(),
                ];
                let frame_position = frame_view
                    .calculate_frame_position(frame_view.calculate_sample_position(pixel_position));
                let landing_error_pixels = [0, 1].map(|axis_index| {
                    (frame_position[axis_index] - (f64::from(pixel_position[axis_index]) + 0.5))
                        .abs()
                });
                assert!(
                    landing_error_pixels
                        .iter()
                        .all(|&error_pixels| error_pixels < ROUNDING_TOLERANCE_PIXELS),
                    "pixel {pixel_position:?} in {pond_size} centered on {pose_center:?} came back at \
                     {frame_position:?}"
                );
            }
        }
    }
}
