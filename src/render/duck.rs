//! Original duck artwork for the same contribution-driven animation pipeline.

use std::f64::consts::TAU;

use crate::behavior::Behavior;
use crate::coat::{KoiBody, KoiCoat, Print, SurfacePoint};
use crate::koi::{KoiDevelopment, YOUNG_SHAPE_CONTRIBUTIONS, calculate_growth_fraction};
use crate::motion::{
    Course, STILL_POSE, SwimPose, calculate_stretched_swim_pose, stretched_frame_count,
};
use crate::pond::{Lap, PondSize};

use super::KoiFrame;
use super::passes::paint_outline;
use super::shading::{adjust_saturation, calculate_dither_threshold, choose_shade};

const CLEARANCE: f64 = 1.25;
const BILL: [[u8; 4]; 3] = [
    [166, 78, 34, 255],
    [238, 141, 45, 255],
    [255, 204, 91, 255],
];
const PEA: [[u8; 4]; 3] = [
    [42, 94, 47, 255],
    [94, 169, 65, 255],
    [172, 222, 109, 255],
];
const EYE: [u8; 4] = [31, 25, 34, 255];
const EYE_LIGHT: [u8; 4] = [255, 246, 217, 255];

#[derive(Clone, Copy)]
struct DuckShape {
    radius: f64,
    young: f64,
}

impl DuckShape {
    fn new(development: &KoiDevelopment) -> Self {
        let growth = calculate_growth_fraction(development.total_contributions);
        let adult = calculate_growth_fraction(YOUNG_SHAPE_CONTRIBUTIONS);
        Self {
            radius: 16.0 + 41.0 * growth,
            young: 1.0 - (growth / adult).min(1.0),
        }
    }

    fn coat(self, development: &KoiDevelopment, body: KoiBody) -> KoiCoat {
        KoiCoat::new(development, body, |along| {
            self.half_width(1.1 - 2.16 * along) * self.radius
        })
    }

    fn half_width(self, x: f64) -> f64 {
        let ellipse_width = |cx: f64, rx: f64, ry: f64| {
            ry * (1.0 - ((x - cx) / rx).powi(2)).max(0.0).sqrt()
        };
        ellipse_width(-0.21, 0.64, 0.54)
            .max(ellipse_width(0.32, 0.31, 0.24))
            .max(ellipse_width(0.57, 0.34 + 0.05 * self.young, 0.33 + 0.04 * self.young))
            .max(ellipse_width(-0.78, 0.27, 0.24))
            .max(0.035)
    }
}

/// Render the duck in a centered, still pose using the existing palette and growth data.
pub fn render_duck_in(
    development: &KoiDevelopment,
    body: KoiBody,
    pond: PondSize,
) -> KoiFrame {
    let shape = DuckShape::new(development);
    let coat = shape.coat(development, body);
    render_duck(pond, shape, &coat, &STILL_POSE, None)
}

/// A duck animation using the original behavior, pose timing, and date-seeded tracks.
pub struct DuckSwimLoop {
    shape: DuckShape,
    coat: KoiCoat,
    pond: PondSize,
    behavior: Behavior,
    lap: Lap,
}

impl DuckSwimLoop {
    /// Prepare the account's daily animation.
    pub fn new(
        development: &KoiDevelopment,
        body: KoiBody,
        behavior: Behavior,
        pond: PondSize,
    ) -> Self {
        let shape = DuckShape::new(development);
        let coat = shape.coat(development, body);
        // The original lap constructor reserves about one third of its length
        // argument on either side. Reserve space for the duck's whole silhouette.
        let clearance_length = shape.radius * 3.45;
        let lap = if matches!(calculate_stretched_swim_pose(behavior, 0, 1).course, Course::Lap { .. }) {
            Lap::draw_day_tracks(development, pond, clearance_length)
                .find(|track| {
                    (0..stretched_frame_count(behavior, track.stretch())).all(|index| {
                        let pose = calculate_stretched_swim_pose(behavior, index, track.stretch());
                        let (center, _) = position_and_heading(&pose, Some(track));
                        let room = [
                            f64::from(pond.width_pixels()) / 2.0,
                            f64::from(pond.height_pixels()) / 2.0,
                        ];
                        (0..2).all(|axis| center[axis].abs() + shape.radius * CLEARANCE + 2.0 <= room[axis])
                    })
                })
                .unwrap_or_else(|| Lap::draw_circle(pond, clearance_length))
        } else {
            Lap::draw_circle(pond, clearance_length)
        };
        Self {
            shape,
            coat,
            pond,
            behavior,
            lap,
        }
    }

    /// Number of frames in the seamless loop.
    pub fn frame_count(&self) -> u32 {
        stretched_frame_count(self.behavior, self.lap.stretch())
    }

    /// Render a frame; indices wrap at the original animation's loop length.
    pub fn render_frame(&self, index: u32) -> KoiFrame {
        let pose = calculate_stretched_swim_pose(self.behavior, index, self.lap.stretch());
        render_duck(self.pond, self.shape, &self.coat, &pose, Some(&self.lap))
    }
}

fn position_and_heading(pose: &SwimPose, lap: Option<&Lap>) -> ([f64; 2], [f64; 2]) {
    match pose.course {
        Course::Hover {
            heading_offset_radians,
            drift_pixels,
        } => {
            let angle = heading_offset_radians - 0.12;
            (drift_pixels, [angle.cos(), angle.sin()])
        }
        Course::Lap { angle_radians } => {
            let track = lap.expect("a lap pose has a track");
            let center = track.position_behind(angle_radians, 0.0);
            let behind = track.position_behind(angle_radians, 1.0);
            let delta = [center[0] - behind[0], center[1] - behind[1]];
            let length = delta[0].hypot(delta[1]);
            (center, if length > 1e-9 {
                [delta[0] / length, delta[1] / length]
            } else {
                [1.0, 0.0]
            })
        }
    }
}

fn ellipse(x: f64, y: f64, cx: f64, cy: f64, rx: f64, ry: f64) -> f64 {
    ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2)
}

struct DuckPose<'a> {
    shape: DuckShape,
    coat: &'a KoiCoat,
    pose: &'a SwimPose,
}

impl DuckPose<'_> {
    fn head_x(&self) -> f64 {
        // Draw the head tucked closer to its body when resting.
        0.57 - 0.23 * self.pose.depth
    }

    fn bill_x(&self) -> f64 {
        self.head_x() + 0.35 + 0.035 * self.pose.mouth_opening
    }

    fn surface(&self, x: f64, y: f64, pixel: [u32; 2]) -> SurfacePoint {
        let width = self.shape.half_width(x);
        SurfacePoint {
            along_fraction: ((1.1 - x) / 2.16).clamp(0.0, 1.0),
            lateral_fraction: (y / width).clamp(-1.0, 1.0),
            length_pixels: 2.16 * self.shape.radius,
            half_width_pixels: (width * self.shape.radius).max(1.0),
            dither_threshold: calculate_dither_threshold(pixel),
        }
    }

    fn plumage(
        &self,
        surface: &SurfacePoint,
        pixel: [u32; 2],
        brightness: f64,
        wing: Option<f64>,
    ) -> [u8; 4] {
        let patch = self.coat.paint(Print::Patches, surface);
        if patch.is_some() && wing.is_none()
            && let Some(glint) = self.coat.paint(Print::Glints, surface)
        {
            return glint.shade_ramp[0];
        }
        let paint = wing
            .filter(|detail| *detail > 0.72)
            .and_then(|_| self.coat.paint(Print::Streak, surface))
            .or_else(|| {
                wing.filter(|detail| *detail < 0.30)
                    .and_then(|_| self.coat.paint(Print::Accent, surface))
            })
            .or(patch)
            .or_else(|| self.coat.paint(Print::Ground, surface))
            .expect("the ground covers each feather");
        let light = brightness + paint.brightness_shift + 0.12 * paint.sheen;
        adjust_saturation(choose_shade(paint.shade_ramp, light, pixel), paint.saturation)
    }

    // Coordinates are in duck radii, positive x points toward the bill.
    fn shade(&self, x: f64, y: f64, pixel: [u32; 2]) -> Option<[u8; 4]> {
        let surface = self.surface(x, y, pixel);
        let head_x = self.head_x();
        let young = self.shape.young;
        let bill_x = self.bill_x();
        let side = if y < 0.0 { -1.0 } else { 1.0 };
        let abs_y = y.abs();
        let wave = self.pose.wave_phase_radians.sin() * self.pose.wave_strength.min(1.0);

        // Webbed feet are visible behind the wings, moving in counterphase.
        let foot_x = -0.70 + wave * side * 0.07;
        let foot_y = 0.39 + wave * side * 0.06;
        let foot = ellipse(x, abs_y, foot_x, foot_y, 0.15, 0.09);
        let toe = ellipse(x, abs_y, foot_x - 0.095, foot_y + 0.05, 0.095, 0.07);
        let mut color = if foot <= 1.0 || toe <= 1.0 {
            Some(choose_shade(&BILL, 0.45, pixel))
        } else {
            None
        };

        // Compact tail feathers, body and neck.
        let tail = ellipse(x, y, -0.80 + 0.035 * wave, 0.0, 0.25, 0.23);
        let body = ellipse(x, y, -0.21, 0.0, 0.64, 0.54);
        let neck = ellipse(x, y, head_x - 0.22, 0.0, 0.31, 0.24);
        let torso = tail.min(body).min(neck);
        if torso <= 1.0 {
            let brightness = 0.95 - 0.43 * torso.sqrt() - 0.08 * y;
            color = Some(self.plumage(&surface, pixel, brightness, None));
        }

        // Folded feathered wings, slightly flexing as the duck paddles.
        let wing_angle = side * (0.10 + 0.07 * wave);
        let dx = x + 0.20;
        let dy = y - side * 0.32;
        let wing_x = dx * wing_angle.cos() + dy * wing_angle.sin();
        let wing_y = -dx * wing_angle.sin() + dy * wing_angle.cos();
        let wing = (wing_x / 0.47).powi(2) + (wing_y / 0.19).powi(2);
        if wing <= 1.0 {
            let feather_detail = ((0.47 - wing_x) / 0.94).clamp(0.0, 1.0);
            let feather_seam = wing_x < 0.02
                && ((wing_y + side * 0.08 * wing_x) * self.shape.radius * 0.37)
                    .rem_euclid(1.0) < 0.16;
            let brightness = if wing > 0.85 || feather_seam {
                0.34
            } else {
                0.88 - 0.32 * wing.sqrt()
            };
            color = Some(self.plumage(&surface, pixel, brightness, Some(feather_detail.max(wing.sqrt() * 0.8))));
        }

        // Round head with larger eyes on ducklings.
        let head = ellipse(x, y, head_x, 0.0, 0.34 + 0.05 * young, 0.33 + 0.04 * young);
        if head <= 1.0 {
            color = Some(self.plumage(&surface, pixel, 0.98 - 0.40 * head.sqrt() - 0.07 * y, None));
        }

        // Broad, orange bill, with a dark seam when opening to eat.
        let bill = ellipse(x, y, bill_x, 0.0, 0.22, 0.195);
        if bill <= 1.0 {
            let mouth_opening = self.pose.mouth_opening;
            let open = mouth_opening > 0.20
                && x > bill_x + 0.055
                && abs_y < 0.085 * mouth_opening;
            let nostril = ellipse(x, abs_y, bill_x - 0.055, 0.07, 0.024, 0.022) < 1.0;
            color = Some(if open || nostril {
                BILL[0]
            } else {
                choose_shade(&BILL, 0.97 - 0.48 * bill.sqrt() - 0.18 * y, pixel)
            });
        }

        // The eyes remain visibly above the water during both rest behaviors.
        let eye_x = head_x + 0.095;
        let eye_y = 0.235 + 0.025 * young;
        let eye_radius = (0.052 + 0.022 * young).max(1.15 / self.shape.radius);
        let eye_height = if self.pose.depth > 0.3 { eye_radius * 0.30 } else { eye_radius };
        if ellipse(x, abs_y, eye_x, eye_y, eye_radius, eye_height.max(0.5 / self.shape.radius)) <= 1.0 {
            color = Some(EYE);
            if self.pose.depth <= 0.3
                && ellipse(x, abs_y, eye_x + eye_radius * 0.24, eye_y - eye_radius * 0.24, eye_radius * 0.28, eye_radius * 0.28) <= 1.0
            {
                color = Some(EYE_LIGHT);
            }
        }
        color
    }
}

fn render_duck(
    pond: PondSize,
    shape: DuckShape,
    coat: &KoiCoat,
    pose: &SwimPose,
    lap: Option<&Lap>,
) -> KoiFrame {
    let (mut center, heading) = position_and_heading(pose, lap);
    let width = pond.width_pixels();
    let height = pond.height_pixels();
    let half = [f64::from(width) / 2.0, f64::from(height) / 2.0];
    let side = [-heading[1], heading[0]];
    // Keep the outline in the pond, including the bill and webbed toes.
    for axis in 0..2 {
        let limit = (half[axis] - shape.radius * CLEARANCE - 2.0).max(0.0);
        center[axis] = center[axis].clamp(-limit, limit) + half[axis];
    }
    let duck = DuckPose { shape, coat, pose };
    let mut pixels = vec![[0; 4]; pond.pixel_count()];
    let reach = shape.radius * CLEARANCE;
    let first_x = (center[0] - reach).floor().max(0.0) as u32;
    let last_x = (center[0] + reach).ceil().min(f64::from(width)) as u32;
    let first_y = (center[1] - reach).floor().max(0.0) as u32;
    let last_y = (center[1] + reach).ceil().min(f64::from(height)) as u32;
    for py in first_y..last_y {
        for px in first_x..last_x {
            let dx = (f64::from(px) + 0.5 - center[0]) / shape.radius;
            let dy = (f64::from(py) + 0.5 - center[1]) / shape.radius;
            let x = dx * heading[0] + dy * heading[1];
            let y = dx * side[0] + dy * side[1];
            if let Some(color) = duck.shade(x, y, [px, py]) {
                pixels[py as usize * width as usize + px as usize] = color;
            }
        }
    }
    paint_outline(pond, &mut pixels, coat.body_colors());

    if let Some(phase) = pose.feeding_phase {
        let bill_tip = duck.bill_x() + 0.21;
        let mouth = [0, 1].map(|i| center[i] + heading[i] * shape.radius * bill_tip);
        paint_peas_and_ripples(pond, &mut pixels, mouth, heading, phase, shape.radius);
    }

    KoiFrame {
        pond_size: pond,
        rgba_pixels: pixels,
    }
}

fn paint_peas_and_ripples(
    pond: PondSize,
    pixels: &mut [[u8; 4]],
    mouth: [f64; 2],
    heading: [f64; 2],
    phase: f64,
    radius: f64,
) {
    let width = pond.width_pixels() as usize;
    let height = pond.height_pixels() as usize;
    let mut paint_water = |x: f64, y: f64, color: [u8; 4]| {
        let x = x.floor() as i64;
        let y = y.floor() as i64;
        if x < 1 || y < 1 || x >= width as i64 - 1 || y >= height as i64 - 1 {
            return;
        }
        let index = y as usize * width + x as usize;
        if pixels[index][3] == 0 {
            pixels[index] = color;
        }
    };

    let side = [-heading[1], heading[0]];
    for ring in 0..2 {
        let life = (phase + f64::from(ring) * 0.5).fract();
        let reach = radius * (0.18 + 0.30 * life);
        for step in 0..96 {
            if (step + ring) % 3 == 0 && life > 0.4 {
                continue;
            }
            let angle = f64::from(step) / 96.0 * TAU;
            let forward = angle.cos() * reach;
            let lateral = angle.sin() * reach * 0.54;
            paint_water(
                mouth[0] + heading[0] * forward + side[0] * lateral,
                mouth[1] + heading[1] * forward + side[1] * lateral,
                [120, 178, 195, 255],
            );
        }
    }

    // As in the koi, five morsels drift inward and disappear at the mouth.
    // They are green peas rather than fish-food pellets.
    let pea_radius = (radius * 0.054).clamp(1.8, 3.2);
    for pea in 0..5 {
        let life = (phase + f64::from(pea) / 5.0).fract();
        if life > 0.92 {
            continue;
        }
        let travel = (1.0 - life) * (radius * 0.52 + 6.0);
        let lateral = (f64::from(pea) * 2.4).sin() * travel * 0.65;
        let forward = pea_radius + travel;
        let cx = mouth[0] + heading[0] * forward + side[0] * lateral;
        let cy = mouth[1] + heading[1] * forward + side[1] * lateral;
        let extent = pea_radius.ceil() as i32;
        for dy in -extent..=extent {
            for dx in -extent..=extent {
                let distance = f64::from(dx).hypot(f64::from(dy));
                if distance <= pea_radius {
                    let shade = if distance > pea_radius - 0.7 {
                        PEA[0]
                    } else if dx + dy < 0 {
                        PEA[2]
                    } else {
                        PEA[1]
                    };
                    paint_water(cx + f64::from(dx), cy + f64::from(dy), shade);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::AccountSnapshot;
    use crate::koi::{MAX_GROWTH_CONTRIBUTIONS, derive_koi_development};

    fn fixture() -> KoiDevelopment {
        let snapshot: AccountSnapshot =
            serde_json::from_str(include_str!("../../tests/fixtures/account-with-history.json"))
                .expect("valid fixture");
        derive_koi_development(&snapshot).expect("valid development")
    }

    #[test]
    fn duck_grows_and_is_deterministic() {
        let mut development = fixture();
        development.total_contributions = 0;
        let young = render_duck_in(&development, KoiBody::White, PondSize::default());
        development.total_contributions = MAX_GROWTH_CONTRIBUTIONS;
        let adult = render_duck_in(&development, KoiBody::White, PondSize::default());
        let area = |frame: &KoiFrame| frame.rgba_pixels.iter().filter(|p| p[3] > 0).count();
        assert!(area(&adult) > area(&young));
        assert_eq!(adult, render_duck_in(&development, KoiBody::White, PondSize::default()));
    }

    #[test]
    fn duck_behaviors_loop_and_keep_a_clear_edge() {
        let mut development = fixture();
        development.total_contributions = MAX_GROWTH_CONTRIBUTIONS;
        for pond in [PondSize::default(), "768x256".parse().unwrap(), "256x768".parse().unwrap()] {
            for behavior in Behavior::ALL {
                let loop_ = DuckSwimLoop::new(&development, KoiBody::White, behavior, pond);
                let first = loop_.render_frame(0);
                assert_eq!(first, loop_.render_frame(loop_.frame_count()));
                for frame_index in (0..loop_.frame_count()).step_by(7) {
                    let frame = loop_.render_frame(frame_index);
                    let w = pond.width_pixels() as usize;
                    let h = pond.height_pixels() as usize;
                    assert!(frame.rgba_pixels.iter().any(|pixel| pixel[3] != 0));
                    assert!((0..w).all(|x| frame.rgba_pixels[x][3] == 0 && frame.rgba_pixels[(h - 1) * w + x][3] == 0));
                    assert!((0..h).all(|y| frame.rgba_pixels[y * w][3] == 0 && frame.rgba_pixels[y * w + w - 1][3] == 0));
                    // Feeding is the only behavior that ever paints green peas.
                    if behavior != Behavior::SurfaceFeeding {
                        assert!(!frame.rgba_pixels.iter().any(|p| PEA.contains(p)));
                    }
                }
            }
        }
    }

    #[test]
    fn surface_feeding_contains_peas() {
        let development = fixture();
        let loop_ = DuckSwimLoop::new(&development, KoiBody::White, Behavior::SurfaceFeeding, PondSize::default());
        assert!((0..loop_.frame_count()).any(|index| loop_.render_frame(index).rgba_pixels.iter().any(|p| PEA.contains(p))));
    }
}
