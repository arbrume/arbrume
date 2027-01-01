//! Stumps: a trunk that flares into buttresses, each running out into a root that dives
//! into the ground.

use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream, mix64};
use arbrume_core::species::Species;
use arbrume_texture::noise::smoothstep;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::FloorError;
use crate::fungi::Colony;
use crate::levels::{Levels, Model};
use crate::moss::{Bed, cover};
use crate::paint::Skins;
use crate::shell::Shell;
use crate::wood::{Cut, End, Timber, bark_loss, peel};
use arbrume_core::noise3::fbm3;

/// Columns of the dense surface.
const COLUMNS: usize = 210;
const ROOTS: Stream = Stream::custom(0x64);

/// Parameters of a stump.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StumpParams {
    /// Radius of the trunk above its flare, in meters, from 0.04 to 2.
    pub radius: f32,
    /// Height of the cut above the ground, in meters, from 0.05 to 4.
    pub height: f32,
    /// Sawn or snapped.
    pub top: Cut,
    /// Number of large roots, from 0 to 9.
    pub roots: u32,
    /// How far the roots run before they dive, in radii of the trunk, from 0 to 4.
    pub spread: f32,
    /// From a fresh cut at 0 to a rotten stump without bark at 1.
    pub decay: f32,
    /// How much of it moss covers, in `[0, 1]`.
    pub moss: f32,
    /// How many mushrooms grow on it, in `[0, 1]`; the seed chooses their kinds.
    pub fungi: f32,
    /// Seed of the shape.
    pub seed: u64,
}

impl Default for StumpParams {
    fn default() -> Self {
        Self {
            radius: 0.28,
            height: 0.5,
            top: Cut::Sawn,
            roots: 5,
            spread: 2.0,
            decay: 0.35,
            moss: 0.4,
            fungi: 0.0,
            seed: 1,
        }
    }
}

impl StumpParams {
    /// Checks every field.
    ///
    /// # Errors
    ///
    /// Returns the first field out of its range.
    pub fn validate(&self) -> Result<(), FloorError> {
        crate::check("radius", self.radius, 0.04, 2.0)?;
        crate::check("height", self.height, 0.05, 4.0)?;
        crate::check("roots", self.roots as f32, 0.0, 9.0)?;
        crate::check("spread", self.spread, 0.0, 4.0)?;
        crate::check("decay", self.decay, 0.0, 1.0)?;
        crate::check("moss", self.moss, 0.0, 1.0)?;
        crate::check("fungi", self.fungi, 0.0, 1.0)
    }

    /// The levels made by default.
    #[must_use]
    pub fn levels(&self) -> Levels {
        let factor = (0.35 + 2.4 * self.radius).clamp(0.4, 1.0);
        Levels::new(&[12_000, 3000, 600])
            .scaled(factor)
            .with_fungi(self.fungi)
    }
}

/// One buttress and its root.
#[derive(Debug, Clone, Copy)]
struct Root {
    angle: f32,
    /// How far it runs, in radii.
    reach: f32,
    width: f32,
    /// How much it turns on its way.
    bend: f32,
}

struct Form<'a> {
    params: &'a StumpParams,
    roots: Vec<Root>,
    /// Height of the flare, in radii.
    flare: f32,
    seed: u64,
    end: End,
}

impl<'a> Form<'a> {
    fn new(params: &'a StumpParams) -> Self {
        let mut rng = Rng::new(params.seed, 0, ROOTS);
        let turn = rng.angle();
        let count = params.roots;
        let roots = (0..count)
            .map(|i| Root {
                angle: turn
                    + (i as f32 + rng.range(-0.28, 0.28)) / count as f32 * std::f32::consts::TAU,
                reach: params.spread * rng.range(0.55, 1.15),
                width: rng.range(0.30, 0.46),
                bend: rng.range(-0.16, 0.16),
            })
            .collect();
        let seed = mix64(params.seed ^ 0x57);
        Self {
            params,
            roots,
            flare: rng.range(1.1, 1.6),
            seed,
            end: End {
                center: Vec3::Y * params.height,
                right: Vec3::X,
                up: Vec3::Z,
                out: Vec3::Y,
                radius: params.radius,
                cut: params.top,
                decay: params.decay,
                felled: true,
                rings: if params.top == Cut::Snapped { 58 } else { 34 },
                seed,
            },
        }
    }

    /// Distance to the axis, in radii, and turn around it, at height `y` in radii.
    fn section(&self, angle: f32, y: f32) -> (f32, f32) {
        let up = (1.0 - y / self.flare).clamp(0.0, 1.0).det_powf(2.7);
        // Under the ground a root goes down rather than out.
        let run = if y < 0.0 {
            1.0 + 0.10 * (-y).min(1.0)
        } else {
            up
        };
        let (mut sum, mut twist) = (0.0, 0.0);
        for root in &self.roots {
            let reach = root.reach * run;
            let away = (angle - root.angle + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let half = root.width / (1.0 + 0.8 * reach) + 0.02;
            let lobe = (-(away / half) * (away / half)).det_exp();
            sum += (reach * lobe).det_powi(3);
            twist += root.bend * lobe * reach;
        }
        (1.0 + 0.14 * run + sum.det_cbrt(), twist)
    }

    /// Radius of the rim by angle, in meters.
    fn rim(&self, angle: f32) -> f32 {
        self.params.radius
            * self
                .section(angle, self.params.height / self.params.radius)
                .0
    }

    /// Angles of the columns, closer together on the roots.
    fn columns(&self, count: usize) -> Vec<f32> {
        let bins = 1440;
        let density = |angle: f32| {
            let near = self.roots.iter().map(|root| {
                let away = (angle - root.angle + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                2.6 * (-(away / 0.20) * (away / 0.20)).det_exp()
            });
            1.0 + near.sum::<f32>()
        };
        let angle = |bin: usize| bin as f32 / bins as f32 * std::f32::consts::TAU;
        let total: f32 = (0..bins).map(|b| density(angle(b))).sum();
        let (mut out, mut sum) = (Vec::with_capacity(count), 0.0);
        for bin in 0..bins {
            if sum >= out.len() as f32 * total / count as f32 && out.len() < count {
                out.push(angle(bin));
            }
            sum += density(angle(bin));
        }
        out
    }

    /// The outside of the bark.
    fn side(&self, period: f32) -> Shell {
        let r = self.params.radius;
        let angles = self.columns(COLUMNS);
        let rows = 92;
        let depth = -0.9 * r;
        let mut shell = Shell::tube(rows, angles.len(), |i, j| {
            let angle = angles[j % angles.len()];
            let (sin, cos) = angle.det_sin_cos();
            let rim = Vec2::new(cos, sin) * self.rim(angle);
            let top = self.params.height + self.end.height(rim * 0.985);
            let t = (i as f32 - 1.0) / (rows as f32 - 1.0);
            // The first row turns in under the end, so that no gap shows at the rim.
            let (y, scale) = if i == 0 {
                (top - 0.10 * r, 0.9)
            } else if t < 0.86 {
                (top * (1.0 - t / 0.86).det_powf(1.5), 1.0)
            } else {
                (depth * (t - 0.86) / 0.14, 1.0)
            };
            let (out, twist) = self.section(angle, y / r);
            let (sin, cos) = (angle + twist).det_sin_cos();
            let p = Vec3::new(cos * out * r, y, sin * out * r);
            let lumps = 0.05 * fbm3(p / r * 1.7, 3, self.seed ^ 1)
                + 0.018 * fbm3(p / r * 7.0, 3, self.seed ^ 2);
            let p = Vec3::new(p.x, 0.0, p.z) * (1.0 + lumps) * scale + Vec3::Y * y;
            let turn = angle / std::f32::consts::TAU + if j == angles.len() { 1.0 } else { 0.0 };
            let along = (self.params.height - y).max(0.0) + (out - 1.0) * r;
            (p, Vec2::new(turn * period, along), Vec3::ONE)
        });
        shell.shade();
        // The rim is peeled sideways like the rest, not down.
        let wide = COLUMNS + 1;
        shell.copy_normals(2 * wide, wide..2 * wide);
        shell.copy_normals(2 * wide, 0..wide);
        self.stain(&mut shell);
        shell
    }

    /// Damp at the foot, dark in the folds, faded by decay.
    fn stain(&self, shell: &mut Shell) {
        let decay = self.params.decay;
        for v in 0..shell.pos.len() {
            let p = shell.pos[v];
            let cloud = fbm3(p * 3.0, 4, self.seed ^ 5);
            let foot = 1.0 - smoothstep(0.0, 0.08 + 0.05 * cloud, p.y);
            let tone = 0.86 + 0.2 * cloud - 0.18 * decay;
            let soil = Vec3::new(0.62, 0.55, 0.46);
            let color = tone * Vec3::ONE.lerp(soil, foot);
            shell.tint[v] = color.clamp(Vec3::ZERO, Vec3::ONE);
        }
    }
}

/// The surfaces of a stump of `species`.
pub fn model(params: &StumpParams, species: &Species, skins: &Skins) -> Result<Model, FloorError> {
    let timber = Timber::new(species, skins)?;
    let form = Form::new(params);
    let r = params.radius;
    let outer = form.side(timber.period(r));
    let lost: Vec<f32> = outer
        .pos
        .iter()
        .map(|p| {
            // Bark holds longest near the ground.
            let bias = 0.30 * smoothstep(0.1, 1.0, p.y / params.height) - 0.12;
            bark_loss(*p, r, params.decay, bias, form.seed)
        })
        .collect();
    let thick = 0.010 + 0.045 * r;
    let mut model = Model::default();
    let host = peel(&mut model, &outer, &lost, thick, (&timber, params.decay));
    let ring = COLUMNS + 1..2 * COLUMNS + 1;
    let rim = form.end.rim(&host.pos[ring.clone()]);
    let full = form.end.rim(&outer.pos[ring]);
    form.end.add(&mut model, &timber, rim, full);
    let mut bed = Bed::new(params.moss, 2.0 * r, params.seed);
    bed.thickness *= 1.0 + 0.4 * params.decay;
    bed.tufts = 1100;
    let on: Vec<usize> = (0..model.layers.len() - 1).collect();
    cover(&mut model, &host, &on, &bed, skins);
    let top = model.layers[on.len()].shell.clone();
    bed.amount *= 0.35 + 0.65 * params.decay;
    cover(&mut model, &top, &[on.len()], &bed, skins);
    let colony = Colony {
        amount: params.fungi,
        radius: r,
        lying: false,
        seed: form.seed ^ 0xF6,
    };
    colony.settle(&mut model, &host, skins);
    Ok(model)
}
