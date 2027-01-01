//! From dense surfaces to a chain of levels: simplification of all surfaces together,
//! texture coordinates, occlusion and the impostor.

use std::sync::Arc;
use std::time::{Duration, Instant};

use arbrume_core::math::DetMath;
use arbrume_core::mesh::{Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_gen::{ImpostorLayout, LodKind, LodMesh};
use arbrume_lod::{ImpostorOptions, bake_impostor};
use arbrume_mesh::MeshOptions;
use arbrume_texture::{Image, decode_image};
use glam::{Vec2, Vec3};

use crate::light::Shade;
use crate::paint::Paint;
use crate::shell::{Shell, smooth_normals};
use crate::simplify::Simplifier;
use crate::unwrap::Flat;
use arbrume_core::noise3::{bits, hash3};

/// A level of fewer triangles than this is coarse: it has no moss of its own, nor cards.
pub const COARSE: usize = 1000;

/// Triangles of the mesh levels and the impostor at the end of the chain.
#[derive(Debug, Clone, PartialEq)]
pub struct Levels {
    /// Triangles at most of each mesh level, the finest first. A level stops above its
    /// number when the shape allows no less.
    pub triangles: Vec<usize>,
    /// The octahedral impostor added as the last level.
    pub impostor: Option<ImpostorOptions>,
}

impl Levels {
    /// Mesh levels of these numbers of triangles, and an impostor of 8 by 8 frames.
    #[must_use]
    pub fn new(triangles: &[usize]) -> Self {
        Self {
            triangles: triangles.to_vec(),
            impostor: Some(ImpostorOptions::default()),
        }
    }

    /// The same without the impostor.
    #[must_use]
    pub fn meshes_only(self) -> Self {
        Self {
            impostor: None,
            ..self
        }
    }

    /// The same with room for mushrooms, `amount` from 0 to 1, in the two finest levels.
    pub(crate) fn with_fungi(mut self, amount: f32) -> Self {
        for (budget, most) in self.triangles.iter_mut().zip([3500.0, 800.0]) {
            *budget += (most * amount) as usize;
        }
        self
    }

    /// The triangles scaled by `factor`, at least 60.
    pub(crate) fn scaled(self, factor: f32) -> Self {
        let scale = |n: usize| ((n as f32 * factor) as usize).max(60);
        Self {
            triangles: self.triangles.into_iter().map(scale).collect(),
            ..self
        }
    }
}

/// How the texture coordinates of a layer are finished.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mapping {
    /// As they are: the coordinates of an image.
    Fixed,
    /// Relaxed, then divided by the size of the tile in meters. Along a trunk the repeats
    /// around are a whole number already.
    Relaxed { tile: [f32; 2] },
}

/// One surface with its material.
#[derive(Debug, Clone)]
pub struct Layer {
    pub shell: Shell,
    pub paint: Arc<Paint>,
    pub mapping: Mapping,
    /// Importance of its shape when triangles are shared out.
    pub weight: f32,
    /// For moss, its height above the surface it lies on, over its full thickness; it ends
    /// where this passes zero. Empty for a surface of its own.
    pub cover: Vec<f32>,
    /// Fewest triangles of a level that shows this layer.
    pub least: usize,
    /// The moss lying on this layer, for the levels where it has no surface of its own.
    pub veil: Option<Veil>,
}

impl Layer {
    pub fn new(shell: Shell, paint: Arc<Paint>, mapping: Mapping) -> Self {
        Self {
            shell,
            paint,
            mapping,
            weight: 1.0,
            cover: Vec::new(),
            least: 0,
            veil: None,
        }
    }
}

/// Moss as a coarse level shows it: triangles of the layer below wear its paint.
#[derive(Debug, Clone)]
pub struct Veil {
    pub paint: Arc<Paint>,
    /// Side of its tile, in meters.
    pub tile: f32,
    /// How much of each vertex it covers, in `[0, 1]`.
    pub share: Vec<f32>,
    /// Colour factor towards the paint of the layer, where it covers part of a triangle.
    pub tint: Vec3,
}

/// An alpha-masked card: two triangles standing on a surface.
#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub foot: Vec3,
    pub normal: Vec3,
    /// Half the width, along the foot.
    pub side: Vec3,
    /// From the foot to the top.
    pub up: Vec3,
    /// Texture rectangle: left, top, right, bottom.
    pub cell: [f32; 4],
    pub tint: Vec3,
}

/// The line where `height` passes zero across a triangle.
fn contour(places: [Vec3; 3], height: [f32; 3]) -> Option<(Vec3, Vec3)> {
    let mut ends = [0, 1, 2].into_iter().filter_map(|i| {
        let j = (i + 1) % 3;
        let crosses = (height[i] > 0.0) != (height[j] > 0.0);
        let t = height[i] / (height[i] - height[j]);
        crosses.then(|| places[i].lerp(places[j], t))
    });
    Some((ends.next()?, ends.next()?))
}

/// Cards of one material; coarser levels keep the first of them, enlarged.
#[derive(Debug, Clone)]
pub struct Carpet {
    /// Width of the ragged edge of the moss, in meters.
    pub fringe: f32,
    pub shoots: Vec<Card>,
    pub paint: Arc<Paint>,
}

/// Everything a thing is made of.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub layers: Vec<Layer>,
    pub carpet: Option<Carpet>,
}

/// The surfaces of a model in one vertex list.
struct Joined {
    shell: Shell,
    /// First vertex of each layer, and the end.
    starts: Vec<u32>,
}

impl Joined {
    fn new(layers: &[Layer]) -> Self {
        let mut shell = Shell::default();
        let mut starts = Vec::with_capacity(layers.len() + 1);
        for layer in layers {
            starts.push(shell.pos.len() as u32);
            shell.append(&layer.shell);
        }
        starts.push(shell.pos.len() as u32);
        Self { shell, starts }
    }

    /// Total area of `tris`.
    fn area(&self, tris: &[[u32; 3]]) -> f32 {
        let own = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|v| self.shell.pos[v as usize]);
            0.5 * (b - a).cross(c - a).length()
        };
        tris.iter().map(own).sum()
    }

    /// The layer that vertex `v` belongs to.
    fn layer(&self, v: u32) -> usize {
        self.starts.partition_point(|s| *s <= v) - 1
    }

    /// The triangles of layer `k` among `tris`.
    fn of(&self, k: usize, tris: &[[u32; 3]]) -> Vec<[u32; 3]> {
        let range = self.starts[k]..self.starts[k + 1];
        let own = tris.iter().filter(|t| range.contains(&t[0]));
        own.copied().collect()
    }
}

/// Adds the triangles of `more` to `buffers`.
fn join(buffers: &mut MeshBuffers, more: MeshBuffers) {
    let base = buffers.positions.len() as u32;
    buffers.positions.extend(more.positions);
    buffers.normals.extend(more.normals);
    buffers.uvs.extend(more.uvs);
    buffers.colors.extend(more.colors);
    buffers
        .indices
        .extend(more.indices.iter().map(|i| base + i));
}

/// What the vertices of a level share.
struct Look<'a> {
    /// Normals of its own faces.
    own: &'a [Vec3],
    /// Occlusion.
    lit: &'a [f32],
    /// How far thick moss is raised, in meters.
    raised: f32,
}

/// The root of `v` in a forest of sets, shortening its path.
fn find(root: &mut [u32], mut v: u32) -> u32 {
    while root[v as usize] != v {
        root[v as usize] = root[root[v as usize] as usize];
        v = root[v as usize];
    }
    v
}

/// Largest horizontal or vertical size of a set of points.
fn extent(points: &[Vec3]) -> Vec3 {
    let (min, max) = points
        .iter()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
            (a.min(*p), b.max(*p))
        });
    (max - min).max(Vec3::ZERO)
}

impl Model {
    /// Builds the chain of levels.
    pub fn chain(&self, levels: &Levels) -> Vec<LodMesh> {
        let start = Instant::now();
        let mut joined = Joined::new(&self.layers);
        let weights: Vec<f32> = self
            .layers
            .iter()
            .flat_map(|l| std::iter::repeat_n(l.weight, l.shell.pos.len()))
            .collect();
        let shell = &joined.shell;
        let (pos, weld) = (shell.pos.clone(), shell.weld.clone());
        let mut simplifier = Simplifier::new(&pos, &weld, shell.tris.clone(), weights);
        let mut meshes: Vec<(Vec<[u32; 3]>, f32)> = Vec::new();
        for (index, budget) in levels.triangles.iter().enumerate() {
            for (k, layer) in self.layers.iter().enumerate() {
                if *budget < layer.least {
                    simplifier.remove(joined.starts[k]..joined.starts[k + 1]);
                }
            }
            let cards = self.card_count(*budget) * 2 + self.fringe_count(*budget) * 2;
            let tris = simplifier.reduce(budget.saturating_sub(cards));
            let least = if index == 0 { 0.0008 } else { 0.0015 };
            meshes.push((self.without_specks(&joined, tris, least), simplifier.error));
        }
        let size = extent(&joined.shell.pos);
        let Some((finest, _)) = meshes.first() else {
            return Vec::new();
        };
        self.lay(&mut joined, finest);
        let scale = 0.5 * size.max_element();
        let lit = self.light(&joined, finest, scale);
        let area = joined.area(finest);
        let mut out: Vec<LodMesh> = Vec::new();
        for (index, (tris, error)) in meshes.iter().enumerate() {
            let budget = levels.triangles[index];
            let mut mesh = self.parts(&joined, tris, &lit, (index, *error, budget));
            let mut cards = self.standing(budget);
            cards.extend(self.fringe(&joined, tris, &lit, self.fringe_count(budget)));
            self.add_cards(&mut mesh, &cards);
            // A pixel between the triangles and a ball of the size of the thing: the chord of
            // an equilateral triangle of edge e is e^2 / 8r off the ball.
            let edge = 2.309 * area / mesh.triangle_count().max(1) as f32;
            let pixels = size.y * 4.0 * size.max_element() / edge.max(1e-9);
            out.push(level(mesh, pixels, start.elapsed()));
        }
        if let Some(options) = &levels.impostor {
            let far = out.last().map_or(f32::MAX, |l| l.max_screen_height);
            out.extend(impostor(&out[0], options, far));
        }
        out
    }

    /// `tris` without the islands of moss smaller than `least` of the square of the size of
    /// the thing: at a coarse level only a few stray triangles are left of them.
    fn without_specks(
        &self,
        joined: &Joined,
        mut tris: Vec<[u32; 3]>,
        least: f32,
    ) -> Vec<[u32; 3]> {
        let shell = &joined.shell;
        let least = least * extent(&shell.pos).max_element().det_powi(2);
        let mut root: Vec<u32> = (0..shell.pos.len() as u32).collect();
        let place = |v: u32| shell.weld[v as usize];
        for t in &tris {
            for k in 1..3 {
                let (a, b) = (find(&mut root, place(t[0])), find(&mut root, place(t[k])));
                root[a.max(b) as usize] = a.min(b);
            }
        }
        let mut area = vec![0.0_f32; shell.pos.len()];
        for t in &tris {
            let [a, b, c] = t.map(|v| shell.pos[v as usize]);
            area[find(&mut root, place(t[0])) as usize] += 0.5 * (b - a).cross(c - a).length();
        }
        let lies = |v: u32| !self.layers[joined.layer(v)].cover.is_empty();
        tris.retain(|t| !lies(t[0]) || area[find(&mut root, place(t[0])) as usize] >= least);
        tris
    }

    /// Cards of a level: a quarter of its triangles, none on a coarse one.
    fn card_count(&self, budget: usize) -> usize {
        let most = if budget < COARSE { 0 } else { budget / 8 };
        self.carpet.as_ref().map_or(0, |c| c.shoots.len().min(most))
    }

    /// Finishes the texture coordinates of the vertices the finest level uses, which the
    /// other levels share.
    fn lay(&self, joined: &mut Joined, finest: &[[u32; 3]]) {
        for (k, layer) in self.layers.iter().enumerate() {
            let Mapping::Relaxed { tile } = layer.mapping else {
                continue;
            };
            let tris = joined.of(k, finest);
            let shell = &mut joined.shell;
            Flat {
                pos: &shell.pos,
                weld: &shell.weld,
                tris: &tris,
                uv: &mut shell.uv,
                below: -0.01,
            }
            .relax(200);
            let range = joined.starts[k] as usize..joined.starts[k + 1] as usize;
            for uv in &mut shell.uv[range] {
                *uv /= Vec2::from(tile);
            }
        }
    }

    /// The parts of one level, with the normals of its own faces mixed with those of the
    /// dense surface.
    fn parts(
        &self,
        joined: &Joined,
        tris: &[[u32; 3]],
        lit: &[f32],
        (index, error, budget): (usize, f32, usize),
    ) -> TreeMesh {
        let own = smooth_normals(&joined.shell.pos, &joined.shell.weld, tris);
        let mut mesh = TreeMesh::default();
        let mut paints: Vec<&Arc<Paint>> = Vec::new();
        let mut put = |paint, buffers: MeshBuffers| {
            if buffers.indices.is_empty() {
                return;
            }
            // Surfaces of one material are one part.
            if let Some(same) = paints.iter().position(|p| Arc::ptr_eq(p, paint)) {
                join(&mut mesh.parts[same].buffers, buffers);
                return;
            }
            paints.push(paint);
            mesh.parts.push(MeshPart {
                kind: PartKind::Bark,
                material: paint.material.clone(),
                buffers,
            });
        };
        let raised = if index > 0 { error } else { 0.0 };
        for (k, layer) in self.layers.iter().enumerate() {
            if budget < layer.least {
                continue;
            }
            let tris = joined.of(k, tris);
            let look = Look {
                own: &own,
                lit,
                raised,
            };
            let Some(veil) = layer.veil.as_ref().filter(|_| budget < COARSE) else {
                put(&layer.paint, self.buffers(joined, (k, &tris), &look, None));
                continue;
            };
            let share = |v: u32| veil.share[(v - joined.starts[k]) as usize];
            let (green, bare): (Vec<_>, Vec<_>) = tris
                .iter()
                .partition(|t| t.iter().map(|v| share(*v)).sum::<f32>() > 1.1);
            put(
                &layer.paint,
                self.buffers(joined, (k, &bare), &look, Some((veil, false))),
            );
            put(
                &veil.paint,
                self.buffers(joined, (k, &green), &look, Some((veil, true))),
            );
        }
        mesh
    }

    /// The buffers of the triangles `tris` of layer `k`; with a veil, partly tinted by it
    /// or, when the flag is set, wearing its paint.
    fn buffers(
        &self,
        joined: &Joined,
        (k, tris): (usize, &[[u32; 3]]),
        look: &Look,
        veil: Option<(&Veil, bool)>,
    ) -> MeshBuffers {
        let (layer, shell) = (&self.layers[k], &joined.shell);
        let mut buffers = MeshBuffers::default();
        let mut place = vec![u32::MAX; shell.pos.len()];
        for v in tris.iter().flatten().map(|v| *v as usize) {
            if place[v] == u32::MAX {
                place[v] = buffers.positions.len() as u32;
                let normal = (look.own[v] + 0.3 * shell.normal[v]).normalize_or(look.own[v]);
                let local = v - joined.starts[k] as usize;
                // Coarser moss is raised where it is thick, and its edge pushed in.
                let lift = layer.cover.get(local);
                let lift = lift.map_or(0.0, |c| (c * 4.0 - 0.4).clamp(-1.2, 0.4) * look.raised);
                let (tint, uv) = match veil {
                    None => (shell.tint[v], shell.uv[v]),
                    Some((veil, false)) => {
                        let part = veil.share[local];
                        (shell.tint[v] * Vec3::ONE.lerp(veil.tint, part), shell.uv[v])
                    }
                    Some((veil, true)) => {
                        let tile = match layer.mapping {
                            Mapping::Relaxed { tile } => Vec2::from(tile),
                            Mapping::Fixed => Vec2::ONE,
                        };
                        (Vec3::splat(0.80), shell.uv[v] * tile / veil.tile)
                    }
                };
                let at = shell.pos[v] + normal * lift;
                buffers.positions.push(at.into());
                buffers.normals.push(normal.into());
                buffers.uvs.push(uv.into());
                let color = (tint * look.lit[v]).clamp(Vec3::ZERO, Vec3::ONE);
                buffers.colors.push(color.extend(1.0).into());
            }
            buffers.indices.push(place[v]);
        }
        buffers
    }

    /// Occlusion of the vertices used by `tris`, cast through those triangles; what
    /// lies on another layer does not darken it.
    fn light(&self, joined: &Joined, tris: &[[u32; 3]], scale: f32) -> Vec<f32> {
        let shell = &joined.shell;
        let corners = |t: &[u32; 3]| t.map(|v| shell.pos[v as usize]);
        let lies = |v: u32| !self.layers[joined.layer(v)].cover.is_empty();
        let solid = tris.iter().filter(|t| !lies(t[0]));
        let shade = Shade::new(solid.map(corners).collect());
        let mut used: Vec<usize> = tris.iter().flatten().map(|v| *v as usize).collect();
        used.sort_unstable();
        used.dedup();
        let pos: Vec<Vec3> = used.iter().map(|v| shell.pos[*v]).collect();
        let normal: Vec<Vec3> = used.iter().map(|v| shell.normal[*v]).collect();
        let mut out = vec![1.0; shell.pos.len()];
        for (v, value) in used.iter().zip(shade.bake(&pos, &normal, scale)) {
            out[*v] = value;
        }
        out
    }

    /// The cards of a level, enlarged when some are left out.
    fn standing(&self, budget: usize) -> Vec<Card> {
        let count = self.card_count(budget);
        let Some(cards) = self.carpet.as_ref().filter(|_| count > 0) else {
            return Vec::new();
        };
        let grown = (cards.shoots.len() as f32 / count as f32)
            .sqrt()
            .clamp(1.0, 1.7);
        let grow = |card: &Card| Card {
            side: card.side * grown,
            up: card.up * grown,
            ..*card
        };
        cards.shoots[..count].iter().map(grow).collect()
    }

    /// Most cards along the edge of the moss; none on a level where they would stand off.
    fn fringe_count(&self, budget: usize) -> usize {
        if self.carpet.is_none() || budget < 2 * COARSE {
            0
        } else {
            budget / 12
        }
    }

    /// Cards lying along the line where moss ends, reaching out over the bare surface; the
    /// longest `most` of them.
    fn fringe(&self, joined: &Joined, tris: &[[u32; 3]], lit: &[f32], most: usize) -> Vec<Card> {
        let Some(cards) = self.carpet.as_ref().filter(|_| most > 0) else {
            return Vec::new();
        };
        let shell = &joined.shell;
        let mut out = Vec::new();
        for (index, t) in tris.iter().enumerate() {
            let k = joined.layer(t[0]);
            let layer = &self.layers[k];
            if layer.cover.is_empty() {
                continue;
            }
            let height = t.map(|v| layer.cover[(v - joined.starts[k]) as usize]);
            let places = t.map(|v| shell.pos[v as usize]);
            let Some((from, to)) = contour(places, height) else {
                continue;
            };
            let v = t[0] as usize;
            let normal = shell.normal[v];
            let along = to - from;
            let inside = (0..3).find(|i| height[*i] > 0.0).unwrap_or(0);
            let mut away = along.cross(normal).normalize_or_zero();
            if away.dot(places[inside] - from) > 0.0 {
                away = -away;
            }
            // The strips are four times as long as wide.
            let part = (along.length() * 1.3 / (4.0 * cards.fringe)).clamp(0.05, 1.0);
            let lot = hash3(k as u64, Vec3::new(index as f32, 0.0, 0.0));
            let left = bits(lot, 0) * (1.0 - part);
            let top = if bits(lot, 16) < 0.5 { 0.5 } else { 0.75 };
            let up = away * cards.fringe;
            out.push(Card {
                foot: 0.5 * (from + to) - 0.35 * up + normal * 0.0035,
                normal,
                side: along * 0.65,
                up: up + normal * 0.001,
                cell: [left, top + 0.004, left + part, top + 0.246],
                tint: shell.tint[v] * lit[v] * 1.5,
            });
        }
        out.sort_by(|a, b| b.side.length_squared().total_cmp(&a.side.length_squared()));
        out.truncate(most);
        out
    }

    fn add_cards(&self, mesh: &mut TreeMesh, all: &[Card]) {
        let Some(cards) = self.carpet.as_ref().filter(|_| !all.is_empty()) else {
            return;
        };
        let mut buffers = MeshBuffers::default();
        for card in all {
            let base = buffers.positions.len() as u32;
            let [left, top, right, bottom] = card.cell;
            for (side, up, u, v) in [
                (-1.0, 0.0, left, bottom),
                (1.0, 0.0, right, bottom),
                (1.0, 1.0, right, top),
                (-1.0, 1.0, left, top),
            ] {
                let at = card.foot + side * card.side + up * card.up;
                buffers.positions.push(at.into());
                buffers.normals.push(card.normal.into());
                buffers.uvs.push([u, v]);
                let shade = 0.55 + 0.45 * up;
                let tint = (card.tint * shade).min(Vec3::ONE);
                buffers.colors.push(tint.extend(1.0).into());
            }
            buffers.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
        mesh.parts.push(MeshPart {
            kind: PartKind::Leaf,
            material: cards.paint.material.clone(),
            buffers,
        });
    }
}

fn level(mesh: TreeMesh, pixels: f32, time: Duration) -> LodMesh {
    let triangles = mesh.triangle_count();
    LodMesh {
        kind: LodKind::Mesh,
        triangles,
        budget: triangles,
        mesh,
        options: MeshOptions::default(),
        quality: 1.0,
        max_screen_height: pixels,
        time,
        leaves: None,
        impostor: None,
    }
}

/// Averages the textures of `material` down to at most `side` texels a side, about what a
/// frame of an impostor resolves; the renderer would pick single texels.
fn shrink(material: &mut Material, side: u32) {
    let images = [
        &mut material.base_color_texture,
        &mut material.normal_texture,
    ];
    for png in images.into_iter().flatten() {
        let Ok(mut image) = decode_image(png) else {
            continue;
        };
        while image.width > side && image.width % 2 == 0 && image.height % 2 == 0 {
            image = halved(&image);
        }
        *png = image.to_png();
    }
}

/// The image at half its size, the mean of each block of four texels.
fn halved(image: &Image) -> Image {
    let (width, height) = (image.width / 2, image.height / 2);
    let channels = usize::from(image.channels);
    let row = image.width as usize * channels;
    let mut data = Vec::with_capacity(width as usize * height as usize * channels);
    for y in 0..height as usize {
        for x in 0..width as usize {
            let at = 2 * y * row + 2 * x * channels;
            data.extend((at..at + channels).map(|i| {
                let block = [i, i + channels, i + row, i + row + channels];
                (block.map(|k| u32::from(image.data[k])).iter().sum::<u32>() / 4) as u8
            }));
        }
    }
    Image {
        width,
        height,
        data,
        ..*image
    }
}

/// The impostor level baked from `source`, drawn up to `most` pixels.
fn impostor(source: &LodMesh, options: &ImpostorOptions, most: f32) -> Option<LodMesh> {
    let start = Instant::now();
    let mut seen = source.mesh.clone();
    for part in &mut seen.parts {
        let side = if part.kind == PartKind::Leaf {
            256
        } else {
            128
        };
        shrink(&mut part.material, side);
    }
    let baked = bake_impostor(&seen, options)?;
    let mesh = TreeMesh {
        parts: vec![baked.part],
        wind: None,
    };
    let layout = ImpostorLayout {
        frames: baked.frames,
        frame_size: baked.frame_size,
        center: baked.center,
        radius: baked.radius,
    };
    Some(LodMesh {
        kind: LodKind::Impostor,
        quality: 0.0,
        impostor: Some(layout),
        ..level(mesh, baked.max_screen_height.min(most), start.elapsed())
    })
}
