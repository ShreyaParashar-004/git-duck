//! Original duck artwork for the same contribution-driven animation pipeline.

use std::f64::consts::TAU;

use crate::behavior::Behavior;
use crate::coat::KoiBody;
use crate::koi::{KoiDevelopment, YOUNG_SHAPE_CONTRIBUTIONS, calculate_growth_fraction};
use crate::motion::{STILL_POSE, SwimPose};
use crate::pond::PondSize;

use super::KoiFrame;
use super::shading::choose_shade;

const CLEARANCE: f64 = 1.35;
const PLUMAGE: [[u8; 4]; 4] = [
    [139, 137, 134, 255],
    [185, 183, 180, 255],
    [228, 227, 223, 255],
    [255, 254, 250, 255],
];
const OUTLINE: [u8; 4] = [55, 52, 48, 255];
const WATER: [u8; 4] = [112, 178, 192, 255];
const WATER_LIGHT: [u8; 4] = [172, 219, 224, 255];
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
            radius: 31.0 + 33.0 * growth,
            young: 1.0 - (growth / adult).min(1.0),
        }
    }
}

/// Render the duck in a centered, still pose. The palette is always duck white,
/// regardless of the historical koi body argument.
pub fn render_duck_in(
    development: &KoiDevelopment,
    _body: KoiBody,
    pond: PondSize,
) -> KoiFrame {
    let shape = DuckShape::new(development);
    render_duck(pond, shape, &STILL_POSE, [0.0, 0.0], [1.0, 0.0], 0.0)
}

/// A lively duck routine. Contribution activity governs the pace and feeding,
/// rather than selecting just one motion for the entire day.
pub struct DuckSwimLoop {
    shape: DuckShape,
    pond: PondSize,
    behavior: Behavior,
}

impl DuckSwimLoop {
    /// Prepare the account's daily animation.
    pub fn new(
        development: &KoiDevelopment,
        _body: KoiBody,
        behavior: Behavior,
        pond: PondSize,
    ) -> Self {
        Self {
            shape: DuckShape::new(development),
            pond,
            behavior,
        }
    }

    /// The loop lasts 10–14 seconds, according to recent contribution activity.
    pub fn frame_count(&self) -> u32 {
        match self.behavior {
            Behavior::DeepRest => 210,
            Behavior::Rest | Behavior::SurfaceFeeding => 180,
            Behavior::Cruise => 165,
            Behavior::Dart => 150,
        }
    }

    /// Render one frame, including swimming, a 360-degree spin, and head-first
    /// dunking in every behavior. Wrap seamlessly at the loop length.
    pub fn render_frame(&self, index: u32) -> KoiFrame {
        let phase = f64::from(index % self.frame_count()) / f64::from(self.frame_count());
        let routine = routine_at(phase, self.pond, self.shape, self.behavior);
        render_duck(
            self.pond,
            self.shape,
            &routine.pose,
            routine.center,
            routine.heading,
            routine.dunk,
        )
    }
}

struct Routine {
    pose: SwimPose,
    center: [f64; 2],
    heading: [f64; 2],
    dunk: f64,
}

fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn routine_at(phase: f64, pond: PondSize, shape: DuckShape, behavior: Behavior) -> Routine {
    let phase = phase.rem_euclid(1.0);
    let half = [
        f64::from(pond.width_pixels()) / 2.0,
        f64::from(pond.height_pixels()) / 2.0,
    ];
    let room = half.map(|side| (side - shape.radius * CLEARANCE - 8.0).max(0.0));
    let rx = room[0] * 0.88;
    let ry = room[1] * 0.58;
    let point = |angle: f64| [rx * angle.cos(), ry * angle.sin()];
    let tangent = |angle: f64| {
        let direct = [-rx * angle.sin(), ry * angle.cos()];
        let length = direct[0].hypot(direct[1]);
        if length > 1e-9 {
            direct.map(|component| component / length)
        } else {
            [1.0, 0.0]
        }
    };

    let mut pose = STILL_POSE;
    pose.wave_phase_radians = phase * TAU * 20.0;
    pose.wave_strength = match behavior {
        Behavior::DeepRest => 0.40,
        Behavior::Rest => 0.55,
        Behavior::SurfaceFeeding => 0.70,
        Behavior::Cruise => 0.85,
        Behavior::Dart => 1.0,
    };
    pose.depth = 0.0;
    pose.feeding_phase = None;
    pose.mouth_opening = 0.0;

    // Swim along half an oval, pause and spin, then swim the other half.
    let pi = std::f64::consts::PI;
    let (center, heading, dunk) = if phase < 0.30 {
        let angle = -pi / 2.0 + pi * ease(phase / 0.30);
        (point(angle), tangent(angle), 0.0)
    } else if phase < 0.48 {
        let progress = (phase - 0.30) / 0.18;
        let turn = TAU * ease(progress);
        let yaw = pi + turn;
        let base = point(pi / 2.0);
        let wobble = shape.radius * 0.11;
        (
            [
                base[0] + wobble * turn.sin(),
                base[1] - wobble * 0.45 * (1.0 - turn.cos()),
            ],
            [yaw.cos(), yaw.sin()],
            0.0,
        )
    } else if phase < 0.78 {
        let angle = pi / 2.0 + pi * ease((phase - 0.48) / 0.30);
        (point(angle), tangent(angle), 0.0)
    } else {
        // Two gentle head-first dives, leaving the tail and orange feet above
        // the water for a moment, then return to the starting swim pose.
        let progress = (phase - 0.78) / 0.22;
        let dunk = (TAU * progress).sin().powi(2);
        if behavior == Behavior::SurfaceFeeding {
            pose.feeding_phase = Some((progress * 2.0).fract());
            pose.mouth_opening = dunk;
        }
        (point(-pi / 2.0), [1.0, 0.0], dunk)
    };

    Routine {
        pose,
        center,
        heading,
        dunk,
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

    fn pitched(self, pitch: f64) -> Self {
        let (sin, cos) = pitch.sin_cos();
        let rotate = |axis: [f64; 3]| {
            [cos * axis[0] - sin * axis[2], axis[1], sin * axis[0] + cos * axis[2]]
        };
        Self {
            right: rotate(self.right),
            down: rotate(self.down),
            near: rotate(self.near),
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
    Foot,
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
    pose: &'a SwimPose,
    dunk: f64,
    pitch: f64,
}

impl DuckPose<'_> {
    fn head_x(&self) -> f64 {
        0.40 + 0.08 * self.dip()
    }

    fn head_z(&self) -> f64 {
        0.52 - 0.18 * self.dip()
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
        let mut parts = Vec::with_capacity(17);
        let mut add = |kind, center, radii| {
            parts.push(Part::new(camera, kind, center, radii));
        };
        let hx = self.head_x();
        let hz = self.head_z();
        let young = self.shape.young;
        let wave = self.pose.wave_phase_radians.sin() * self.pose.wave_strength.min(1.0);

        // Amber webbed paddles, tucked under the body while swimming.
        // The feet become gently visible as the tail lifts during a dunk.
        for side in [-1.0, 1.0] {
            let kick = wave * side * 0.07;
            add(
                PartKind::Foot,
                [-0.53 + kick, side * 0.24, -0.28 + 0.07 * self.dunk],
                [0.18, 0.095, 0.070],
            );
            add(
                PartKind::Foot,
                [-0.64 + kick, side * 0.27, -0.28 + 0.07 * self.dunk],
                [0.12, 0.12, 0.065],
            );
        }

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
        let eye_height = eye_radius;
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
        let brightness = 0.48 + 0.51 * light;
        // The submerged bill/head/body fade from view as the duck tips forward.
        let world_z = self.pitch.cos() * hit.point[2] - self.pitch.sin() * hit.point[0];
        if world_z < -1.5 + 1.4 * self.dunk {
            return None;
        }
        match part.kind {
            PartKind::Eye => {
                if light > 0.91 {
                    Some(EYE_LIGHT)
                } else {
                    Some(EYE)
                }
            }
            PartKind::Nostril => Some(BILL[0]),
            PartKind::UpperBill => Some(choose_shade(&BILL, brightness, pixel)),
            PartKind::LowerBill => Some(choose_shade(&BILL, brightness - 0.20, pixel)),
            PartKind::Foot => Some(choose_shade(&BILL, brightness - 0.12, pixel)),
            PartKind::Plumage => Some(choose_shade(&PLUMAGE, brightness, pixel)),
            PartKind::Wing => {
                let x = (hit.point[0] - part.center[0]) / part.radii[0];
                let z = (hit.point[2] - part.center[2]) / part.radii[2];
                let feather = (z + 0.3 * x).abs();
                let seam = x < -0.06 && (feather - 0.44).abs() < 0.09;
                let shade = brightness - 0.12 - if seam { 0.15 } else { 0.0 };
                Some(choose_shade(&PLUMAGE, shade, pixel))
            }
        }
    }
}

fn render_duck(
    pond: PondSize,
    shape: DuckShape,
    pose: &SwimPose,
    mut center: [f64; 2],
    heading: [f64; 2],
    dunk: f64,
) -> KoiFrame {
    let width = pond.width_pixels();
    let height = pond.height_pixels();
    let half = [f64::from(width) / 2.0, f64::from(height) / 2.0];

    // A little vertical bob; the camera keeps the duck upright while it yaws.
    center[1] += shape.radius * (0.025 * pose.wave_phase_radians.sin() + 0.08 * dunk);
    for axis in 0..2 {
        let limit = (half[axis] - shape.radius * CLEARANCE - 2.0).max(0.0);
        center[axis] = center[axis].clamp(-limit, limit) + half[axis];
    }
    let pitch = 1.08 * dunk;
    let camera = Camera::new(heading).pitched(pitch);
    let duck = DuckPose {
        shape,
        pose,
        dunk,
        pitch,
    };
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
    outline_duck(pond, &mut pixels);
    paint_motion_water(pond, &mut pixels, center, heading, shape.radius, pose.wave_phase_radians, dunk);

    if let Some(phase) = pose.feeding_phase {
        let projected = camera.project(duck.bill_tip());
        let mouth = [
            center[0] + shape.radius * projected[0],
            center[1] + shape.radius * 0.25,
        ];
        let forward = Camera::new(heading).project([1.0, 0.0, 0.0]);
        let length = forward[0].hypot(forward[1]);
        let feeding_heading = forward.map(|component| component / length);
        paint_peas_and_ripples(pond, &mut pixels, mouth, feeding_heading, phase, shape.radius);
    }

    // Composite the pond underneath the duck, its outline, ripples and peas.
    paint_pond(pond, &mut pixels);

    KoiFrame {
        pond_size: pond,
        rgba_pixels: pixels,
    }
}

// A few floating washes of water, not a closed pond outline. All outer pixels
// are fully transparent, so the picture blends into a GitHub README.
const POND_DEEP: [u8; 4] = [38, 88, 108, 255];
const POND_MID: [u8; 4] = [45, 105, 124, 255];
const POND_LIGHT: [u8; 4] = [58, 125, 141, 255];
const POND_GLINT: [u8; 4] = [91, 155, 169, 255];
const LEAF_DARK: [u8; 4] = [37, 81, 63, 255];
const LEAF_LIGHT: [u8; 4] = [82, 137, 76, 255];
const LEAF_VEIN: [u8; 4] = [108, 160, 91, 255];
const FLOWER: [u8; 4] = [240, 173, 189, 255];
const FLOWER_LIGHT: [u8; 4] = [255, 223, 208, 255];

// Each brush stroke is a tapered horizontal ribbon with a bowed centerline.
// Its coordinates are normalized so the composition adapts to the canvas.
const WATER_STROKES: [(f64, f64, f64, f64, f64, f64, [u8; 4]); 13] = [
    (0.42, 0.43, 0.37, 0.084, 0.035, 0.024, POND_DEEP),
    (0.61, 0.54, 0.33, 0.100, -0.045, -0.018, POND_DEEP),
    (0.27, 0.52, 0.20, 0.072, 0.030, -0.020, POND_MID),
    (0.62, 0.36, 0.24, 0.062, 0.023, 0.018, POND_MID),
    (0.52, 0.65, 0.31, 0.063, -0.022, 0.020, POND_MID),
    (0.80, 0.60, 0.15, 0.047, -0.020, 0.016, POND_LIGHT),
    (0.23, 0.32, 0.13, 0.044, 0.013, -0.013, POND_LIGHT),
    (0.36, 0.26, 0.15, 0.010, 0.013, 0.009, POND_LIGHT),
    (0.73, 0.27, 0.12, 0.011, -0.010, 0.008, POND_LIGHT),
    (0.12, 0.61, 0.065, 0.012, -0.012, -0.008, POND_LIGHT),
    (0.27, 0.73, 0.12, 0.013, 0.013, -0.005, POND_LIGHT),
    (0.65, 0.76, 0.16, 0.013, -0.012, 0.008, POND_LIGHT),
    (0.89, 0.48, 0.065, 0.012, 0.016, -0.008, POND_LIGHT),
];

fn pond_scene_color(pond: PondSize, x: u32, y: u32) -> Option<[u8; 4]> {
    let w = f64::from(pond.width_pixels());
    let h = f64::from(pond.height_pixels());
    if x < 2 || y < 2 || x + 2 >= pond.width_pixels() || y + 2 >= pond.height_pixels() {
        return None;
    }
    let px = f64::from(x) + 0.5;
    let py = f64::from(y) + 0.5;
    let nx = px / w;
    let ny = py / h;

    // Floating lily pads are small accents, not part of an enclosing bank.
    for (cx, cy, r, blossom) in [
        (0.16, 0.34, 14.0, true),
        (0.19, 0.29, 9.0, false),
        (0.21, 0.36, 11.0, false),
        (0.83, 0.64, 14.0, true),
        (0.80, 0.69, 10.0, false),
        (0.86, 0.59, 8.0, false),
    ] {
        let dx = (px - w * cx) / r;
        let dy = (py - h * cy) / (r * 0.53);
        let d = dx * dx + dy * dy;
        let notch = dx > 0.0 && dy.abs() < dx * 0.28;
        if d <= 1.0 && !notch {
            if blossom && dx.abs() < 0.23 && (dy + 0.20).abs() < 0.45 {
                return Some(if dy < -0.20 { FLOWER_LIGHT } else { FLOWER });
            }
            return Some(if d > 0.77 {
                LEAF_DARK
            } else if dy.abs() < 0.10 && dx < 0.0 {
                LEAF_VEIN
            } else {
                LEAF_LIGHT
            });
        }
    }

    // Overlapping paint-like water bands and detached strokes. Transparent gaps
    // remain even within the scene instead of one solid enclosing silhouette.
    let mut background = None;
    for (cx, cy, rx, ry, bow, slant, color) in WATER_STROKES {
        let u = (nx - cx) / rx;
        if u.abs() >= 1.0 {
            continue;
        }
        let curve = bow * (u * u - 0.3) + slant * u;
        let v = (ny - cy - curve) / ry;
        if v * v + u.powi(6) <= 1.0 {
            background = Some(color);
        }
    }
    let color = background?;
    // Only a handful of glints: enough to suggest water without a noisy grid.
    let row = y / 17;
    let streak = (x + row * 23 + (row * row * 7) % 43) % 89;
    if y % 17 == 0 && streak < 7 + (row * 5) % 12 {
        Some(POND_GLINT)
    } else {
        Some(color)
    }
}

fn paint_pond(pond: PondSize, pixels: &mut [[u8; 4]]) {
    let width = pond.width_pixels();
    for (index, pixel) in pixels.iter_mut().enumerate() {
        if pixel[3] == 0 {
            let x = index as u32 % width;
            let y = index as u32 / width;
            if let Some(background) = pond_scene_color(pond, x, y) {
                *pixel = background;
            }
        }
    }
}

fn outline_duck(pond: PondSize, pixels: &mut [[u8; 4]]) {
    let original = pixels.to_vec();
    let w = pond.width_pixels() as usize;
    let h = pond.height_pixels() as usize;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if original[i][3] == 0
                && [i - 1, i + 1, i - w, i + w]
                    .iter()
                    .any(|&neighbour| original[neighbour][3] != 0)
            {
                pixels[i] = OUTLINE;
            }
        }
    }
}

fn water_pixel(pond: PondSize, pixels: &mut [[u8; 4]], x: f64, y: f64, color: [u8; 4]) {
    let x = x.floor() as i64;
    let y = y.floor() as i64;
    let width = i64::from(pond.width_pixels());
    let height = i64::from(pond.height_pixels());
    if x > 0 && y > 0 && x < width - 1 && y < height - 1 {
        let i = (y * width + x) as usize;
        if pixels[i][3] == 0 {
            pixels[i] = color;
        }
    }
}

fn paint_motion_water(
    pond: PondSize,
    pixels: &mut [[u8; 4]],
    center: [f64; 2],
    heading: [f64; 2],
    radius: f64,
    wave: f64,
    dunk: f64,
) {
    let water_y = center[1] + radius * 0.24;
    let phase = (wave / TAU).rem_euclid(1.0);

    // Small, trailing ripple arcs make motion visible even on a transparent pond.
    for ring in 0..2 {
        let life = (phase + f64::from(ring) * 0.5).fract();
        let reach = radius * (0.64 + life * 0.29);
        for step in 0..90 {
            let angle = f64::from(step) * TAU / 90.0;
            let point = [angle.cos() * reach, angle.sin() * reach * 0.34];
            let behind = heading[0] * point[0] + heading[1] * point[1] < -radius * 0.12;
            if (behind || dunk > 0.12) && (life < 0.55 || step % 3 != 0) {
                water_pixel(pond, pixels, center[0] + point[0], water_y + point[1], WATER);
            }
        }
    }

    // Short droplets beside the point where the beak enters the water.
    if dunk > 0.18 {
        let splash = (dunk * std::f64::consts::PI).sin().max(0.0);
        let mouth_x = center[0] + heading[0] * radius * 0.60;
        for drop in 0..7 {
            let spread = f64::from(drop) - 3.0;
            let x = mouth_x + spread * radius * (0.07 + 0.12 * splash);
            let y = water_y - radius * splash * (0.14 + 0.24 * (1.0 - spread.abs() / 4.0));
            water_pixel(pond, pixels, x, y, WATER_LIGHT);
            water_pixel(pond, pixels, x, y + 1.0, WATER);
        }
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
                WATER,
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
    fn even_a_resting_duck_swims_turns_and_dunks() {
        let pond = PondSize::default();
        let shape = DuckShape::new(&fixture());
        for behavior in Behavior::ALL {
            let start = routine_at(0.0, pond, shape, behavior);
            let swim = routine_at(0.15, pond, shape, behavior);
            let spin = routine_at(0.39, pond, shape, behavior);
            let dunk = routine_at(0.835, pond, shape, behavior);
            assert!(swim.center[0] > start.center[0] + 10.0);
            assert!(spin.heading[0] > 0.9);
            assert!(dunk.dunk > 0.95);
            assert_eq!(dunk.pose.feeding_phase.is_some(), behavior == Behavior::SurfaceFeeding);
        }
    }

    #[test]
    fn duck_plumage_does_not_use_language_pigments() {
        let development = fixture();
        let frame = render_duck_in(&development, KoiBody::Gold, PondSize::default());
        assert!(frame.rgba_pixels.iter().any(|color| PLUMAGE.contains(color)));
        let width = frame.pond_size.width_pixels();
        for (i, color) in frame.rgba_pixels.into_iter().enumerate() {
            let background = pond_scene_color(frame.pond_size, i as u32 % width, i as u32 / width);
            assert!(color[3] == 0 || background == Some(color) || PLUMAGE.contains(&color)
                || BILL.contains(&color)
                || [OUTLINE, EYE, EYE_LIGHT, WATER, WATER_LIGHT].contains(&color));
        }
    }

    #[test]
    fn duck_grows_and_is_deterministic() {
        let mut development = fixture();
        development.total_contributions = 0;
        let young = render_duck_in(&development, KoiBody::White, PondSize::default());
        development.total_contributions = MAX_GROWTH_CONTRIBUTIONS;
        let adult = render_duck_in(&development, KoiBody::White, PondSize::default());
        let area = |frame: &KoiFrame| frame.rgba_pixels.iter().filter(|p| PLUMAGE.contains(p)).count();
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
    fn abstract_pond_has_visible_water_and_transparent_corners() {
        let pond: PondSize = "640x256".parse().unwrap();
        let frame = render_duck_in(&fixture(), KoiBody::White, pond);
        assert!(frame.rgba_pixels.iter().any(|p| *p == POND_DEEP));
        assert!(frame.rgba_pixels.iter().any(|p| *p == POND_LIGHT));
        assert!(frame.rgba_pixels.iter().any(|p| *p == LEAF_LIGHT));
        assert_eq!(frame.rgba_pixels[0][3], 0);
    }

    #[test]
    fn surface_feeding_contains_peas() {
        let development = fixture();
        let loop_ = DuckSwimLoop::new(&development, KoiBody::White, Behavior::SurfaceFeeding, PondSize::default());
        assert!((0..loop_.frame_count()).any(|index| loop_.render_frame(index).rgba_pixels.iter().any(|p| PEA.contains(p))));
    }
}
