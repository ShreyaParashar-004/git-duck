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
        ellipse_width(-0.18, 0.70, 0.40)
            .max(ellipse_width(0.21, 0.27, 0.225))
            .max(ellipse_width(0.40, 0.32 + 0.035 * self.young, 0.29 + 0.035 * self.young))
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

// An orthographic camera looking slightly down at the water. All yaw angles
// are rendered from the same three-dimensional shape, not from flipped sprites.
const ELEVATION_SIN: f64 = 0.34;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[derive(Clone, Copy)]
struct Camera {
    right: [f64; 3],
    down: [f64; 3],
    near: [f64; 3],
}

impl Camera {
    fn new(heading: [f64; 2]) -> Self {
        let [x, y] = heading;
        let up = ELEVATION_SIN;
        let forward = (1.0 - up * up).sqrt();
        Self {
            right: [x, -y, 0.0],
            down: [y * up, x * up, -forward],
            near: [y * forward, x * forward, up],
        }
    }

    fn project(self, point: [f64; 3]) -> [f64; 2] {
        [dot(self.right, point), dot(self.down, point)]
    }

    fn ray_origin(self, x: f64, y: f64) -> [f64; 3] {
        [0, 1, 2].map(|i| self.right[i] * x + self.down[i] * y)
    }

    fn lighting(self, normal: [f64; 3]) -> f64 {
        (-0.28 * dot(normal, self.right) - 0.53 * dot(normal, self.down)
            + 0.79 * dot(normal, self.near))
        .max(0.0)
    }
}

#[derive(Clone, Copy)]
enum PartKind {
    Plumage,
    Wing,
    UpperBill,
    LowerBill,
    Eye,
    Nostril,
}

// The original pixel art is produced by intersecting each pixel's viewing ray
// with ellipsoids. Picking the closest surface gives true, continuous turns.
struct Part {
    kind: PartKind,
    center: [f64; 3],
    radii: [f64; 3],
    screen_center: [f64; 2],
    screen_radius: [f64; 2],
    direction_scaled: [f64; 3],
    a: f64,
}

struct Hit {
    depth: f64,
    point: [f64; 3],
    normal: [f64; 3],
}

impl Part {
    fn new(camera: Camera, kind: PartKind, center: [f64; 3], radii: [f64; 3]) -> Self {
        let direction_scaled = [0, 1, 2].map(|i| camera.near[i] / radii[i]);
        let screen_radius = [camera.right, camera.down].map(|axis| {
            [0, 1, 2]
                .map(|i| (axis[i] * radii[i]).powi(2))
                .iter()
                .sum::<f64>()
                .sqrt()
        });
        Self {
            kind,
            center,
            radii,
            screen_center: camera.project(center),
            screen_radius,
            direction_scaled,
            a: dot(direction_scaled, direction_scaled),
        }
    }

    fn hit(&self, camera: Camera, screen: [f64; 2], origin: [f64; 3]) -> Option<Hit> {
        if (0..2).any(|i| (screen[i] - self.screen_center[i]).abs() > self.screen_radius[i]) {
            return None;
        }
        let offset = [0, 1, 2].map(|i| (origin[i] - self.center[i]) / self.radii[i]);
        let b = dot(offset, self.direction_scaled);
        let discriminant = b * b - self.a * (dot(offset, offset) - 1.0);
        if discriminant < 0.0 {
            return None;
        }
        let depth = (-b + discriminant.sqrt()) / self.a;
        let point = [0, 1, 2].map(|i| origin[i] + camera.near[i] * depth);
        let raw_normal =
            [0, 1, 2].map(|i| (point[i] - self.center[i]) / self.radii[i].powi(2));
        let length = dot(raw_normal, raw_normal).sqrt();
        let normal = raw_normal.map(|component| component / length);
        Some(Hit {
            depth,
            point,
            normal,
        })
    }
}

struct DuckPose<'a> {
    shape: DuckShape,
    coat: &'a KoiCoat,
    pose: &'a SwimPose,
}

impl DuckPose<'_> {
    fn head_x(&self) -> f64 {
        0.40 - 0.20 * self.pose.depth + 0.12 * self.dip()
    }

    fn head_z(&self) -> f64 {
        0.52 - 0.26 * self.pose.depth - 0.32 * self.dip()
    }

    fn dip(&self) -> f64 {
        if self.pose.feeding_phase.is_some() {
            self.pose.mouth_opening
        } else {
            0.0
        }
    }

    fn bill_tip(&self) -> [f64; 3] {
        [self.head_x() + 0.62, 0.0, self.head_z() - 0.065]
    }

    fn parts(&self, camera: Camera) -> Vec<Part> {
        let mut parts = Vec::with_capacity(13);
        let mut add = |kind, center, radii| {
            parts.push(Part::new(camera, kind, center, radii));
        };
        let hx = self.head_x();
        let hz = self.head_z();
        let young = self.shape.young;
        let wave = self.pose.wave_phase_radians.sin() * self.pose.wave_strength.min(1.0);

        // Layered tail feathers, rounded floating body, and a short upright neck.
        add(PartKind::Plumage, [-0.80, 0.0, 0.09], [0.26, 0.25, 0.135]);
        add(PartKind::Plumage, [-0.91, 0.0, 0.17], [0.15, 0.185, 0.09]);
        add(PartKind::Plumage, [-0.18, 0.0, -0.045], [0.70, 0.40, 0.34]);
        add(PartKind::Plumage, [hx - 0.19, 0.0, hz - 0.26], [0.27, 0.225, 0.31]);
        for side in [-1.0, 1.0] {
            // Folded wings flex slightly with the original stroke phase.
            add(
                PartKind::Wing,
                [-0.18 + 0.018 * wave * side, side * 0.34, 0.045],
                [0.47, 0.13, 0.21],
            );
        }
        add(
            PartKind::Plumage,
            [hx, 0.0, hz],
            [0.32 + 0.035 * young, 0.29 + 0.035 * young, 0.32 + 0.04 * young],
        );

        // The two bill halves part during feeding. The neck lowers toward peas.
        let bx = hx + 0.36;
        let bz = hz - 0.065;
        add(
            PartKind::LowerBill,
            [bx - 0.015, 0.0, bz - 0.055 - self.dip() * 0.075],
            [0.245, 0.158, 0.065],
        );
        add(PartKind::UpperBill, [bx, 0.0, bz + 0.025], [0.26, 0.19, 0.076]);

        let eye_radius = (0.061 + 0.015 * young).max(1.15 / self.shape.radius);
        let eye_height = if self.pose.depth > 0.3 {
            (eye_radius * 0.27).max(0.5 / self.shape.radius)
        } else {
            eye_radius
        };
        for side in [-1.0, 1.0] {
            add(
                PartKind::Eye,
                [hx + 0.11, side * (0.27 + 0.025 * young), hz + 0.08],
                [eye_radius, 0.034, eye_height],
            );
            add(
                PartKind::Nostril,
                [bx + 0.065, side * 0.105, bz + 0.082],
                [0.022, 0.014, 0.013],
            );
        }

        parts
    }

    fn surface(&self, point: [f64; 3], pixel: [u32; 2]) -> SurfacePoint {
        let [x, y, z] = point;
        let width = self.shape.half_width(x);
        // Wrap language markings around the upright body so they turn with it.
        let lateral = y.atan2(z + 0.08) / std::f64::consts::PI;
        SurfacePoint {
            along_fraction: ((1.1 - x) / 2.16).clamp(0.0, 1.0),
            lateral_fraction: lateral.clamp(-1.0, 1.0),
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
        if patch.is_some()
            && wing.is_none()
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

    fn shade(
        &self,
        camera: Camera,
        parts: &[Part],
        screen: [f64; 2],
        pixel: [u32; 2],
    ) -> Option<[u8; 4]> {
        let origin = camera.ray_origin(screen[0], screen[1]);
        let (part, hit) = parts
            .iter()
            .filter_map(|part| part.hit(camera, screen, origin).map(|hit| (part, hit)))
            .max_by(|a, b| a.1.depth.total_cmp(&b.1.depth))?;
        let light = camera.lighting(hit.normal);
        let brightness = 0.41 + 0.57 * light;
        match part.kind {
            PartKind::Eye => {
                if self.pose.depth <= 0.3 && light > 0.91 {
                    Some(EYE_LIGHT)
                } else {
                    Some(EYE)
                }
            }
            PartKind::Nostril => Some(BILL[0]),
            PartKind::UpperBill => Some(choose_shade(&BILL, brightness, pixel)),
            PartKind::LowerBill => Some(choose_shade(&BILL, brightness - 0.20, pixel)),
            PartKind::Plumage => {
                let surface = self.surface(hit.point, pixel);
                Some(self.plumage(&surface, pixel, brightness, None))
            }
            PartKind::Wing => {
                let x = (hit.point[0] - part.center[0]) / part.radii[0];
                let z = (hit.point[2] - part.center[2]) / part.radii[2];
                let feather = (z + 0.3 * x).abs();
                let seam = x < -0.06 && (feather - 0.44).abs() < 0.09;
                let tip = ((1.0 - x) / 2.0).clamp(0.0, 1.0);
                let rim = (x * x + z * z).sqrt() * 0.8;
                let surface = self.surface(hit.point, pixel);
                let shade = brightness - 0.12 - if seam { 0.15 } else { 0.0 };
                Some(self.plumage(&surface, pixel, shade, Some(tip.max(rim))))
            }
        }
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

    // A little vertical bob; the camera keeps the duck upright while it yaws.
    center[1] += shape.radius * 0.025 * pose.wave_phase_radians.sin();
    for axis in 0..2 {
        let limit = (half[axis] - shape.radius * CLEARANCE - 2.0).max(0.0);
        center[axis] = center[axis].clamp(-limit, limit) + half[axis];
    }
    let camera = Camera::new(heading);
    let duck = DuckPose { shape, coat, pose };
    let parts = duck.parts(camera);
    let mut pixels = vec![[0; 4]; pond.pixel_count()];
    let reach = shape.radius * CLEARANCE;
    let first_x = (center[0] - reach).floor().max(0.0) as u32;
    let last_x = (center[0] + reach).ceil().min(f64::from(width)) as u32;
    let first_y = (center[1] - reach).floor().max(0.0) as u32;
    let last_y = (center[1] + reach).ceil().min(f64::from(height)) as u32;
    for py in first_y..last_y {
        for px in first_x..last_x {
            let screen = [
                (f64::from(px) + 0.5 - center[0]) / shape.radius,
                (f64::from(py) + 0.5 - center[1]) / shape.radius,
            ];
            if let Some(color) = duck.shade(camera, &parts, screen, [px, py]) {
                pixels[py as usize * width as usize + px as usize] = color;
            }
        }
    }
    paint_outline(pond, &mut pixels, coat.body_colors());

    if let Some(phase) = pose.feeding_phase {
        let projected = camera.project(duck.bill_tip());
        let mouth = [0, 1].map(|i| center[i] + shape.radius * projected[i]);
        let forward = camera.project([1.0, 0.0, 0.0]);
        let length = forward[0].hypot(forward[1]);
        let feeding_heading = forward.map(|component| component / length);
        paint_peas_and_ripples(pond, &mut pixels, mouth, feeding_heading, phase, shape.radius);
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
    fn side_camera_keeps_height_and_turns_the_bill_continuously() {
        let bill = [1.0, 0.0, 0.5];
        let right = Camera::new([1.0, 0.0]).project(bill);
        let left = Camera::new([-1.0, 0.0]).project(bill);
        let front = Camera::new([0.0, 1.0]).project(bill);
        let back = Camera::new([0.0, -1.0]).project(bill);
        assert_eq!(right[0], -left[0]);
        assert_eq!(right[1], left[1]);
        assert_eq!(front[0], 0.0);
        assert_eq!(back[0], 0.0);
        assert!(front[1] > back[1]);
        assert!(right[1] < 0.0);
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
