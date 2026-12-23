//! A small painter of alpha-masked cards: tapered strokes over an empty image.

use arbrume_core::mesh::Material;
use arbrume_texture::Image;
use glam::{Vec2, Vec3};

use super::Paint;

/// An image being painted, `y` growing downwards.
#[derive(Debug, Clone)]
pub struct Canvas {
    side: usize,
    color: Vec<Vec3>,
    alpha: Vec<f32>,
    normal: Vec<Vec3>,
}

/// A stroke from one point to another, in texels.
#[derive(Debug, Clone, Copy)]
pub struct Stroke {
    pub from: Vec2,
    pub to: Vec2,
    /// Half widths at both ends.
    pub width: [f32; 2],
    /// Colours at both ends.
    pub color: [Vec3; 2],
}

impl Canvas {
    /// An empty image whose hidden colour is `under`.
    pub fn new(side: usize, under: Vec3) -> Self {
        Self {
            side,
            color: vec![under; side * side],
            alpha: vec![0.0; side * side],
            normal: vec![Vec3::Z; side * side],
        }
    }

    /// Paints a stroke, round across.
    pub fn stroke(&mut self, stroke: &Stroke) {
        let Stroke {
            from,
            to,
            width,
            color,
        } = *stroke;
        let pad = width[0].max(width[1]) + 1.5;
        let low = (from.min(to) - pad).max(Vec2::ZERO).as_uvec2();
        let high = (from.max(to) + pad)
            .min(Vec2::splat(self.side as f32 - 1.0))
            .max(Vec2::ZERO)
            .as_uvec2();
        let axis = to - from;
        let along = axis.normalize_or(Vec2::Y);
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let p = Vec2::new(x as f32, y as f32) + 0.5 - from;
                let t = (p.dot(axis) / axis.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let half = width[0] + (width[1] - width[0]) * t;
                let away = p - axis * t;
                let cover = (half + 0.5 - away.length()).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let across = along.perp_dot(away) / half.max(0.5);
                let tilt = (across * 0.7).clamp(-0.8, 0.8);
                let normal = Vec3::new(-along.y * tilt, -along.x * tilt, 1.0).normalize();
                let ink = color[0].lerp(color[1], t) * (1.0 - 0.25 * across.abs().min(1.0));
                let i = y as usize * self.side + x as usize;
                self.color[i] = self.color[i].lerp(ink, cover);
                self.normal[i] = self.normal[i].lerp(normal, cover);
                self.alpha[i] = self.alpha[i].max(cover);
            }
        }
    }

    /// The alpha-masked, double-sided paint of the image.
    pub fn paint(&self, name: &str) -> Paint {
        let side = self.side as u32;
        let normals: Vec<Vec3> = self
            .normal
            .iter()
            .map(|n| n.normalize_or(Vec3::Z))
            .collect();
        let total: f32 = self.alpha.iter().sum();
        let sum: Vec3 = self
            .color
            .iter()
            .zip(&self.alpha)
            .map(|(c, a)| *c * *a)
            .sum();
        let material = Material {
            name: name.to_owned(),
            base_color: [1.0; 4],
            roughness: 0.9,
            double_sided: true,
            alpha_cutoff: Some(0.4),
            base_color_texture: Some(Image::albedo(side, &self.color, Some(&self.alpha)).to_png()),
            normal_texture: Some(Image::normals(side, &normals).to_png()),
            roughness_texture: None,
        };
        Paint {
            material,
            mean: sum / total.max(1.0),
        }
    }
}
