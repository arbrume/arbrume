//! Twig templates: what is instanced at an organ site.
//!
//! A [`TemplateSet`] holds the variants of the foliage template of one mesh. Without a
//! twig (`foliage.twig.leaves = 0`) it is the single leaf of the species. With a twig,
//! each variant is a thin stem carrying several copies of that leaf, baked into one
//! template, so that instancing a twig costs one transform per vertex, as a leaf does.
//!
//! **Frame and unit.** Like a leaf, a twig lives in the frame of an organ site (`x`
//! along the twig, `z` towards the upper side of the site) and its unit is the leaf
//! length. The stem follows a circular arc of `twig.length` that bends by
//! `twig.bend_deg` towards `-z`.
//!
//! **Leaves.** The lateral leaves sit on `ceil(leaves / leaves_per_node)` nodes evenly
//! spaced along the stem, turned by `twig.divergence_deg` from node to node, and leave
//! the stem at `twig.inclination_deg`; the first leaf points to the side of the site,
//! or to a random azimuth with `twig.radial`. A terminal leaf continues the stem. With
//! `twig.radial` the plane of a leaf contains the stem; otherwise its upper side faces
//! the upper side of the site. Each leaf of a variant draws a size, a small rotation
//! and a shade from the amounts of the species (`size_variation`,
//! `orientation_variation_deg`, `brightness_variation`), which is what makes the
//! variants differ.
//!
//! **Stem.** A three-sided pyramid from the base to the tip, in two segments when the
//! twig bends. It belongs to the leaf part of the mesh and takes the colour of young
//! bark through the vertex colours: the base colour of the leaf material is, per
//! channel, the larger of the leaf and stem colours, and every vertex carries the
//! ratio of its own colour to that base as its tint.
//!
//! **Fins.** `twig.fins` flat strips along the whole stem, evenly turned around it:
//! `twig.fin_width` wide on each side at the base and a little narrower at the tip,
//! darkened by `twig.fin_shade`, two triangles each (four when the twig bends). The fins
//! of successive nodes join into a ribbon, which gives a needle-clad shoot its bulk.
//!
//! **Texture atlas.** Texture coordinates point into the leaf atlas of the species
//! (`Foliage::atlas`): without a twig there is one variant per leaf cell of the atlas,
//! each leaf of a twig takes the cell `(variant + leaf) mod cells`, the stem samples the
//! opaque stalk at `LeafAtlas::STEM_UV` of the first cell, and the fins span the needle
//! spray cell, `u` across and `v` along the twig. The geometry does not depend on the
//! atlas.
//!
//! **Bare twigs.** With `foliage.bare` a variant is its stem and, where each lateral leaf
//! was, a side shoot `twig.spur_length` of the twig long that leaves the stem as the leaf
//! did: a three-sided pyramid that starts on the stem mesh, as thick as the mesh is there.
//! They stand for the finest orders of branching, which the skeleton does not hold. The
//! material takes the colour of young bark, and a bare twig does not flutter.
//!
//! Every variant has the same number of vertices and indices, so instances keep a fixed
//! size in the buffers. The variants depend on the species, the tolerance and the mesh
//! seed only.

use crate::leaf::{LeafTemplate, midrib};
use arbrume_core::math::DetMath;
use arbrume_core::rng::{Rng, Stream};
use arbrume_core::species::{Bark, Foliage, LeafAtlas, LeafGeometry};
use glam::Vec3;
use std::f32::consts::TAU;

/// Bend in radians above which the stem gets a second segment.
const STEM_BEND: f32 = 0.6;

/// Fraction by which a fin narrows from the base of the stem to its tip.
const FIN_TAPER: f32 = 0.25;

/// Stream of the unevenness of the side shoots of a bare twig.
const SPUR: Stream = Stream::custom(0x500);

/// The variants of the foliage template of one mesh.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TemplateSet {
    /// The variants, all with the same vertex and index counts. Never empty once built.
    pub variants: Vec<LeafTemplate>,
    /// Base colour of the leaf material.
    pub base_color: [f32; 3],
    /// Number of leading vertices of each variant that belong to the twig stem; 0
    /// without a twig or without a stem.
    pub stem_vertices: usize,
    /// Per variant and vertex, the distance of the vertex from the attachment point of
    /// the instance divided by the largest such distance of the variant, in `[0, 1]`.
    pub flutter: Vec<Vec<f32>>,
}

/// Frame of one leaf on a twig.
#[derive(Debug, Clone, Copy)]
struct LeafFrame {
    origin: Vec3,
    forward: Vec3,
    up: Vec3,
    scale: f32,
    tint: [f32; 3],
}

/// Builds one variant.
struct TwigBuilder<'a> {
    foliage: &'a Foliage,
    leaf: &'a LeafTemplate,
    /// Twig length in leaf lengths.
    length: f32,
    /// Bend of the stem in radians.
    bend: f32,
    /// Tint of a leaf of full brightness.
    leaf_tint: [f32; 3],
    /// Tint of the stem.
    stem_tint: [f32; 3],
    /// Factor on the size of every leaf, above 1 when the twig keeps fewer leaves.
    leaf_scale: f32,
    /// Leaves on the twig, at most `twig.leaves`.
    leaves: u32,
    /// Texture atlas of the leaves.
    atlas: LeafAtlas,
    /// Index of the variant, which shifts the atlas cell of each leaf.
    variant: u32,
    out: LeafTemplate,
}

impl TwigBuilder<'_> {
    /// Point, tangent and upper normal of the stem at the relative position `t`.
    fn stem_frame(&self, t: f32) -> (Vec3, Vec3, Vec3) {
        let (point, up) = midrib(t, self.bend);
        let tangent = Vec3::Y.cross(up);
        (point * self.length, tangent, up)
    }

    /// Appends the species leaf in `frame`, textured with atlas cell `cell`.
    fn add_leaf(&mut self, frame: &LeafFrame, cell: u32) {
        let across = frame.up.cross(frame.forward);
        let turn = |v: Vec3| frame.forward * v.x + across * v.y + frame.up * v.z;
        let base = self.out.positions.len() as u32;
        let (leaf, out) = (self.leaf, &mut self.out);
        let positions = leaf.positions.iter();
        out.positions
            .extend(positions.map(|&p| frame.origin + turn(p) * frame.scale));
        out.normals.extend(leaf.normals.iter().map(|&n| turn(n)));
        let atlas = self.atlas;
        out.uvs
            .extend(leaf.uvs.iter().map(|&uv| atlas.map(cell, uv)));
        out.tints
            .extend(std::iter::repeat_n(frame.tint, leaf.positions.len()));
        out.indices.extend(leaf.indices.iter().map(|i| base + i));
    }

    /// Frame of a leaf leaving the stem at `t` towards the azimuth `azimuth`, with the
    /// random size, attitude and shade of one leaf drawn from `rng`.
    fn leaf_frame(&self, t: f32, azimuth: Option<f32>, rng: &mut Rng) -> LeafFrame {
        let foliage = self.foliage;
        let twig = &foliage.twig;
        let (origin, tangent, up) = self.stem_frame(t);
        let side = up.cross(tangent);
        let (mut forward, mut normal) = (tangent, up);
        if let Some(azimuth) = azimuth {
            let (sin, cos) = azimuth.det_sin_cos();
            let radial = side * cos + up * sin;
            let (incline_sin, incline_cos) = twig.inclination_deg.to_radians().det_sin_cos();
            forward = tangent * incline_cos + radial * incline_sin;
            if twig.radial {
                normal = radial.cross(tangent);
            }
        }
        let turn = foliage.orientation_variation_deg.to_radians().det_tan();
        let across = normal.cross(forward).try_normalize().unwrap_or(side);
        let lift = forward.cross(across);
        let forward =
            (forward + across * (turn * rng.signed()) + lift * (turn * rng.signed())).normalize();
        let up = (lift + across * (turn * rng.signed()))
            .reject_from_normalized(forward)
            .try_normalize()
            .unwrap_or(lift);
        let shade = (0.5 * foliage.brightness_variation).mul_add(-rng.f32(), 1.0);
        LeafFrame {
            origin,
            forward,
            up,
            scale: self.leaf_scale * foliage.size_variation.mul_add(rng.signed(), 1.0),
            tint: self.leaf_tint.map(|channel| channel * shade),
        }
    }

    /// Adds the lateral leaves and the terminal leaf.
    fn leaves(&mut self, rng: &mut Rng) {
        let twig = self.foliage.twig;
        let terminal = u32::from(twig.terminal_leaf).min(self.leaves);
        let laterals = self.leaves - terminal;
        let per_node = u32::from(twig.leaves_per_node);
        let nodes = laterals.div_ceil(per_node).max(1);
        let phase = if twig.radial { rng.angle() } else { 0.0 };
        self.fins(phase);
        let span = if terminal > 0 { 0.92 } else { 1.0 };
        for index in 0..laterals {
            let (node, slot) = (index / per_node, index % per_node);
            let t = span * (node as f32 + 0.5) / nodes as f32;
            let azimuth = phase
                + node as f32 * twig.divergence_deg.to_radians()
                + TAU * slot as f32 / per_node as f32;
            let frame = self.leaf_frame(t, Some(azimuth), rng);
            self.add_leaf(&frame, self.leaf_cell(index));
        }
        if terminal > 0 {
            let frame = self.leaf_frame(1.0, None, rng);
            self.add_leaf(&frame, self.leaf_cell(laterals));
        }
    }

    /// Adds the side shoots of a bare twig, one per lateral leaf; all vertices are stem.
    fn spurs(&mut self, rng: &mut Rng) {
        let twig = self.foliage.twig;
        if twig.spur_length <= 0.0 {
            return;
        }
        let terminal = u32::from(twig.terminal_leaf).min(twig.leaves);
        let laterals = twig.leaves - terminal;
        let per_node = u32::from(twig.leaves_per_node);
        let nodes = laterals.div_ceil(per_node).max(1);
        let phase = if twig.radial { rng.angle() } else { 0.0 };
        let span = if terminal > 0 { 0.92 } else { 1.0 };
        for index in 0..laterals {
            let (node, slot) = (index / per_node, index % per_node);
            let (shift, reach) = self.uneven_spur(index);
            let t = span * (node as f32 + 0.5 + shift) / nodes as f32;
            let azimuth = phase
                + node as f32 * twig.divergence_deg.to_radians()
                + TAU * slot as f32 / per_node as f32;
            let frame = self.leaf_frame(t, Some(azimuth), rng);
            let across = frame.up.cross(frame.forward);
            let (origin, radius) = self.stem_mesh_at(t);
            let base = self.out.positions.len() as u32;
            for corner in 0..3 {
                let (sin, cos) = (TAU * corner as f32 / 3.0).det_sin_cos();
                let radial = across * cos + frame.up * sin;
                self.vertex(origin + radial * radius, radial);
            }
            let reach = self.length * twig.spur_length * frame.scale / self.leaf_scale * reach;
            let apex = self.vertex(origin + frame.forward * reach, frame.forward);
            for corner in 0..3 {
                let indices = &mut self.out.indices;
                indices.extend([base + corner, base + (corner + 1) % 3, apex]);
            }
        }
    }

    /// Shift along the stem, in node spacings, and factor on the length of side shoot
    /// `index` of a bare twig, both from the `irregularity` of the foliage.
    fn uneven_spur(&self, index: u32) -> (f32, f32) {
        let uneven = self.foliage.irregularity;
        if uneven <= 0.0 {
            return (0.0, 1.0);
        }
        let mut rng = Rng::new(u64::from(self.variant), index, SPUR);
        let shift = 0.45 * uneven * rng.signed();
        (shift, 1.0 + uneven * (1.3 * rng.f32() - 0.7))
    }

    /// Number of rings of the stem mesh.
    fn rings(&self) -> u32 {
        if self.bend.abs() > STEM_BEND { 2 } else { 1 }
    }

    /// Centre and radius of the stem mesh at `t`: the mesh is straight between its rings
    /// and its apex, so it leaves the arc of [`Self::stem_frame`].
    fn stem_mesh_at(&self, t: f32) -> (Vec3, f32) {
        let radius = self.foliage.twig.stem_radius / self.foliage.length;
        let rings = self.rings() as f32;
        let ring = (t * rings).floor().min(rings - 1.0);
        let (low, high) = (ring / rings, (ring + 1.0) / rings);
        let along = (t - low) * rings;
        let width = |at: f32| {
            if at >= 1.0 {
                0.0
            } else {
                radius * (1.0 - 0.6 * at)
            }
        };
        let centre = self.stem_frame(low).0.lerp(self.stem_frame(high).0, along);
        (centre, width(low) + (width(high) - width(low)) * along)
    }

    /// Adds the stem: rings of three vertices and an apex at the tip.
    fn stem(&mut self) {
        let radius = self.foliage.twig.stem_radius / self.foliage.length;
        if radius <= 0.0 {
            return;
        }
        let rings = self.rings();
        let base = self.out.positions.len() as u32;
        for ring in 0..rings {
            let t = ring as f32 / rings as f32;
            let (center, tangent, up) = self.stem_frame(t);
            let side = up.cross(tangent);
            for corner in 0..3 {
                let (sin, cos) = (TAU * corner as f32 / 3.0).det_sin_cos();
                let radial = side * cos + up * sin;
                self.vertex(center + radial * (radius * (1.0 - 0.6 * t)), radial);
            }
        }
        let (tip, tangent, _) = self.stem_frame(1.0);
        let apex = self.vertex(tip, tangent);
        for ring in 0..rings {
            let (low, high) = (base + 3 * ring, base + 3 * ring + 3);
            for corner in 0..3 {
                let next = (corner + 1) % 3;
                let indices = &mut self.out.indices;
                if ring + 1 == rings {
                    indices.extend([low + corner, low + next, apex]);
                } else {
                    indices.extend([low + corner, low + next, high + corner]);
                    indices.extend([low + next, high + next, high + corner]);
                }
            }
        }
    }

    /// Atlas cell of leaf `index` of the twig.
    const fn leaf_cell(&self, index: u32) -> u32 {
        (self.variant + index) % self.atlas.leaf_cells
    }

    /// Adds a stem vertex and returns its index.
    fn vertex(&mut self, position: Vec3, normal: Vec3) -> u32 {
        let uv = self.atlas.map(0, LeafAtlas::STEM_UV);
        self.tinted_vertex(position, normal, self.stem_tint, uv)
    }

    /// Adds a vertex that is not part of a leaf and returns its index.
    fn tinted_vertex(&mut self, position: Vec3, normal: Vec3, tint: [f32; 3], uv: [f32; 2]) -> u32 {
        let out = &mut self.out;
        out.positions.push(position);
        out.normals.push(normal);
        out.uvs.push(uv);
        out.tints.push(tint);
        (out.positions.len() - 1) as u32
    }

    /// Atlas coordinates of the point `uv` of a fin: in the spray cell, or the stalk of
    /// the first leaf cell for an atlas without one.
    fn fin_uv(&self, uv: [f32; 2]) -> [f32; 2] {
        match self.atlas.spray_cell() {
            Some(cell) => self.atlas.map(cell, uv),
            None => self.atlas.map(0, LeafAtlas::STEM_UV),
        }
    }

    /// Adds the fins, the first one at the azimuth `phase` around the stem.
    fn fins(&mut self, phase: f32) {
        let twig = self.foliage.twig;
        let half = twig.fin_width / self.foliage.length;
        let tint = self.leaf_tint.map(|channel| channel * twig.fin_shade);
        let spans: u32 = if self.bend.abs() > STEM_BEND { 2 } else { 1 };
        for fin in 0..twig.fins {
            let (sin, cos) =
                (phase + std::f32::consts::PI * fin as f32 / twig.fins as f32).det_sin_cos();
            let first = self.out.positions.len() as u32;
            for station in 0..=spans {
                let t = station as f32 / spans as f32;
                let (center, tangent, up) = self.stem_frame(t);
                let across = up.cross(tangent) * cos + up * sin;
                let normal = tangent.cross(across);
                let reach = across * (half * (1.0 - FIN_TAPER * t));
                let (low, high) = (self.fin_uv([0.0, t]), self.fin_uv([1.0, t]));
                self.tinted_vertex(center - reach, normal, tint, low);
                self.tinted_vertex(center + reach, normal, tint, high);
            }
            for span in 0..spans {
                let (right, left) = (first + 2 * span, first + 2 * span + 1);
                self.out.indices.extend([right, right + 2, left]);
                self.out.indices.extend([left, right + 2, left + 2]);
            }
        }
    }
}

impl TemplateSet {
    /// Templates of the foliage of a species, for a mesh built with `tolerance` and
    /// `seed`. `bark` gives the colour of twig stems.
    ///
    /// The twig keeps `max(1, round(fraction n))` of its `n` leaves, enlarged by
    /// `sqrt(n / kept)` so that its leaf area is preserved. Blades are `widening` times as wide.
    pub(crate) fn thinned(
        foliage: &Foliage,
        bark: &Bark,
        tolerance: f32,
        seed: u64,
        fraction: f32,
        widening: f32,
    ) -> Self {
        if foliage.geometry == LeafGeometry::Ribbon && !foliage.twig.enabled() {
            return Self::ribbons(foliage, tolerance, widening);
        }
        let leaf = LeafTemplate::widened(foliage, tolerance, widening);
        let twig = &foliage.twig;
        let atlas = foliage.atlas();
        if !twig.enabled() {
            let flutter = flutter_of(&leaf);
            let variants: Vec<LeafTemplate> = (0..atlas.leaf_cells)
                .map(|cell| LeafTemplate {
                    uvs: leaf.uvs.iter().map(|&uv| atlas.map(cell, uv)).collect(),
                    ..leaf.clone()
                })
                .collect();
            return Self {
                flutter: vec![flutter; variants.len()],
                variants,
                base_color: foliage.peak_color(),
                stem_vertices: 0,
            };
        }
        let leaves = twig.kept_leaves(fraction);
        let leaf_scale = twig.leaf_scale(fraction);
        let stem = bark.color_at(0.0);
        let base_color = if foliage.bare {
            stem
        } else {
            foliage.material_color(bark)
        };
        let ratio =
            |color: [f32; 3]| std::array::from_fn(|channel| color[channel] / base_color[channel]);
        let mut stem_vertices = 0;
        let variants: Vec<LeafTemplate> = (0..twig.variants)
            .map(|variant| {
                let mut builder = TwigBuilder {
                    foliage,
                    leaf: &leaf,
                    length: twig.length / foliage.length,
                    bend: twig.bend_deg.to_radians(),
                    leaf_tint: ratio(foliage.peak_color()),
                    stem_tint: ratio(stem),
                    leaf_scale,
                    leaves,
                    atlas,
                    variant,
                    out: LeafTemplate::default(),
                };
                let mut rng = Rng::new(seed, u32::MAX - variant, Stream::FOLIAGE);
                builder.stem();
                stem_vertices = builder.out.positions.len();
                if foliage.bare {
                    builder.spurs(&mut rng);
                    stem_vertices = builder.out.positions.len();
                } else {
                    builder.leaves(&mut rng);
                }
                builder.out
            })
            .collect();
        let still = |v: &LeafTemplate| vec![0.0; v.positions.len()];
        let flutter = if foliage.bare {
            variants.iter().map(still).collect()
        } else {
            variants.iter().map(flutter_of).collect()
        };
        Self {
            variants,
            base_color,
            stem_vertices,
            flutter,
        }
    }

    /// One ribbon per leaf cell of the atlas, from nearly straight to bent half as much again
    /// as the species asks, so that the blades of a tuft do not all droop alike.
    fn ribbons(foliage: &Foliage, tolerance: f32, widening: f32) -> Self {
        let atlas = foliage.atlas();
        let most = atlas.leaf_cells.max(2) - 1;
        let variants: Vec<LeafTemplate> = (0..atlas.leaf_cells)
            .map(|cell| {
                let bend = 0.4 + 1.1 * cell as f32 / most as f32;
                let mut leaf = crate::ribbon::template(foliage, tolerance, widening, bend);
                leaf.uvs
                    .iter_mut()
                    .for_each(|uv| *uv = atlas.map(cell, *uv));
                leaf
            })
            .collect();
        Self {
            flutter: variants.iter().map(flutter_of).collect(),
            variants,
            base_color: foliage.peak_color(),
            stem_vertices: 0,
        }
    }

    /// Number of vertices and of indices of one instance.
    pub(crate) fn instance_counts(&self) -> (usize, usize) {
        self.variants
            .first()
            .map_or((0, 0), |v| (v.positions.len(), v.indices.len()))
    }
}

/// Distance of each vertex of `template` from its origin, divided by the largest.
pub(crate) fn flutter_of(template: &LeafTemplate) -> Vec<f32> {
    let reach = template
        .positions
        .iter()
        .map(|p| p.length())
        .fold(0.0_f32, f32::max);
    let scale = if reach > 0.0 { reach.recip() } else { 0.0 };
    template
        .positions
        .iter()
        .map(|p| (p.length() * scale).min(1.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::TemplateSet;
    use arbrume_core::species::Species;
    use glam::Vec3;

    fn set(foliage: &str) -> TemplateSet {
        let species = Species::from_toml_str(&format!("[foliage]\n{foliage}")).unwrap();
        TemplateSet::thinned(&species.foliage, &species.bark, 1e-4, 7, 1.0, 1.0)
    }

    #[test]
    fn without_a_twig_the_set_is_the_single_leaf() {
        let set = set("segments = 3");
        assert_eq!(set.variants.len(), 4, "one variant per atlas cell");
        assert!(
            set.variants
                .iter()
                .all(|v| v.positions == set.variants[0].positions)
        );
        assert_ne!(set.variants[0].uvs, set.variants[1].uvs);
        assert_eq!(set.instance_counts(), (8 + 3, 24 + 3));
        let bits = |color: [f32; 3]| color.map(f32::to_bits);
        assert!(
            set.variants[0]
                .tints
                .iter()
                .all(|&t| bits(t) == bits([1.0; 3]))
        );
        assert_eq!(set.variants[0].tints.len(), 11);
        assert_eq!(bits(set.base_color), bits(Species::default().foliage.color));
    }

    #[test]
    fn a_twig_bakes_its_leaves_and_stem_into_equal_sized_variants() {
        let text = "segments = 2\npetiole_length = 0.0\n\
                    twig = { leaves = 5, length = 0.2, variants = 3, bend_deg = 0.0 }";
        let set = set(text);
        assert_eq!(set.variants.len(), 3);
        let (vertices, indices) = set.instance_counts();
        assert_eq!((vertices, indices), (4 + 5 * 5, 9 + 5 * 12));
        for variant in &set.variants {
            assert_eq!(variant.positions.len(), vertices);
            assert_eq!(variant.normals.len(), vertices);
            assert_eq!(variant.tints.len(), vertices);
            assert_eq!(variant.indices.len(), indices);
            assert!(variant.indices.iter().all(|&i| (i as usize) < vertices));
            let unit = |n: &glam::Vec3| (n.length() - 1.0).abs() < 1e-4;
            assert!(variant.normals.iter().all(unit));
            let tinted = |tint: &[f32; 3]| tint.iter().all(|c| (0.0..=1.0).contains(c));
            assert!(variant.tints.iter().all(tinted));
        }
        assert_ne!(set.variants[0].positions, set.variants[1].positions);
        let length = 0.2 / Species::default().foliage.length;
        let reach = set.variants[0].positions.iter().map(|p| p.x);
        assert!(reach.fold(0.0, f32::max) > length);
    }

    #[test]
    fn texture_coordinates_stay_in_their_atlas_cells() {
        let species = Species::from_toml_str(
            "[foliage]
texture_variants = 3
             twig = { leaves = 5, fins = 2, fin_width = 0.03, variants = 2 }",
        )
        .unwrap();
        let atlas = species.foliage.atlas();
        assert_eq!(atlas.spray_cell(), Some(3));
        let set = TemplateSet::thinned(&species.foliage, &species.bark, 1e-4, 7, 1.0, 1.0);
        let cells: Vec<[f32; 4]> = (0..4).map(|cell| atlas.cell_rect(cell)).collect();
        let inside = |uv: &[f32; 2], r: &[f32; 4]| {
            (r[0] - 1e-6..=r[2] + 1e-6).contains(&uv[0])
                && (r[1] - 1e-6..=r[3] + 1e-6).contains(&uv[1])
        };
        for variant in &set.variants {
            assert!(
                variant
                    .uvs
                    .iter()
                    .all(|uv| cells.iter().any(|r| inside(uv, r)))
            );
            assert!(
                variant.uvs.iter().any(|uv| inside(uv, &cells[3])),
                "fins use the spray"
            );
        }
    }

    #[test]
    fn a_bare_twig_is_a_stem_with_one_side_shoot_per_lateral_leaf() {
        let bare = set("bare = true\ntwig = { leaves = 5, bend_deg = 0.0 }");
        let (vertices, indices) = bare.instance_counts();
        assert_eq!((vertices, indices), (4 + 4 * 4, 9 + 4 * 9));
        assert_eq!(bare.stem_vertices, vertices);
        let reach = |set: &TemplateSet| {
            let sides = set.variants[0].positions.iter().map(|p| p.y.abs());
            sides.fold(0.0, f32::max)
        };
        let long = set("bare = true\ntwig = { leaves = 5, bend_deg = 0.0, spur_length = 1.2 }");
        assert!(reach(&long) > 1.5 * reach(&bare));
        let none = set("bare = true\ntwig = { leaves = 5, bend_deg = 0.0, spur_length = 0.0 }");
        assert_eq!(none.instance_counts(), (4, 9));
        assert!(bare.flutter[0].iter().all(|&f| f == 0.0));
        let variant = &bare.variants[0];
        let tip = variant.positions[3].x;
        for spur in 0..4 {
            let corners = &variant.positions[4 + 4 * spur..][..3];
            let centre = corners.iter().sum::<Vec3>() / 3.0;
            let expected = 0.92 * (spur as f32 + 0.5) / 4.0 * tip;
            assert!((centre - Vec3::X * expected).length() < 1e-4, "{centre}");
            let apex = variant.positions[4 + 4 * spur + 3];
            let axis = (centre + apex) / 2.0;
            for triangle in variant.indices[9 + 9 * spur..][..9].chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| variant.positions[triangle[k] as usize]);
                assert!((b - a).cross(c - a).dot((a + b + c) / 3.0 - axis) > 0.0);
            }
        }
    }

    #[test]
    fn an_irregular_bare_twig_has_uneven_side_shoots_and_the_same_counts() {
        let text = "bare = true\norientation_variation_deg = 0.0\nsize_variation = 0.0\n\
                    twig = { leaves = 5, bend_deg = 0.0 }\n";
        let even = set(text);
        let uneven = set(&format!("irregularity = 1.0\n{text}"));
        assert_eq!(even.instance_counts(), uneven.instance_counts());
        let lengths = |set: &TemplateSet| -> Vec<f32> {
            let spur = |index: usize| &set.variants[0].positions[4 + 4 * index..][..4];
            let length = |p: &[Vec3]| (p[3] - (p[0] + p[1] + p[2]) / 3.0).length();
            (0..4).map(|index| length(spur(index))).collect()
        };
        let spread = |lengths: Vec<f32>| {
            let most = lengths.iter().copied().fold(0.0, f32::max);
            most / lengths.iter().copied().fold(f32::MAX, f32::min)
        };
        assert!(spread(lengths(&even)) < 1.001);
        assert!(spread(lengths(&uneven)) > 1.3);
    }

    #[test]
    fn a_bent_twig_droops_and_has_a_longer_stem_mesh() {
        let straight = set("twig = { leaves = 3, bend_deg = 0.0 }");
        let bent = set("twig = { leaves = 3, bend_deg = 60.0 }");
        let (straight_vertices, _) = straight.instance_counts();
        let (bent_vertices, _) = bent.instance_counts();
        assert_eq!(bent_vertices, straight_vertices + 3);
        let lowest = |set: &TemplateSet| {
            let heights = set.variants[0].positions.iter().map(|p| p.z);
            heights.fold(f32::MAX, f32::min)
        };
        assert!(lowest(&bent) < lowest(&straight) - 0.2);
    }

    #[test]
    fn stem_colour_raises_the_base_colour_where_it_is_brighter() {
        let species = Species::from_toml_str(
            "[foliage]\ncolor = [0.05, 0.3, 0.05]\ntwig = { leaves = 2 }\n\
             [bark]\ncolor = [0.2, 0.1, 0.02]\n",
        )
        .unwrap();
        let set = TemplateSet::thinned(&species.foliage, &species.bark, 1e-4, 1, 1.0, 1.0);
        assert_eq!(
            set.base_color.map(f32::to_bits),
            [0.2_f32, 0.3, 0.05].map(f32::to_bits)
        );
        let stem = set.variants[0].tints[0];
        assert!((stem[0] - 1.0).abs() < 1e-6 && (stem[1] - 1.0 / 3.0).abs() < 1e-6);
    }
}
