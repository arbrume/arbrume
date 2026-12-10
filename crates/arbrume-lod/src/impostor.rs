//! Octahedral impostors: a plant seen from many directions over the upper hemisphere,
//! one frame per direction in a square grid of an atlas.
//!
//! Directions are laid out by the hemi-octahedral map: a unit vector `d` with `d.y >= 0`
//! goes to `(u, v) = (x + z, x - z)` where `(x, z) = (d.x, d.z) / (|d.x| + |d.y| + |d.z|)`,
//! a square of `[-1, 1]^2` whose centre looks straight down and whose border looks
//! horizontally. Frame `(i, j)` of a grid of `n` frames per side is the view from the
//! direction of `(u, v) = (2 i / (n - 1) - 1, 2 j / (n - 1) - 1)`, so the four corners
//! are the views from `+X`, `+Z`, `-X` and `-Z` (Brucks 2018 and the impostors of most
//! engines). Each frame is an orthographic view of the bounding sphere of the plant, of
//! radius `r` around its centre `c`: its image right is `Y x d` normalized (`-Z x d` when
//! `d` is vertical), its image up `d x right`, its texel `(x, y)` at
//! `c + r (2 (x + 0.5) / s - 1) right + r (1 - 2 (y + 0.5) / s) up` for frames of `s`
//! texels.
//!
//! Two PNG images come out, like the atlas of a billboard: base colour (albedo in sRGB,
//! coverage in alpha) and normal, which holds the normal in the frame of the plant
//! (`x, y, z` mapped from `[-1, 1]` to `[0, 255]`) and in alpha the height of the surface
//! above the plane of the frame through `c`, `0.5 + 0.5 h / r`.
//!
//! Coverage is dithered: a texel is opaque where its coverage exceeds a threshold drawn
//! from interleaved gradient noise, else empty. Each texel then passes the alpha test
//! with probability equal to its coverage, whatever its colour, so the alpha-weighted
//! colour of the frame is kept; scaling alpha before a threshold would keep the most
//! covered texels, the solid limbs of a conifer rather than its sparse needles (van
//! Antwerpen et al. 2026 dither the opacity of far foliage for the same reason). The
//! normal is the mean of the unit normals of the covered samples, not renormalized: its
//! length measures their spread, and the hemisphere lighting of a renderer, linear in the
//! normal, stays exact for the texel (Zhou et al. 2025 make the same point for aggregates).
//!
//! A renderer that knows the layout draws a camera-facing quad of side `2 r` at `c` and
//! blends the three frames nearest to the view direction. A glTF reader that does not
//! still gets a usable level: the part is one vertical quad facing `+Z` textured with the
//! frame seen from `+Z`, in whose tangent frame the stored normals are correct.

use crate::Bounds3;
use crate::atlas::{Images, add_wind, encode};
use arbrume_core::mesh::{Material, MeshBuffers, MeshPart, PartKind, TreeMesh};
use arbrume_raster::camera::{Camera, Projection};
use arbrume_raster::{Background, Lighting, Renderer, Scene};
use glam::{Vec2, Vec3};

/// Controls of [`bake_impostor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpostorOptions {
    /// Frames along each side of the grid (at least 2).
    pub frames: u32,
    /// Side of one frame in texels.
    pub frame_size: u32,
    /// Samples per texel along each axis when baking.
    pub supersampling: u32,
    /// Alpha cutoff of the material. The alpha of each frame is scaled so that the
    /// share of its texels at or above the cutoff is its mean coverage.
    pub alpha_cutoff: f32,
}

impl Default for ImpostorOptions {
    /// Eight by eight frames of 128 texels (a 1024-texel atlas), 3 by 3 samples per
    /// texel, cutoff 0.5.
    fn default() -> Self {
        Self {
            frames: 8,
            frame_size: 128,
            supersampling: 3,
            alpha_cutoff: 0.5,
        }
    }
}

/// The result of [`bake_impostor`].
#[derive(Debug, Clone, PartialEq)]
pub struct Impostor {
    /// The fallback quad with the atlas as base colour and normal textures.
    pub part: MeshPart,
    /// Frames along each side of the grid.
    pub frames: u32,
    /// Side of a frame in texels.
    pub frame_size: u32,
    /// Centre of the bounding sphere, in the frame of the plant.
    pub center: [f32; 3],
    /// Radius of the bounding sphere.
    pub radius: f32,
    /// Height of the plant on screen, in pixels, up to which a frame is not magnified.
    pub max_screen_height: f32,
}

/// The view direction of grid point `(u, v)` of `[-1, 1]^2`.
#[must_use]
pub fn direction(u: f32, v: f32) -> Vec3 {
    let (x, z) = (f32::midpoint(u, v), 0.5 * (u - v));
    Vec3::new(x, (1.0 - x.abs() - z.abs()).max(0.0), z).normalize()
}

/// The grid point of view direction `d` (its `y` clamped to the upper hemisphere).
#[must_use]
pub fn grid_point(d: Vec3) -> Vec2 {
    let d = Vec3::new(d.x, d.y.max(0.0), d.z);
    let sum = (d.x.abs() + d.y + d.z.abs()).max(1e-6);
    let (x, z) = (d.x / sum, d.z / sum);
    Vec2::new(x + z, x - z)
}

/// Image right and up of the frame seen from direction `d`.
#[must_use]
pub fn frame_axes(d: Vec3) -> (Vec3, Vec3) {
    let right = Vec3::Y
        .cross(d)
        .try_normalize()
        .unwrap_or_else(|| Vec3::NEG_Z.cross(d).normalize());
    (right, d.cross(right))
}

/// Lighting that renders the albedo alone, as for billboards.
fn flat_lighting() -> Lighting {
    Lighting {
        sun_color: [0.0; 3],
        sky_color: [1.0; 3],
        bounce_color: [1.0; 3],
        shadows: false,
        occlusion_cells: 0,
        sky_occlusion: 0.0,
        leaf_translucency: 0.0,
        exposure: 1.0,
        ..Lighting::default()
    }
}

/// The orthographic scene of the frame seen from `view`, and the camera distance.
fn frame_scene(view: Vec3, center: Vec3, radius: f32, options: &ImpostorOptions) -> (Scene, f32) {
    let (_, up) = frame_axes(view);
    let distance = 3.0 * radius;
    let scene = Scene {
        camera: Camera {
            eye: center + view * distance,
            target: center,
            up,
            projection: Projection::Orthographic { half_size: radius },
            near: distance - 1.5 * radius,
            far: distance + 1.5 * radius,
        },
        width: options.frame_size,
        height: options.frame_size,
        supersampling: options.supersampling.max(1),
        lighting: flat_lighting(),
        background: Background::Transparent,
        ground: None,
    };
    (scene, distance)
}

/// Renders frame `(column, row)` into `images`.
fn bake_frame(
    renderer: &mut Renderer,
    mesh: &TreeMesh,
    images: &mut Images,
    (column, row): (u32, u32),
    (center, radius, options): (Vec3, f32, &ImpostorOptions),
) {
    let last = (options.frames - 1) as f32;
    let view = direction(
        2.0 * column as f32 / last - 1.0,
        2.0 * row as f32 / last - 1.0,
    );
    let (scene, distance) = frame_scene(view, center, radius, options);
    let target = renderer.render(mesh, &scene);
    let span = scene.camera.far - scene.camera.near;
    let side = options.frame_size;
    for y in 0..side {
        for x in 0..side {
            let source = (y * side + x) as usize;
            let alpha = target.coverage[source];
            if alpha <= 0.0 {
                continue;
            }
            let at = ((row * side + y) * images.side + column * side + x) as usize;
            let albedo = target.albedo[source];
            images.color[at] = [albedo[0], albedo[1], albedo[2], alpha];
            let normal = target.normal[source];
            let height = distance - (scene.camera.near + target.depth[source] * span);
            let depth = 0.5 + 0.5 * (height / radius).clamp(-1.0, 1.0);
            images.normal[at] = [
                normal[0] * 0.5 + 0.5,
                normal[1] * 0.5 + 0.5,
                normal[2] * 0.5 + 0.5,
                depth,
            ];
        }
    }
    dither_coverage(images, (column, row), side);
}

/// Threshold in `[0, 1)` of texel `(x, y)` of a frame: interleaved gradient noise
/// (Jimenez 2014), which spreads the opaque texels of a uniform coverage evenly.
fn threshold(x: u32, y: u32) -> f32 {
    let v = 0.067_110_56 * x as f32 + 0.005_837_15 * y as f32;
    (52.982_918 * v.fract()).fract()
}

/// Replaces the coverage of each texel of frame `(i, j)` (of `s` by `s` texels) by 1
/// where it exceeds the texel's [`threshold`], 0 elsewhere.
fn dither_coverage(images: &mut Images, (i, j): (u32, u32), s: u32) {
    let side = images.side;
    for y in 0..s {
        for x in 0..s {
            let texel = &mut images.color[((j * s + y) * side + i * s + x) as usize][3];
            *texel = if *texel > threshold(x, y) { 1.0 } else { 0.0 };
        }
    }
}

/// The vertical quad facing `+Z`, textured with the frame seen from `+Z`.
fn fallback_quad(center: Vec3, radius: f32, options: &ImpostorOptions) -> MeshBuffers {
    let n = options.frames as f32;
    let (u0, u1, v0, v1) = ((n - 1.0) / n, 1.0, 0.0, 1.0 / n);
    let mut buffers = MeshBuffers::default();
    for (sx, sy, u, v) in [
        (-1.0, -1.0, u0, v1),
        (1.0, -1.0, u1, v1),
        (1.0, 1.0, u1, v0),
        (-1.0, 1.0, u0, v0),
    ] {
        let p = center + Vec3::new(sx * radius, sy * radius, 0.0);
        buffers.positions.push(p.to_array());
        buffers.normals.push([0.0, 0.0, 1.0]);
        buffers.uvs.push([u, v]);
    }
    buffers.indices.extend([0, 1, 2, 0, 2, 3]);
    buffers
}

/// Bakes the octahedral impostor of `mesh`. `None` for a mesh without triangles.
#[must_use]
pub fn bake_impostor(mesh: &TreeMesh, options: &ImpostorOptions) -> Option<Impostor> {
    let bounds = Bounds3::of(mesh)?;
    let options = ImpostorOptions {
        frames: options.frames.max(2),
        frame_size: options.frame_size.max(4),
        ..*options
    };
    let (center, radius) = (bounds.center(), bounds.radius());
    let side = options.frames * options.frame_size;
    let count = (side * side) as usize;
    let mut images = Images {
        side,
        color: vec![[0.0; 4]; count],
        normal: vec![[0.0; 4]; count],
    };
    let mut renderer = Renderer::new();
    for j in 0..options.frames {
        for i in 0..options.frames {
            bake_frame(
                &mut renderer,
                mesh,
                &mut images,
                (i, j),
                (center, radius, &options),
            );
        }
    }
    images.dilate();
    let mut buffers = fallback_quad(center, radius, &options);
    add_wind(mesh, &mut buffers);
    let material = Material {
        name: "impostor".to_owned(),
        base_color: [1.0; 4],
        roughness: 0.9,
        double_sided: true,
        alpha_cutoff: Some(options.alpha_cutoff),
        base_color_texture: Some(encode(&images.color, side, true)),
        normal_texture: Some(encode(&images.normal, side, false)),
        roughness_texture: None,
    };
    let height = bounds.max.y - bounds.min.y;
    Some(Impostor {
        part: MeshPart {
            kind: PartKind::Billboard,
            material,
            buffers,
        },
        frames: options.frames,
        frame_size: options.frame_size,
        center: center.to_array(),
        radius,
        max_screen_height: height * options.frame_size as f32 / (2.0 * radius),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_maps_back_to_its_directions() {
        for (u, v) in [
            (0.3, -0.2),
            (1.0, -1.0),
            (-1.0, 1.0),
            (0.0, 0.0),
            (0.9, 0.05),
        ] {
            let point = grid_point(direction(u, v));
            assert!(
                (point - Vec2::new(u, v)).length() < 1e-4,
                "{u} {v} -> {point}"
            );
        }
        assert!((direction(1.0, -1.0) - Vec3::Z).length() < 1e-6);
        assert!((direction(1.0, 1.0) - Vec3::X).length() < 1e-6);
        assert!((direction(0.0, 0.0) - Vec3::Y).length() < 1e-6);
    }

    #[test]
    fn frame_axes_are_orthonormal_with_up_upwards() {
        for d in [Vec3::Z, Vec3::new(0.3, 0.8, -0.5).normalize(), Vec3::Y] {
            let (right, up) = frame_axes(d);
            assert!(right.dot(up).abs() < 1e-5 && right.dot(d).abs() < 1e-5);
            assert!((right.length() - 1.0).abs() < 1e-5 && (up.length() - 1.0).abs() < 1e-5);
            assert!(up.y >= 0.0);
        }
    }
}
