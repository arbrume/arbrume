//! Plant silhouettes and the distance between two of them.
//!
//! A [`Silhouette`] is the coverage of a plant seen from the side, in a square frame of
//! `size` by `size` pixels that the plant fills: its bounding box is scaled so that its
//! longer side spans the frame, centred horizontally and resting on the bottom row. Two
//! silhouettes in that frame compare whatever the resolution of their sources, the
//! distance of the camera and the size of the plant; what is left is the shape.
//!
//! * [`Silhouette::from_mask`] and [`Silhouette::from_png`] frame a mask, the pixels of a
//!   photograph that show the plant (the alpha of a cut-out, or a grey image);
//! * [`SilhouetteRenderer::render`] draws a mesh in an orthographic [`View`] with the
//!   rasterizer of `arbrume-raster`, directly in the frame;
//! * [`SilhouetteDescriptor`] summarises a silhouette and [`SilhouetteDescriptor::compare`]
//!   gives the [`ImageTerms`], each in `[0, 1]` and symmetric.
//!
//! **Terms.** With `c` the coverage:
//!
//! * `overlap`: the frame is cut into `cells` by `cells` cells and `c` averaged in each;
//!   one minus the sum of the cell-wise minima over the sum of the maxima (a soft
//!   intersection over union), the smaller of the value against the other silhouette
//!   and against its mirror image, since left and right of a view are arbitrary;
//! * `profile`: the frame is cut into `bands` horizontal bands; the width of a row is the
//!   span from its first to its last covered pixel (coverage at least one half) over the
//!   frame size, and the width of a band the mean over its rows. One minus the sum of the
//!   band-wise minima over the sum of the maxima: the outline of the crown by height;
//! * `density`: per band, the coverage summed over the rows divided by their summed
//!   spans, the share of the outline that is filled; the mean absolute difference over
//!   the bands either silhouette reaches (a band it does not reach counts 0);
//! * `detail`: the total variation of `c` (sum of absolute differences between
//!   neighbouring pixels, the outside counting 0) over `2 sqrt(pi A)`, `A` the summed
//!   coverage: how ragged the boundary is for its area. `abs(a - b) / (a + b)`;
//! * `wood`: per band, the share of the coverage that shows wood (trunk and branches)
//!   and not foliage; the mean absolute difference over the bands either silhouette
//!   reaches. It reads the height of the bare trunk, the branches seen through the
//!   crown and whether the plant is in leaf. Only between two silhouettes that tell
//!   wood from foliage ([`Silhouette::wood`]); else it is 0 and weighs nothing. The
//!   share is taken of the coverage before closing and hole filling
//!   ([`Silhouette::labelled`]): a leafless crown is all wood whatever fills its outline.
//!
//! The total is the weighted mean of the terms ([`ImageWeights`]).
//!
//! **Labels.** A plain mask says where the plant is. A label image also says what shows:
//! a PNG whose plant pixels are red (red at least one half, green and blue below) for
//! wood and green (the reverse) for foliage, on black or transparent. A mesh is drawn
//! with its depth, and a sample shows wood when the nearest surface is bark.
//!
//! **Coarse masks.** A segmentation model outlines a crown without the gaps between its
//! leaves. [`SilhouetteOptions::outline`] makes both sides comparable: every silhouette is
//! closed (a grey dilation then erosion over `close` pixels) and its holes filled, and
//! `density` and `detail`, which read what such a mask does not hold, weigh nothing.

use arbrume_core::math::DetMath;
use arbrume_core::mesh::{PartKind, TreeMesh};
use arbrume_raster::Image;
use arbrume_raster::raster::{DrawCall, NO_TRIANGLE, VisibilityBuffer, rasterize};
use glam::{Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::FitError;

/// Coverage from which a pixel counts as covered.
const COVERED: f32 = 0.5;

/// First triangle id of the parts that are not bark; bark ids are below it.
const FOLIAGE_ID: u32 = 1 << 30;

/// Largest elevation of a [`View`], degrees; beyond it the up vector degenerates.
const MAX_ELEVATION: f32 = 89.0;

/// An orthographic view of a plant standing at the origin. Angles are in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// Direction of the camera around the vertical.
    pub azimuth: f32,
    /// Height of the camera above the horizon, clamped to 89 degrees either way.
    pub elevation: f32,
}

impl View {
    /// Right, up and towards-the-camera unit vectors of the view.
    fn axes(self) -> [Vec3; 3] {
        let (sin_a, cos_a) = self.azimuth.to_radians().det_sin_cos();
        let elevation = self.elevation.clamp(-MAX_ELEVATION, MAX_ELEVATION);
        let (sin_e, cos_e) = elevation.to_radians().det_sin_cos();
        let toward = Vec3::new(cos_e * sin_a, sin_e, cos_e * cos_a);
        let right = Vec3::new(cos_a, 0.0, -sin_a);
        [right, toward.cross(right), toward]
    }
}

/// Weights of the terms of the silhouette distance. A choice, not a calibration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageWeights {
    /// Weight of `overlap`.
    pub overlap: f64,
    /// Weight of `profile`.
    pub profile: f64,
    /// Weight of `density`.
    pub density: f64,
    /// Weight of `detail`.
    pub detail: f64,
    /// Weight of `wood`, counted only between silhouettes that tell wood from foliage.
    pub wood: f64,
}

impl Default for ImageWeights {
    /// Overlap 1, profile 1, density 0.5, detail 0.5, wood 1: the outline, the filling
    /// and what shows weigh the same.
    fn default() -> Self {
        Self {
            overlap: 1.0,
            profile: 1.0,
            density: 0.5,
            detail: 0.5,
            wood: 1.0,
        }
    }
}

/// Settings of the silhouettes and of their distance.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SilhouetteOptions {
    /// Side of the frame, pixels.
    pub size: u32,
    /// Samples per pixel along each axis when a mesh is drawn.
    pub supersampling: u32,
    /// Cells along each side for `overlap`.
    pub cells: u32,
    /// Horizontal bands for `profile` and `density`.
    pub bands: u32,
    /// Radius of the closing applied to every silhouette, pixels; 0 for none.
    pub close: u32,
    /// Fill the holes of every silhouette.
    pub fill_holes: bool,
    /// Weights of the terms.
    pub weights: ImageWeights,
}

impl Default for SilhouetteOptions {
    /// A 64 pixel frame drawn with 4 by 4 samples, 8 by 8 cells, 8 bands, no closing
    /// and no hole filling.
    fn default() -> Self {
        Self {
            size: 64,
            supersampling: 4,
            cells: 8,
            bands: 8,
            close: 0,
            fill_holes: false,
            weights: ImageWeights::default(),
        }
    }
}

impl SilhouetteOptions {
    /// Settings for masks that hold the outline of the plant only: a closing of 2 pixels,
    /// holes filled, and no weight on `density` and `detail`.
    #[must_use]
    pub fn outline() -> Self {
        Self {
            close: 2,
            fill_holes: true,
            weights: ImageWeights {
                density: 0.0,
                detail: 0.0,
                ..ImageWeights::default()
            },
            ..Self::default()
        }
    }

    /// Checks the sizes and the weights.
    ///
    /// # Errors
    ///
    /// Returns [`FitError::Invalid`] for a zero size, cell or band count, more cells or
    /// bands than pixels, or weights that are negative or all zero.
    pub fn validate(&self) -> Result<(), FitError> {
        let w = &self.weights;
        let weights = [w.overlap, w.profile, w.density, w.detail, w.wood];
        if self.size == 0 || self.size > 4096 {
            return Err(FitError::invalid("silhouette size must be in 1..=4096"));
        }
        if self.supersampling == 0 || self.supersampling > 64 {
            return Err(FitError::invalid("supersampling must be in 1..=64"));
        }
        if self.cells == 0 || self.bands == 0 || self.cells > self.size || self.bands > self.size {
            return Err(FitError::invalid(
                "cells and bands must be in 1..=silhouette size",
            ));
        }
        if weights.iter().any(|v| !(*v >= 0.0 && v.is_finite()))
            || weights.iter().sum::<f64>() <= 0.0
        {
            return Err(FitError::invalid(
                "weights must be zero or more, one at least positive",
            ));
        }
        Ok(())
    }
}

/// The coverage of a plant in its square frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Silhouette {
    /// Side of the frame, pixels.
    pub size: u32,
    /// Coverage in `[0, 1]`, row-major, first row at the top.
    pub coverage: Vec<f32>,
    /// The part of the coverage that shows wood, when the source tells wood from foliage.
    pub wood: Option<Vec<f32>>,
    /// The coverage before closing and hole filling, kept when the options ask for either
    /// and `wood` is known: the share of wood is taken of it, not of the filled outline.
    pub labelled: Option<Vec<f32>>,
}

/// Where the frame of a silhouette lies in its source mask.
struct Frame {
    width: usize,
    height: usize,
    size: usize,
    /// Side of the frame, source pixels.
    extent: f32,
    /// Column of the middle of the frame, source pixels.
    centre: f32,
    /// Row under the frame, source pixels.
    bottom: f32,
}

impl Frame {
    /// The mean of `mask` under every pixel of the frame.
    fn resample(&self, mask: &[f32]) -> Vec<f32> {
        let (size, extent) = (self.size, self.extent);
        let taps = ((extent / size as f32).ceil() as usize).clamp(2, 16);
        let at = |x: f32, y: f32| {
            let inside = x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32;
            if inside {
                mask[y as usize * self.width + x as usize].clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let step = extent / (size * taps) as f32;
        let (x0, y0) = (self.centre - 0.5 * extent, self.bottom - extent);
        let mut values = vec![0.0; size * size];
        for (index, value) in values.iter_mut().enumerate() {
            let (px, py) = (index % size * taps, index / size * taps);
            let mut sum = 0.0;
            for tap in 0..taps * taps {
                let (tx, ty) = (px + tap % taps, py + tap / taps);
                sum += at(x0 + (tx as f32 + 0.5) * step, y0 + (ty as f32 + 0.5) * step);
            }
            *value = sum / (taps * taps) as f32;
        }
        values
    }
}

/// Bounding box of the covered pixels of a mask: `[left, top, right, bottom]`, the last
/// two excluded.
fn covered_box(width: usize, height: usize, mask: &[f32]) -> Option<[usize; 4]> {
    let mut bounds: Option<[usize; 4]> = None;
    for y in 0..height {
        for x in 0..width {
            if mask[y * width + x] >= COVERED {
                let b = bounds.get_or_insert([x, y, x + 1, y + 1]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    bounds
}

impl Silhouette {
    /// Frames a `width` by `height` mask of coverages in `[0, 1]`, row-major with the
    /// first row at the top: the box of its pixels of coverage one half or more becomes
    /// the frame, and each pixel of the frame the mean of the mask under it.
    ///
    /// # Errors
    ///
    /// Returns [`FitError::Invalid`] when the mask has not `width * height` values or no
    /// covered pixel.
    pub fn from_mask(
        width: usize,
        height: usize,
        mask: &[f32],
        options: &SilhouetteOptions,
    ) -> Result<Self, FitError> {
        Self::from_masks(width, height, mask, None, options)
    }

    /// As [`Silhouette::from_mask`], with `wood`, the coverage of the wood of the plant
    /// in the same layout, when the source tells it from foliage.
    ///
    /// # Errors
    ///
    /// As [`Silhouette::from_mask`], for either mask.
    pub fn from_masks(
        width: usize,
        height: usize,
        mask: &[f32],
        wood: Option<&[f32]>,
        options: &SilhouetteOptions,
    ) -> Result<Self, FitError> {
        if mask.len() != width * height || wood.is_some_and(|w| w.len() != mask.len()) {
            return Err(FitError::invalid("the mask has not width * height values"));
        }
        let [left, top, right, bottom] = covered_box(width, height, mask)
            .ok_or_else(|| FitError::invalid("the mask covers no pixel"))?;
        let frame = Frame {
            width,
            height,
            size: options.size as usize,
            extent: (right - left).max(bottom - top) as f32,
            centre: 0.5 * (left + right) as f32,
            bottom: bottom as f32,
        };
        let mut silhouette = Self {
            size: options.size,
            coverage: frame.resample(mask),
            wood: wood.map(|wood| frame.resample(wood)),
            labelled: None,
        };
        silhouette.clean(options);
        Ok(silhouette)
    }

    /// Frames the mask in 8-bit or 16-bit PNG bytes. A label image gives the coverage and
    /// the wood, each times the alpha: among its pixels of alpha one half or more, every one
    /// that is not black is red (wood) or green (foliage), never both and never blue (a
    /// channel counts from one half), and there is one at least. Any other image is a plain mask:
    /// its alpha channel when it is not opaque everywhere, else its luminance.
    ///
    /// # Errors
    ///
    /// Returns [`FitError::Format`] for bytes that are not such a PNG, and the errors of
    /// [`Silhouette::from_mask`].
    pub fn from_png(bytes: &[u8], options: &SilhouetteOptions) -> Result<Self, FitError> {
        let texture = arbrume_raster::Texture::from_png(bytes, false)
            .ok_or_else(|| FitError::format("the mask is not a PNG image"))?;
        let (width, height) = (texture.width as usize, texture.height as usize);
        let texels = texture.texels();
        let lit = |t: &&Vec4| t.w >= COVERED && t.x.max(t.y).max(t.z) >= COVERED;
        let pure = |t: &Vec4| (t.x >= COVERED) != (t.y >= COVERED) && t.z < COVERED;
        let mut shown = texels.iter().filter(lit).peekable();
        if shown.peek().is_some() && shown.all(pure) {
            let mask: Vec<f32> = texels.iter().map(|t| t.x.max(t.y) * t.w).collect();
            let wood: Vec<f32> = texels
                .iter()
                .map(|t| if t.x >= COVERED { t.x * t.w } else { 0.0 })
                .collect();
            return Self::from_masks(width, height, &mask, Some(&wood), options);
        }
        let has_alpha = texels.iter().any(|t| t.w < 1.0);
        let mask: Vec<f32> = texels
            .iter()
            .map(|t| {
                if has_alpha {
                    t.w
                } else {
                    0.2126 * t.x + 0.7152 * t.y + 0.0722 * t.z
                }
            })
            .collect();
        Self::from_mask(width, height, &mask, options)
    }

    /// Applies the closing and the hole filling of `options`.
    fn clean(&mut self, options: &SilhouetteOptions) {
        let size = self.size as usize;
        if self.wood.is_some() && (options.close > 0 || options.fill_holes) {
            self.labelled = Some(self.coverage.clone());
        }
        if options.close > 0 {
            let radius = options.close as usize;
            box_extreme(&mut self.coverage, size, radius, f32::max);
            box_extreme(&mut self.coverage, size, radius, f32::min);
        }
        if options.fill_holes {
            fill_holes(&mut self.coverage, size);
        }
    }

    /// The coverage as 8-bit grey values, row-major.
    #[must_use]
    pub fn to_gray(&self) -> Vec<u8> {
        self.coverage
            .iter()
            .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect()
    }
}

/// Silhouettes of the same size side by side, dark on white, a white column between
/// them: a picture to check a fit by eye. Empty for no silhouette.
#[must_use]
pub fn silhouette_sheet(silhouettes: &[&Silhouette]) -> Image {
    let size = silhouettes.first().map_or(0, |s| s.size);
    let width = ((size + 1) * silhouettes.len() as u32).saturating_sub(1);
    let mut pixels = vec![255; 4 * (width * size) as usize];
    for (k, silhouette) in silhouettes.iter().enumerate() {
        let left = k as u32 * (size + 1);
        for (index, value) in silhouette
            .to_gray()
            .iter()
            .enumerate()
            .take((size * size) as usize)
        {
            let (x, y) = (index as u32 % size + left, index as u32 / size);
            let at = 4 * (y * width + x) as usize;
            pixels[at..at + 3].fill(255 - value);
        }
    }
    Image {
        width,
        height: size,
        pixels,
    }
}

/// Replaces every value by the extreme (`pick`) of the square of `radius` around it,
/// one axis after the other; pixels outside the image are left out.
fn box_extreme(values: &mut [f32], size: usize, radius: usize, pick: fn(f32, f32) -> f32) {
    let mut line = vec![0.0; size];
    for horizontal in [true, false] {
        for a in 0..size {
            let index = |b: usize| {
                if horizontal {
                    a * size + b
                } else {
                    b * size + a
                }
            };
            for (b, slot) in line.iter_mut().enumerate() {
                let (lo, hi) = (b.saturating_sub(radius), (b + radius).min(size - 1));
                *slot = (lo..=hi)
                    .map(|k| values[index(k)])
                    .reduce(pick)
                    .unwrap_or(0.0);
            }
            for (b, value) in line.iter().enumerate() {
                values[index(b)] = *value;
            }
        }
    }
}

/// Sets to 1 the uncovered pixels that no path of uncovered pixels links to the border.
fn fill_holes(values: &mut [f32], size: usize) {
    let mut outside = vec![false; size * size];
    let mut stack: Vec<usize> = Vec::new();
    let mut visit = |index: usize, stack: &mut Vec<usize>, values: &[f32]| {
        if !outside[index] && values[index] < COVERED {
            outside[index] = true;
            stack.push(index);
        }
    };
    for k in 0..size {
        for index in [k, (size - 1) * size + k, k * size, k * size + size - 1] {
            visit(index, &mut stack, values);
        }
    }
    while let Some(index) = stack.pop() {
        let (x, y) = (index % size, index / size);
        if x > 0 {
            visit(index - 1, &mut stack, values);
        }
        if x + 1 < size {
            visit(index + 1, &mut stack, values);
        }
        if y > 0 {
            visit(index - size, &mut stack, values);
        }
        if y + 1 < size {
            visit(index + size, &mut stack, values);
        }
    }
    for (value, outside) in values.iter_mut().zip(outside) {
        if !outside && *value < COVERED {
            *value = 1.0;
        }
    }
}

/// Draws silhouettes of meshes, keeping its buffers from one mesh to the next.
#[derive(Debug, Clone)]
pub struct SilhouetteRenderer {
    buffer: VisibilityBuffer,
    points: Vec<[f32; 3]>,
    clip: Vec<Vec4>,
    above: Vec<bool>,
}

impl Default for SilhouetteRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl SilhouetteRenderer {
    /// A renderer with empty buffers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buffer: VisibilityBuffer::new(0, 0),
            points: Vec::new(),
            clip: Vec::new(),
            above: Vec::new(),
        }
    }

    /// The silhouette of `mesh` seen in `view`, or `None` for a mesh without a finite
    /// vertex at or above the ground (`y = 0`). Textures are ignored, and triangles
    /// wholly under the ground, roots, are left out.
    pub fn render(
        &mut self,
        mesh: &TreeMesh,
        view: View,
        options: &SilhouetteOptions,
    ) -> Option<Silhouette> {
        let [right, up, toward] = view.axes();
        self.points.clear();
        let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for part in &mesh.parts {
            for position in &part.buffers.positions {
                let p = Vec3::from(*position);
                let q = [p.dot(right), p.dot(up), p.dot(toward)];
                if q.iter().all(|v| v.is_finite()) && p.y >= 0.0 {
                    min = std::array::from_fn(|k| min[k].min(q[k]));
                    max = std::array::from_fn(|k| max[k].max(q[k]));
                }
                self.points.push(q);
            }
        }
        if min[0] > max[0] {
            return None;
        }
        let extent = (max[0] - min[0])
            .max(max[1] - min[1])
            .max(f32::MIN_POSITIVE);
        let (scale, centre) = (2.0 / extent, f32::midpoint(min[0], max[0]));
        let depth = 0.8 / (max[2] - min[2]).max(f32::MIN_POSITIVE);
        self.clip.clear();
        self.clip.extend(self.points.iter().map(|q| {
            Vec4::new(
                (q[0] - centre) * scale,
                (q[1] - min[1]) * scale - 1.0,
                (0.1 + (max[2] - q[2]) * depth).clamp(0.0, 1.0),
                1.0,
            )
        }));
        let samples = options.size * options.supersampling;
        self.buffer.reset(samples, samples);
        let mut first = 0;
        for part in &mesh.parts {
            let count = part.buffers.positions.len();
            let below = |i: &u32| {
                part.buffers
                    .positions
                    .get(*i as usize)
                    .is_some_and(|p| p[1] < 0.0)
            };
            self.above.clear();
            let triangles = part.buffers.indices.as_chunks::<3>().0;
            self.above
                .extend(triangles.iter().map(|t| !t.iter().all(below)));
            let call = DrawCall {
                clip: &self.clip[first..first + count],
                indices: &part.buffers.indices,
                cull_back: false,
                first_id: if part.kind == PartKind::Bark {
                    0
                } else {
                    FOLIAGE_ID
                },
                mask: Some(&self.above),
                alpha: None,
            };
            rasterize(&mut self.buffer, &call);
            first += count;
        }
        let mut silhouette = self.resolve(options);
        silhouette.clean(options);
        Some(silhouette)
    }

    /// The share of covered samples of every pixel.
    fn resolve(&self, options: &SilhouetteOptions) -> Silhouette {
        let (size, ss) = (options.size as usize, options.supersampling as usize);
        let samples = size * ss;
        let weight = 1.0 / (ss * ss) as f32;
        let mut coverage = vec![0.0; size * size];
        let mut wood = vec![0.0; size * size];
        for (index, id) in self.buffer.id.iter().enumerate() {
            if *id != NO_TRIANGLE {
                let (x, y) = (index % samples / ss, index / samples / ss);
                coverage[y * size + x] += weight;
                if *id < FOLIAGE_ID {
                    wood[y * size + x] += weight;
                }
            }
        }
        Silhouette {
            size: options.size,
            coverage,
            wood: Some(wood),
            labelled: None,
        }
    }
}

/// The terms of the distance between two silhouettes, each in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ImageTerms {
    /// One minus the soft intersection over union of the cell coverages.
    pub overlap: f64,
    /// One minus the intersection over union of the width profiles.
    pub profile: f64,
    /// Mean absolute difference of the filled share of the outline per band.
    pub density: f64,
    /// Relative difference of the boundary raggedness.
    pub detail: f64,
    /// Mean absolute difference of the share of wood in the coverage per band.
    pub wood: f64,
    /// Weighted mean of the terms.
    pub total: f64,
}

impl ImageTerms {
    /// Names of the terms, in the order of [`ImageTerms::values`].
    pub const NAMES: [&'static str; 6] =
        ["overlap", "profile", "density", "detail", "wood", "total"];

    /// Every term at its largest value.
    pub const WORST: Self = Self {
        overlap: 1.0,
        profile: 1.0,
        density: 1.0,
        detail: 1.0,
        wood: 1.0,
        total: 1.0,
    };

    /// The terms in the order of [`ImageTerms::NAMES`].
    #[must_use]
    pub const fn values(&self) -> [f64; 6] {
        [
            self.overlap,
            self.profile,
            self.density,
            self.detail,
            self.wood,
            self.total,
        ]
    }

    /// The term-wise mean of `terms`; the default for none.
    #[must_use]
    pub fn mean(terms: &[Self]) -> Self {
        if terms.is_empty() {
            return Self::default();
        }
        let mut sums = [0.0; 6];
        for term in terms {
            for (sum, value) in sums.iter_mut().zip(term.values()) {
                *sum += value;
            }
        }
        let [overlap, profile, density, detail, wood, total] = sums.map(|s| s / terms.len() as f64);
        Self {
            overlap,
            profile,
            density,
            detail,
            wood,
            total,
        }
    }
}

/// What the distance reads of a silhouette.
#[derive(Debug, Clone, PartialEq)]
pub struct SilhouetteDescriptor {
    cells: u32,
    /// Mean coverage of every cell, row-major.
    cell: Vec<f32>,
    /// Width of every band, from the top, as a share of the frame.
    profile: Vec<f32>,
    /// Filled share of the outline in every band.
    density: Vec<f32>,
    /// Total variation over `2 sqrt(pi area)`.
    raggedness: f64,
    /// Share of wood in the coverage of every band, when the silhouette tells it.
    wood: Option<Vec<f32>>,
}

/// One minus the sum of the minima over the sum of the maxima; 0 for two empty lists.
fn one_minus_iou(a: impl Iterator<Item = (f32, f32)>) -> f64 {
    let (mut low, mut high) = (0.0_f64, 0.0_f64);
    for (x, y) in a {
        low += f64::from(x.min(y));
        high += f64::from(x.max(y));
    }
    if high > 0.0 { 1.0 - low / high } else { 0.0 }
}

impl SilhouetteDescriptor {
    /// The descriptor of `silhouette` with the cells and bands of `options`.
    #[must_use]
    pub fn new(silhouette: &Silhouette, options: &SilhouetteOptions) -> Self {
        let size = silhouette.size as usize;
        let (cells, bands) = (options.cells as usize, options.bands as usize);
        let c = &silhouette.coverage;
        let mut cell = vec![0.0_f32; cells * cells];
        let mut count = vec![0.0_f32; cells * cells];
        let mut span = vec![0.0_f32; bands];
        let mut filled = vec![0.0_f32; bands];
        let mut rows = vec![0.0_f32; bands];
        for y in 0..size {
            let row = &c[y * size..(y + 1) * size];
            let band = y * bands / size;
            rows[band] += 1.0;
            for (x, value) in row.iter().enumerate() {
                let index = (y * cells / size) * cells + x * cells / size;
                cell[index] += value;
                count[index] += 1.0;
            }
            let first = row.iter().position(|v| *v >= COVERED);
            let last = row.iter().rposition(|v| *v >= COVERED);
            if let (Some(first), Some(last)) = (first, last) {
                span[band] += (last - first + 1) as f32;
                filled[band] += row[first..=last].iter().sum::<f32>();
            }
        }
        for (sum, count) in cell.iter_mut().zip(&count) {
            *sum /= count.max(1.0);
        }
        let density = span
            .iter()
            .zip(&filled)
            .map(|(span, filled)| if *span > 0.0 { filled / span } else { 0.0 })
            .collect();
        let profile = span
            .iter()
            .zip(&rows)
            .map(|(span, rows)| span / (rows.max(1.0) * size as f32))
            .collect();
        let wood = silhouette.wood.as_ref().map(|wood| {
            let mut sums = vec![[0.0_f32; 2]; bands];
            let labelled = silhouette.labelled.as_deref().unwrap_or(c);
            for (index, (wood, cover)) in wood.iter().zip(labelled).enumerate() {
                let band = index / size * bands / size;
                sums[band] = [sums[band][0] + wood.min(*cover), sums[band][1] + cover];
            }
            let share = |[wood, cover]: &[f32; 2]| if *cover > 0.0 { wood / cover } else { 0.0 };
            sums.iter().map(share).collect()
        });
        Self {
            cells: options.cells,
            cell,
            profile,
            density,
            raggedness: raggedness(c, size),
            wood,
        }
    }

    /// The terms between `self` and `other`, descriptors made with the same options.
    #[must_use]
    pub fn compare(&self, other: &Self, weights: &ImageWeights) -> ImageTerms {
        if self.cell.len() != other.cell.len() || self.profile.len() != other.profile.len() {
            return ImageTerms::WORST;
        }
        let cells = self.cells as usize;
        let straight = one_minus_iou(self.cell.iter().copied().zip(other.cell.iter().copied()));
        let mirrored = one_minus_iou(self.cell.iter().enumerate().map(|(index, value)| {
            let (x, y) = (index % cells, index / cells);
            (*value, other.cell[y * cells + cells - 1 - x])
        }));
        let overlap = straight.min(mirrored);
        let profile = one_minus_iou(
            self.profile
                .iter()
                .copied()
                .zip(other.profile.iter().copied()),
        );
        let reached = |k: usize| self.profile[k] > 0.0 || other.profile[k] > 0.0;
        let bands: Vec<usize> = (0..self.profile.len()).filter(|k| reached(*k)).collect();
        let density = bands
            .iter()
            .map(|&k| f64::from((self.density[k] - other.density[k]).abs()))
            .sum::<f64>()
            / bands.len().max(1) as f64;
        let sum = self.raggedness + other.raggedness;
        let detail = if sum > 0.0 {
            (self.raggedness - other.raggedness).abs() / sum
        } else {
            0.0
        };
        let labelled = self.wood.as_ref().zip(other.wood.as_ref());
        let wood = labelled.map_or(0.0, |(a, b)| {
            let sum: f64 = bands.iter().map(|&k| f64::from((a[k] - b[k]).abs())).sum();
            sum / bands.len().max(1) as f64
        });
        let w = weights;
        let wood_weight = if labelled.is_some() { w.wood } else { 0.0 };
        let weight = w.overlap + w.profile + w.density + w.detail + wood_weight;
        let total = w.overlap * overlap
            + w.profile * profile
            + w.density * density
            + w.detail * detail
            + wood_weight * wood;
        ImageTerms {
            overlap,
            profile,
            density,
            detail,
            wood,
            total: if weight > 0.0 { total / weight } else { 0.0 },
        }
    }
}

/// Total variation of `c`, the outside counting 0, over `2 sqrt(pi area)`; 0 when empty.
fn raggedness(c: &[f32], size: usize) -> f64 {
    let at = |x: usize, y: usize| {
        if x < size && y < size {
            f64::from(c[y * size + x])
        } else {
            0.0
        }
    };
    let (mut variation, mut area) = (0.0, 0.0);
    for y in 0..size {
        for x in 0..size {
            let value = at(x, y);
            area += value;
            variation += (at(x + 1, y) - value).abs() + (at(x, y + 1) - value).abs();
        }
        variation += at(0, y) + at(y, 0);
    }
    if area > 0.0 {
        variation / (2.0 * (std::f64::consts::PI * area).sqrt())
    } else {
        0.0
    }
}

/// The terms between two silhouettes of the same frame size.
#[must_use]
pub fn silhouette_distance(
    a: &Silhouette,
    b: &Silhouette,
    options: &SilhouetteOptions,
) -> ImageTerms {
    let (a, b) = (
        SilhouetteDescriptor::new(a, options),
        SilhouetteDescriptor::new(b, options),
    );
    a.compare(&b, &options.weights)
}

#[cfg(test)]
mod tests {
    use super::{ImageTerms, Silhouette, SilhouetteOptions, silhouette_distance};
    use arbrume_core::math::DetMath;

    /// A `w` by `h` mask covered where `inside(x, y)`.
    fn mask(w: usize, h: usize, inside: impl Fn(usize, usize) -> bool) -> Vec<f32> {
        (0..w * h)
            .map(|i| f32::from(u8::from(inside(i % w, i / w))))
            .collect()
    }

    fn disc(w: usize, h: usize, cx: f32, cy: f32, r: f32) -> Vec<f32> {
        mask(w, h, |x, y| {
            (x as f32 + 0.5 - cx).det_hypot(y as f32 + 0.5 - cy) <= r
        })
    }

    #[test]
    fn framing_ignores_position_and_resolution() {
        let options = SilhouetteOptions::default();
        let a = Silhouette::from_mask(200, 150, &disc(200, 150, 60.0, 70.0, 40.0), &options);
        let b = Silhouette::from_mask(400, 500, &disc(400, 500, 250.0, 300.0, 120.0), &options);
        let terms = silhouette_distance(&a.unwrap(), &b.unwrap(), &options);
        assert!(terms.total < 0.03, "{terms:?}");
    }

    #[test]
    fn distance_is_zero_on_itself_symmetric_and_mirror_invariant() {
        let options = SilhouetteOptions::default();
        let lean = mask(90, 120, |x, y| x >= y / 2 && x < y / 2 + 30);
        let flipped = mask(90, 120, |x, y| (89 - x) >= y / 2 && (89 - x) < y / 2 + 30);
        let round = disc(90, 120, 45.0, 60.0, 40.0);
        let lean = Silhouette::from_mask(90, 120, &lean, &options).unwrap();
        let flipped = Silhouette::from_mask(90, 120, &flipped, &options).unwrap();
        let round = Silhouette::from_mask(90, 120, &round, &options).unwrap();
        assert_eq!(
            silhouette_distance(&lean, &lean, &options),
            ImageTerms::default()
        );
        let there = silhouette_distance(&lean, &round, &options);
        assert_eq!(there, silhouette_distance(&round, &lean, &options));
        assert!(there.total > 0.1, "{there:?}");
        assert!(silhouette_distance(&lean, &flipped, &options).overlap < 0.02);
    }

    #[test]
    fn outline_options_fill_a_ring() {
        let ring = mask(100, 100, |x, y| {
            let d = (x as f32 - 49.5).det_hypot(y as f32 - 49.5);
            (30.0..=48.0).contains(&d)
        });
        let full = disc(100, 100, 50.0, 50.0, 48.0);
        let fine = SilhouetteOptions::default();
        let coarse = SilhouetteOptions::outline();
        let distance = |options: &SilhouetteOptions| {
            let a = Silhouette::from_mask(100, 100, &ring, options).unwrap();
            let b = Silhouette::from_mask(100, 100, &full, options).unwrap();
            silhouette_distance(&a, &b, options).total
        };
        assert!(distance(&fine) > 0.15);
        assert!(distance(&coarse) < 0.01);
    }

    #[test]
    fn a_filled_outline_keeps_its_share_of_wood() {
        let ring = mask(100, 100, |x, y| {
            let d = (x as f32 - 49.5).det_hypot(y as f32 - 49.5);
            (30.0..=48.0).contains(&d)
        });
        let none = vec![0.0; ring.len()];
        let coarse = SilhouetteOptions::outline();
        let framed =
            |wood: &[f32]| Silhouette::from_masks(100, 100, &ring, Some(wood), &coarse).unwrap();
        let (bare, leafy) = (framed(&ring), framed(&none));
        let twin = silhouette_distance(&bare, &framed(&ring), &coarse);
        let other = silhouette_distance(&bare, &leafy, &coarse);
        assert!(twin.wood < 1e-6);
        assert!(other.wood > 0.99, "wood term {}", other.wood);
    }

    #[test]
    fn empty_masks_and_bad_options_are_errors() {
        let options = SilhouetteOptions::default();
        assert!(Silhouette::from_mask(4, 4, &[0.0; 16], &options).is_err());
        assert!(Silhouette::from_mask(4, 4, &[1.0; 15], &options).is_err());
        let bad = SilhouetteOptions {
            cells: 0,
            ..options
        };
        assert!(bad.validate().is_err());
    }
}
