//! Dense plants without their inside: what no viewer outside can see is left out, and a
//! dark opaque core stands for it.
//!
//! For a clipped hedge, a topiary or any other crown closed by its leaves. [`hollow`]
//! works on a finished mesh, in two steps:
//!
//! 1. **Core.** The foliage is voxelized; gaps narrower than `gap` are closed, and what
//!    cannot be reached from outside is the body of the plant. The core is the part of it
//!    `depth` meters under its surface, to within a voxel, meshed as one closed surface with the
//!    method of surface nets (Gibson 1998). It lies inside the plant by construction, as
//!    the inner occluders of Silvennoinen et al. (2014) do. Its colour is the mean colour
//!    of the foliage times the light that reaches it. It hides what is behind it, and can
//!    serve as a collision body.
//! 2. **Visibility.** The plant and its core are drawn from many directions around. A leaf,
//!    a flower or a twig stem no view shows is left out, and so is the bark no view shows.
//!    Gasch et al. (2020) order the leaves they remove the same way and find that foliage
//!    is emptied from the inside out.
//!
//! What is left keeps its size and place, so the plant looks the same from outside. A
//! crown with wide openings would show the core: there [`HollowOptions::core`] is to be
//! turned off.

use crate::Bounds3;
use crate::atlas::add_wind;
use crate::body::{Body, body_of};
use crate::impostor::frame_axes;
use arbrume_core::math::DetMath;
use arbrume_core::mesh::{CORE_MATERIAL, Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_raster::raster::{DrawCall, NO_TRIANGLE, rasterize};
use arbrume_raster::{AlphaTest, Texture, VisibilityBuffer};
use glam::{Mat4, Vec3, Vec4};
use rayon::prelude::*;

/// Most samples along each side of a view.
const MAX_SIDE: u32 = 2048;

/// Controls of [`hollow`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HollowOptions {
    /// Add the opaque core.
    pub core: bool,
    /// Distance in meters from the surface of the foliage to the core.
    pub depth: f32,
    /// Widest gap between leaves, in meters, that counts as closed.
    pub gap: f32,
    /// Size of a voxel, in meters; larger for a plant more than 256 voxels long.
    pub cell: f32,
    /// Number of directions the plant is seen from.
    pub views: u32,
    /// Lowest of these directions, in degrees above the horizon; negative from below.
    pub lowest_deg: f32,
    /// Size in meters of a sample of a view.
    pub pixel: f32,
    /// Fewest samples, over all views, that a leaf, a flower or a triangle of bark must
    /// show to stay: what is only glimpsed between the others is left out too.
    pub glimpse: u32,
}

impl Default for HollowOptions {
    fn default() -> Self {
        Self {
            core: true,
            depth: 0.3,
            gap: 0.2,
            cell: 0.08,
            views: 96,
            lowest_deg: -30.0,
            pixel: 0.005,
            glimpse: 30,
        }
    }
}

/// `mesh` without what cannot be seen from outside, and with its core as a last part. See
/// the [module documentation](self). A mesh without foliage gets no core.
#[must_use]
pub fn hollow(mesh: &TreeMesh, options: &HollowOptions) -> TreeMesh {
    let Some(bounds) = Bounds3::of(mesh) else {
        return mesh.clone();
    };
    let mut parts: Vec<MeshPart> = mesh.parts.clone();
    let body = (options.core).then(|| body_of(mesh, &bounds, options));
    parts.extend(body.flatten().map(|body| core_part(mesh, &body)));
    let seen = seen(&parts, &bounds, options);
    let mut first = 0;
    for part in &mut parts {
        let count = part.buffers.triangle_count();
        let seen = &seen[first..first + count];
        first += count;
        if !part.is_core() {
            let keep = if part.kind == PartKind::Bark {
                around(&part.buffers, seen, options.glimpse)
            } else {
                pieces(&part.buffers, seen, options.glimpse)
            };
            part.buffers = kept(&part.buffers, &keep);
        }
    }
    parts.retain(|part| !part.buffers.indices.is_empty());
    TreeMesh {
        parts,
        wind: mesh.wind.clone(),
    }
}

/// Mean linear colour of the foliage of `mesh`, by area.
fn foliage_color(mesh: &TreeMesh) -> Vec3 {
    let (mut sum, mut total) = (Vec3::ZERO, 0.0);
    let foliage = |part: &&MeshPart| part.kind == PartKind::Leaf && !part.is_flowers();
    for part in mesh.parts.iter().filter(foliage) {
        let base = Vec4::from(part.material.base_color).truncate();
        for tri in part.buffers.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| Vec3::from(part.buffers.positions[i as usize]));
            let area = (b - a).cross(c - a).length();
            let tint = part.buffers.colors.get(tri[0] as usize);
            sum += area * base * tint.map_or(Vec3::ONE, |&t| Vec4::from(t).truncate());
            total += area;
        }
    }
    sum / total.max(f32::MIN_POSITIVE)
}

/// The core of `mesh` as a part. It sways with the first stem when there is wind data.
fn core_part(mesh: &TreeMesh, body: &Body) -> MeshPart {
    let color = foliage_color(mesh);
    let count = body.positions.len();
    let mut buffers = MeshBuffers {
        positions: body.positions.iter().map(Vec3::to_array).collect(),
        normals: body.normals.iter().map(Vec3::to_array).collect(),
        uvs: vec![[0.0; 2]; count],
        colors: (body.light.iter().map(|&light| [light, light, light, 1.0])).collect(),
        wind: Vec::new(),
        indices: body.indices.clone(),
    };
    add_wind(mesh, &mut buffers);
    MeshPart {
        kind: PartKind::Bark,
        material: Material {
            name: CORE_MATERIAL.to_owned(),
            base_color: color.extend(1.0).to_array(),
            roughness: 1.0,
            double_sided: false,
            alpha_cutoff: None,
            base_color_texture: None,
            normal_texture: None,
            roughness_texture: None,
        },
        buffers,
    }
}

/// Directions towards `count` viewers spread evenly over the sphere above `lowest_deg`.
fn viewers(count: u32, lowest_deg: f32) -> Vec<Vec3> {
    let lowest = lowest_deg.clamp(-90.0, 89.0).to_radians().det_sin();
    let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    (0..count)
        .map(|i| {
            let y = lowest + (1.0 - lowest) * (i as f32 + 0.5) / count as f32;
            let ring = (1.0 - y * y).max(0.0).sqrt();
            let (sin, cos) = (golden * i as f32).det_sin_cos();
            Vec3::new(ring * cos, y, ring * sin)
        })
        .collect()
}

/// Number of samples that show each triangle of `parts` over all views, all parts in a
/// row.
fn seen(parts: &[MeshPart], bounds: &Bounds3, options: &HollowOptions) -> Vec<u32> {
    let total: usize = parts.iter().map(|p| p.buffers.triangle_count()).sum();
    let radius = bounds.radius().max(1e-3);
    let side = (2.0 * radius / options.pixel.max(1e-4)).ceil().max(1.0);
    let side = (side as u32).min(MAX_SIDE);
    let textures: Vec<Option<Texture>> = (parts.iter())
        .map(|part| {
            let masked = part.material.alpha_cutoff.is_some();
            let bytes = part.material.base_color_texture.as_ref();
            Texture::from_png(bytes.filter(|_| masked)?, true)
        })
        .collect();
    let view = |towards: Vec3| {
        let (right, up) = frame_axes(towards);
        let rows = [right / radius, up / radius, -towards / (2.0 * radius)];
        let center = bounds.center();
        let to_clip = Mat4::from_cols(
            Vec4::new(rows[0].x, rows[1].x, rows[2].x, 0.0),
            Vec4::new(rows[0].y, rows[1].y, rows[2].y, 0.0),
            Vec4::new(rows[0].z, rows[1].z, rows[2].z, 0.0),
            Vec4::new(
                -center.dot(rows[0]),
                -center.dot(rows[1]),
                0.5 - center.dot(rows[2]),
                1.0,
            ),
        );
        draw(parts, &textures, &to_clip, side)
    };
    viewers(options.views, options.lowest_deg)
        .into_par_iter()
        .map(view)
        .fold(
            || vec![0_u32; total],
            |mut seen, ids| {
                for id in ids {
                    seen[id as usize] += 1;
                }
                seen
            },
        )
        .reduce(
            || vec![0_u32; total],
            |mut a, b| {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                a
            },
        )
}

/// The triangle of `parts` that each covered sample of one view shows.
fn draw(parts: &[MeshPart], textures: &[Option<Texture>], to_clip: &Mat4, side: u32) -> Vec<u32> {
    let mut buffer = VisibilityBuffer::new(side, side);
    let mut first_id = 0;
    let mut clip = Vec::new();
    for (part, texture) in parts.iter().zip(textures) {
        let buffers = &part.buffers;
        clip.clear();
        let project = |&p: &[f32; 3]| *to_clip * Vec3::from(p).extend(1.0);
        clip.extend(buffers.positions.iter().map(project));
        let alpha = texture.as_ref().map(|texture| AlphaTest {
            texture,
            uvs: &buffers.uvs,
            cutoff: part.material.alpha_cutoff.unwrap_or(0.0),
        });
        let call = DrawCall {
            clip: &clip,
            indices: &buffers.indices,
            cull_back: false,
            first_id,
            mask: None,
            alpha,
        };
        rasterize(&mut buffer, &call);
        first_id += buffers.triangle_count() as u32;
    }
    buffer.id.retain(|&id| id != NO_TRIANGLE);
    buffer.id
}

/// The triangles of `buffers` that share a vertex with one `seen` in `glimpse` samples.
fn around(buffers: &MeshBuffers, seen: &[u32], glimpse: u32) -> Vec<bool> {
    let triangles = buffers.indices.as_chunks::<3>().0;
    let mut near = vec![false; buffers.positions.len()];
    for (tri, _) in triangles.iter().zip(seen).filter(|(_, s)| **s >= glimpse) {
        for &i in tri {
            near[i as usize] = true;
        }
    }
    let kept = |tri: &[u32; 3]| tri.iter().any(|&i| near[i as usize]);
    triangles.iter().map(kept).collect()
}

/// The triangles of the connected pieces of `buffers` `seen` in `glimpse` samples.
fn pieces(buffers: &MeshBuffers, seen: &[u32], glimpse: u32) -> Vec<bool> {
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            let above = parent[parent[i as usize] as usize];
            parent[i as usize] = above;
            i = above;
        }
        i
    }
    let triangles = buffers.indices.as_chunks::<3>().0;
    let mut parent: Vec<u32> = (0..buffers.positions.len() as u32).collect();
    for &[a, b, c] in triangles {
        let to = root(&mut parent, a);
        for i in [b, c] {
            let from = root(&mut parent, i);
            parent[from as usize] = to;
        }
    }
    let mut shown = vec![0; parent.len()];
    for (&[a, ..], seen) in triangles.iter().zip(seen) {
        shown[root(&mut parent, a) as usize] += seen;
    }
    (triangles.iter())
        .map(|&[a, ..]| shown[root(&mut parent, a) as usize] >= glimpse)
        .collect()
}

/// The entries `order` of `values`, none for an attribute the mesh does not have.
fn pick<T: Copy>(order: &[usize], values: &[T]) -> Vec<T> {
    if values.is_empty() {
        return Vec::new();
    }
    order.iter().map(|&i| values[i]).collect()
}

/// `buffers` with the triangles in `keep` only, and the vertices they use.
fn kept(buffers: &MeshBuffers, keep: &[bool]) -> MeshBuffers {
    const UNUSED: u32 = u32::MAX;
    let mut index = vec![UNUSED; buffers.positions.len()];
    let mut order = Vec::new();
    let mut indices = Vec::new();
    let triangles = buffers.indices.as_chunks::<3>().0.iter().zip(keep);
    for &i in triangles
        .filter(|(_, keep)| **keep)
        .flat_map(|(tri, _)| tri)
    {
        let slot = &mut index[i as usize];
        if *slot == UNUSED {
            *slot = order.len() as u32;
            order.push(i as usize);
        }
        indices.push(*slot);
    }
    MeshBuffers {
        positions: pick(&order, &buffers.positions),
        normals: pick(&order, &buffers.normals),
        uvs: pick(&order, &buffers.uvs),
        colors: pick(&order, &buffers.colors),
        wind: pick(&order, &buffers.wind),
        indices,
    }
}
