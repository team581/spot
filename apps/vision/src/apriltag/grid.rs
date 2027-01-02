//! Refine a decoded tag from the black-to-white transitions of its known pattern.

use nalgebra::{SMatrix, SVector};

use super::decode::{BIT_X, BIT_Y};
use super::geometry::{Homography, Lens, Vec2};
use super::image::ImageView;
use super::tag36h11::CODES;

/// Centre of the rising intensity steps along a short black-to-white profile.
fn offset(image: &ImageView, p: Vec2, normal: Vec2) -> Option<f32> {
    let mut last = image.bilinear(p - normal * 3.0)?;
    let (mut sum, mut moment) = (0.0, 0.0);
    for k in -2..=3 {
        let value = image.bilinear(p + normal * k as f32)?;
        let weight = (value - last).max(0.0);
        moment += weight * (k as f32 - 0.5);
        sum += weight;
        last = value;
    }
    (sum >= 60.0).then(|| moment / sum)
}

pub fn refine(
    image: &ImageView,
    corners: [Vec2; 4],
    id: u16,
    lens: Option<&Lens>,
) -> Option<[Vec2; 4]> {
    let mut cells = [[false; 8]; 8];
    for i in 0..36 {
        cells[BIT_Y[i] as usize][BIT_X[i] as usize] = CODES[id as usize] & (1 << (35 - i)) != 0;
    }

    // The grid is projective only in undistorted space. Sample in the original image.
    let mut quad = corners;
    if let Some(lens) = lens {
        for p in &mut quad {
            *p = lens.undistort(*p)?;
        }
    }
    let map = Homography::from_corners(&quad)?;
    let project = |p| {
        let q = map.project(p);
        lens.map_or(q, |l| l.distort(q))
    };

    // One linearized least-squares step. Lighting can move every black-to-white
    // edge in the same direction along its normal. Fit that bias separately from
    // the eight homography parameters so it doesn't change the apparent tag size.
    let mut normal_matrix = SMatrix::<f32, 9, 9>::zeros();
    let mut rhs = SVector::<f32, 9>::zeros();
    let (mut interior, mut exterior) = (0, 0);
    let mut error = 0.0;
    for vertical in [true, false] {
        let point = |x, y| if vertical { Vec2::new(x, y) } else { Vec2::new(y, x) };
        for j in 0..8 {
            let white = |i: usize| if vertical { cells[j][i] } else { cells[i][j] };
            for i in 0..=8 {
                let before = i == 0 || white(i - 1);
                let after = i == 8 || white(i);
                if before == after {
                    continue;
                }
                let x = i as f32 * 0.25 - 1.0;
                let y = (j as f32 + 0.5) * 0.25 - 1.0;
                let p = point(x, y);
                let center = project(p);
                let tangent = project(point(x, y + 0.01)) - center;
                let n = Vec2::new(tangent.y, -tangent.x) * (1.0 / tangent.length());
                let slope = n.dot(project(point(x + 0.01, y)) - center) / 0.01;
                let scale = if after { slope.abs() } else { -slope.abs() };
                let Some(d) = offset(image, center, n * (scale / slope)) else { continue };
                // Only displacement across the edge is observable. Differentiate
                // (a*u + b*v + c) / (1 + g*u + h*v) at the identity in tag space.
                let (u, v) = (p.x, p.y);
                let (a, b) = if vertical { (scale, 0.0) } else { (0.0, scale) };
                let row = SVector::from([
                    a * u,
                    a * v,
                    a,
                    b * u,
                    b * v,
                    b,
                    -scale * x * u,
                    -scale * x * v,
                    1.0,
                ]);
                normal_matrix += row * row.transpose();
                rhs += row * d;
                error += d * d;
                if i == 0 || i == 8 {
                    exterior += 1;
                } else {
                    interior += 1;
                }
            }
        }
    }
    // The outline alone cannot distinguish a smaller tag from a thinner border.
    if interior < 8 || exterior < 16 || interior + exterior < 32 {
        return None;
    }
    let delta = normal_matrix.cholesky()?.solve(&rhs);
    // Without a measurable lighting bias, grid sampling noise can introduce
    // a spurious tilt on front-facing tags. Also reject poorly explained offsets.
    if delta[8].abs() < 0.1 || delta.dot(&rhs) < 0.4 * error {
        return None;
    }
    let [a, b, c, d, e, f, g, h, _] = delta.into();
    let mut result = corners;
    for (corner, (u, v)) in
        result.iter_mut().zip([(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)])
    {
        let p = Vec2::new((1.0 + a) * u + b * v + c, d * u + (1.0 + e) * v + f)
            * (1.0 / (1.0 + g * u + h * v));
        let next = project(p);
        if !(0.0..=2.0).contains(&(next - *corner).length()) {
            return None;
        }
        *corner = next;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_an_outline_without_internal_edges() {
        let mut pixels = [255; 100 * 100];
        for y in 10..90 {
            pixels[y * 100 + 10..y * 100 + 90].fill(0);
        }
        let image = ImageView::new(&pixels, 100, 100, 100).unwrap();
        let corners = [(9., 9.), (90., 9.), (90., 90.), (9., 90.)].map(|(x, y)| Vec2::new(x, y));
        assert!(refine(&image, corners, 0, None).is_none());
    }
}
