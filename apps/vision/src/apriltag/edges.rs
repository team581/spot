//! Fits a quadrilateral's sides to the image edges at full resolution.

use nalgebra::{Matrix2, SMatrix, SVector, Vector2};

use super::geometry::{Lens, Line, Vec2};
use super::image::ImageView;

/// Covariance of a quad's corners in pixels², ordered x0, y0, x1, y1, ...
pub type CornerCovariance = SMatrix<f64, 8, 8>;

/// One standard deviation, in pixels, of a shift shared by all four of a tag's sides. Blur,
/// bloom, exposure, and print size move every side in or out together, which their scatter can't
/// show. The smallest value that keeps far, nearly coplanar tags on the floor with tight corner
/// noise (`pose` tests); flat-floor recordings can measure it.
const EDGE_BIAS_SIGMA: f64 = 0.1;

/// A quad fit to the image edges.
#[derive(Debug, Clone, Copy)]
pub struct Quad {
    /// Clockwise corners in image pixels.
    pub corners: [Vec2; 4],
    /// The sides' intersections in the space they were fit in.
    straight: [Vec2; 4],
    sides: [Side; 4],
    /// Variance of an edge measurement with unit weight.
    unit_variance: f64,
    lens: Option<Lens>,
}

impl Quad {
    /// Covariance of `corners` in pixels², ordered x0, y0, x1, y1, ... Computed on demand,
    /// since most quads are refit or rejected before anyone needs it.
    pub fn covariance(&self) -> Option<CornerCovariance> {
        let mut covariance = corner_covariance(&self.sides, &self.straight, self.unit_variance)?
            + edge_bias(&self.straight.map(|p| [f64::from(p.x), f64::from(p.y)]))?;
        if let Some(lens) = &self.lens {
            let mut jacobian = CornerCovariance::zeros();
            for (i, &p) in self.straight.iter().enumerate() {
                jacobian
                    .fixed_view_mut::<2, 2>(2 * i, 2 * i)
                    .copy_from(&distortion_jacobian(lens, p));
            }
            covariance = jacobian * covariance * jacobian.transpose();
        }
        Some(covariance)
    }
}

/// Buffers reused across fits.
#[derive(Default)]
pub struct Scratch {
    points: Vec<(Vec2, f32)>,
    /// Each edge measurement's distance from its fitted side, scaled by the square root of its
    /// weight, pooled over a quad's sides.
    normalized: Vec<f32>,
}

/// A side's final line and the weight sums its covariance needs.
#[derive(Debug, Clone, Copy)]
struct Side {
    line: Line,
    /// Total weight of the measurements kept.
    sum_w: f64,
    /// Weighted sum of squared distances along the line from its weighted mean.
    sum_ws2: f64,
}

pub struct Search {
    /// How far inside and outside the current side to look for the edge, in pixels.
    pub inward: f32,
    pub outward: f32,
    /// Spacing of samples across the edge.
    pub step: f32,
    /// Spacing of measurements along the side.
    pub spacing: f32,
    /// Most measurements per side.
    pub max_points: usize,
    /// Smallest gradient peak, in grey levels per pixel, that counts as an edge.
    pub min_gradient: f32,
}

const MAX_PROFILE: usize = 96;

/// Locates the dark-to-light edge across the side from `a` to `b` of a clockwise quad, whose
/// dark interior is on the right.
fn fit_side(
    image: &ImageView,
    a: Vec2,
    b: Vec2,
    search: &Search,
    lens: Option<&Lens>,
    scratch: &mut Scratch,
) -> Option<Side> {
    let Scratch { points, normalized } = scratch;
    let side = b - a;
    let length = side.length();
    if length < 4.0 {
        return None;
    }
    let along = side * (1.0 / length);
    let outward = Vec2::new(along.y, -along.x);
    let inner = ((search.inward / search.step).ceil() as usize).min(MAX_PROFILE / 2 - 2);
    let outer = ((search.outward / search.step).ceil() as usize).min(MAX_PROFILE / 2 - 2);
    let count = ((0.8 * length / search.spacing) as usize).clamp(4, search.max_points);
    let min_peak = search.min_gradient * 2.0 * search.step;
    points.clear();
    let mut values = [0f32; MAX_PROFILE];
    let mut gradient = [0f32; MAX_PROFILE];
    'point: for i in 0..count {
        // Stay clear of the corners, where the other sides' edges interfere.
        let t = 0.1 + 0.8 * (i as f32 + 0.5) / count as f32;
        let base = a + side * t;
        let n = inner + outer + 3;
        for (k, v) in values[..n].iter_mut().enumerate() {
            let u = (k as f32 - (inner + 1) as f32) * search.step;
            match image.bilinear(base + outward * u) {
                Some(value) => *v = value,
                None => continue 'point,
            }
        }
        let mut strongest = f32::MIN;
        for k in 1..n - 1 {
            gradient[k] = values[k + 1] - values[k - 1];
            strongest = strongest.max(gradient[k]);
        }
        if strongest < min_peak {
            continue;
        }
        // Edges between payload cells inside the tag can be as strong as its outline, which is
        // the outermost strong dark-to-light edge.
        let Some(peak) = (1..n - 1).rev().find(|&k| {
            gradient[k] >= 0.6 * strongest
                && (k + 1 == n - 1 || gradient[k] >= gradient[k + 1])
                && gradient[k] >= gradient[k - 1]
        }) else {
            continue;
        };
        let top = gradient[peak];
        // The centre of the gradient around the peak locates a blurred edge exactly.
        let floor = 0.25 * top;
        let (mut lo, mut hi) = (peak, peak);
        while lo > 1 && gradient[lo - 1] > floor {
            lo -= 1;
        }
        while hi < n - 2 && gradient[hi + 1] > floor {
            hi += 1;
        }
        let (mut sum, mut moment) = (0.0, 0.0);
        for (k, &g) in gradient.iter().enumerate().take(hi + 1).skip(lo) {
            let g = g - floor;
            sum += g;
            moment += g * k as f32;
        }
        let u = (moment / sum - (inner + 1) as f32) * search.step;
        // The centroid's variance from image noise grows with the window's width and falls with
        // the squared peak (about W / top²), so weight each measurement by its inverse.
        points.push((base + outward * u, top * top / (hi - lo + 1) as f32));
    }
    if points.len() < 3 {
        return None;
    }
    // Under lens distortion the edge is straight only in undistorted space.
    if let Some(lens) = lens {
        for (p, _) in points.iter_mut() {
            *p = lens.undistort(*p)?;
        }
    }
    // Start from the line through two measurements that most others agree with, so stray
    // measurements can't drag the fit, then refit to those that agree.
    let agree = (0.25 * (search.inward + search.outward)).clamp(0.75, 2.0);
    let half = points.len() / 2;
    let (mut best, mut best_count) = (None, 0);
    for i in 0..half.max(1) {
        let (p, q) = (points[i].0, points[(i + half).min(points.len() - 1)].0);
        let along = q - p;
        if along.length() < 1.0 {
            continue;
        }
        let line = Line { point: p, direction: along * (1.0 / along.length()) };
        let count = points.iter().filter(|&&(r, _)| line.distance(r).abs() <= agree).count();
        if count > best_count {
            (best, best_count) = (Some(line), count);
        }
    }
    let seed = best?;
    points.retain(|&(p, _)| seed.distance(p).abs() <= agree);
    if points.len() < 3 {
        return None;
    }
    let line = Line::fit(points)?;
    // Drop measurements that disagree with the rest of the edge, such as an obstruction.
    let mut residuals = [0f32; 512];
    let n = points.len().min(residuals.len());
    for (r, &(p, _)) in residuals.iter_mut().zip(points.iter()) {
        *r = line.distance(p).abs();
    }
    let median = *residuals[..n].select_nth_unstable_by(n / 2, f32::total_cmp).1;
    let tolerance = (3.0 * median).max(0.5 * search.step).max(0.3);
    let before = points.len();
    points.retain(|&(p, _)| line.distance(p).abs() <= tolerance);
    if points.len() < 3 || points.len() * 2 < before {
        return None;
    }
    let line = if points.len() == before { line } else { Line::fit(points)? };
    let (mut sum_w, mut sum_ws2) = (0.0, 0.0);
    for &(p, w) in points.iter() {
        normalized.push(line.distance(p).abs() * w.sqrt());
        let (s, w) = (f64::from(line.direction.dot(p - line.point)), f64::from(w));
        sum_w += w;
        sum_ws2 += w * s * s;
    }
    // Trimmed measurements still count toward the noise estimate, as the largest residuals.
    normalized.extend(std::iter::repeat_n(f32::INFINITY, before - points.len()));
    Some(Side { line, sum_w, sum_ws2 })
}

/// Refits all four sides and intersects them, or `None` if any side has no clear edge. With a
/// lens, the sides are fit in undistorted space.
pub fn fit_quad(
    image: &ImageView,
    quad: &[Vec2; 4],
    search: &Search,
    lens: Option<&Lens>,
    scratch: &mut Scratch,
) -> Option<Quad> {
    scratch.normalized.clear();
    let mut side = |i: usize| fit_side(image, quad[i], quad[(i + 1) % 4], search, lens, scratch);
    let sides = [side(0)?, side(1)?, side(2)?, side(3)?];
    let mut straight = [Vec2::default(); 4];
    let mut corners = [Vec2::default(); 4];
    for i in 0..4 {
        straight[i] = sides[(i + 3) % 4].line.intersect(&sides[i].line)?;
        corners[i] = lens.map_or(straight[i], |lens| lens.distort(straight[i]));
        // A corner that moved far beyond the search range came from a bad line.
        if (corners[i] - quad[i]).length() > 3.0 * search.inward.max(search.outward) + 2.0 {
            return None;
        }
    }
    let area = 0.5 * (0..4).map(|i| corners[i].cross(corners[(i + 1) % 4])).sum::<f32>();
    let convex = (0..4).all(|i| {
        let e0 = corners[(i + 1) % 4] - corners[i];
        let e1 = corners[(i + 2) % 4] - corners[(i + 1) % 4];
        e0.cross(e1) > 0.0
    });
    if !(area > 16.0 && convex) {
        return None;
    }
    // Each measurement's variance is `c / w`. `c` comes from the median normalized residual,
    // scaled to a Gaussian's standard deviation and corrected for the eight fitted line
    // parameters. Measurements trimmed after a side's first fit count as the largest residuals;
    // those its seed line rejected don't count.
    let normalized = &mut scratch.normalized;
    let n = normalized.len();
    // The lower median: each side keeps at least half its measurements, so it is always finite.
    let median = f64::from(*normalized.select_nth_unstable_by((n - 1) / 2, f32::total_cmp).1);
    let unit_variance = (1.4826 * median).powi(2) * n as f64 / (n as f64 - 8.0);
    Some(Quad { corners, straight, sides, unit_variance, lens: lens.copied() })
}

/// Covariance of the sides' intersections, in the space the sides were fit in. Each side's
/// offset and angle about its weighted mean are independent, with variances `c / Σw` and
/// `c / Σw·s²`, where `c` is `unit_variance`.
fn corner_covariance(
    sides: &[Side; 4],
    corners: &[Vec2; 4],
    unit_variance: f64,
) -> Option<CornerCovariance> {
    // Columns: each side's offset along its normal, then its angle.
    let mut jacobian = CornerCovariance::zeros();
    let mut lines = CornerCovariance::zeros();
    for (k, side) in sides.iter().enumerate() {
        lines[(2 * k, 2 * k)] = unit_variance / side.sum_w;
        lines[(2 * k + 1, 2 * k + 1)] = unit_variance / side.sum_ws2;
    }
    let normal =
        |line: &Line| Vector2::new(-f64::from(line.direction.y), f64::from(line.direction.x));
    for (i, &corner) in corners.iter().enumerate() {
        let (a, b) = ((i + 3) % 4, i);
        let (la, lb) = (&sides[a].line, &sides[b].line);
        let (na, nb) = (normal(la), normal(lb));
        // A side shifted by `δd` and turned by `δφ` moves `δd + s·δφ` along its normal at a point
        // `s` along it, and the corner moves to satisfy both sides' moves.
        let inverse = Matrix2::new(na.x, na.y, nb.x, nb.y).try_inverse()?;
        let sa = f64::from(la.direction.dot(corner - la.point));
        let sb = f64::from(lb.direction.dot(corner - lb.point));
        for row in 0..2 {
            jacobian[(2 * i + row, 2 * a)] = inverse[(row, 0)];
            jacobian[(2 * i + row, 2 * a + 1)] = inverse[(row, 0)] * sa;
            jacobian[(2 * i + row, 2 * b)] = inverse[(row, 1)];
            jacobian[(2 * i + row, 2 * b + 1)] = inverse[(row, 1)] * sb;
        }
    }
    Some(jacobian * lines * jacobian.transpose())
}

/// Covariance of a convex quad's corners from all four sides moving outward together, by
/// `EDGE_BIAS_SIGMA`. Corner `i` joins the sides ending and starting there, and moves to stay on
/// both.
pub fn edge_bias(corners: &[[f64; 2]; 4]) -> Option<CornerCovariance> {
    let p = corners.map(|[x, y]| Vector2::new(x, y));
    let centre = p.iter().sum::<Vector2<f64>>() / 4.0;
    let outward: [Vector2<f64>; 4] = std::array::from_fn(|k| {
        let (a, b) = (p[k], p[(k + 1) % 4]);
        let t = (b - a).normalize();
        let n = Vector2::new(-t.y, t.x);
        if n.dot(&((a + b) / 2.0 - centre)) > 0.0 { n } else { -n }
    });
    let mut shift = SVector::<f64, 8>::zeros();
    for i in 0..4 {
        let (na, nb) = (outward[(i + 3) % 4], outward[i]);
        let moved = Matrix2::new(na.x, na.y, nb.x, nb.y).try_inverse()? * Vector2::new(1.0, 1.0);
        shift.fixed_rows_mut::<2>(2 * i).copy_from(&moved);
    }
    Some(shift * shift.transpose() * EDGE_BIAS_SIGMA.powi(2))
}

/// Derivative of `Lens::distort` at an undistorted pixel, by central differences.
fn distortion_jacobian(lens: &Lens, p: Vec2) -> Matrix2<f64> {
    const H: f32 = 0.25;
    let dx = lens.distort(p + Vec2::new(H, 0.0)) - lens.distort(p - Vec2::new(H, 0.0));
    let dy = lens.distort(p + Vec2::new(0.0, H)) - lens.distort(p - Vec2::new(0.0, H));
    Matrix2::new(f64::from(dx.x), f64::from(dy.x), f64::from(dx.y), f64::from(dy.y))
        / (2.0 * f64::from(H))
}

/// Whether a rough outline has a dark inside and a light outside along most of its sides: a
/// cheap test that rejects noise and texture before fitting edges.
pub fn outline_contrast(image: &ImageView, quad: &[Vec2; 4], step: f32, min_contrast: f32) -> bool {
    let side = (0..4).map(|i| (quad[(i + 1) % 4] - quad[i]).length()).sum::<f32>() / 4.0;
    let cell = side / 8.0;
    // The rough outline lies up to about a sample inside the true one.
    let (inside, outside) = (0.3 * cell, 0.5 * (cell + step));
    let mut agree = 0;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let along = (b - a) * (1.0 / (b - a).length());
        let normal = Vec2::new(along.y, -along.x);
        for t in [0.3, 0.5, 0.7] {
            let p = a + (b - a) * t;
            let (Some(dark), Some(light)) =
                (image.bilinear(p - normal * inside), image.bilinear(p + normal * outside))
            else {
                continue;
            };
            agree += u32::from(light - dark >= 0.5 * min_contrast);
        }
    }
    agree >= 8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic standard normal samples (xorshift and Box-Muller).
    struct Normal(u64);

    impl Normal {
        fn uniform(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        }

        fn sample(&mut self) -> f64 {
            let (u, v) = (self.uniform(), self.uniform());
            (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
        }
    }

    /// The predicted corner covariance, without the shared edge bias that noise can't produce,
    /// matches the scatter of corners refit to fresh noise.
    #[test]
    fn corner_covariance_matches_refits_under_noise() {
        const SIZE: usize = 128;
        let (centre, half, angle) = (Vec2::new(63.3, 64.7), 26.0f32, 0.35f32);
        let (c, s) = (angle.cos(), angle.sin());
        let truth = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(u, v)| centre + Vec2::new(c * u - s * v, s * u + c * v) * half);
        let start = truth.map(|p| p + Vec2::new(0.6, -0.4));
        let search = Search {
            inward: 2.5,
            outward: 2.5,
            step: 0.5,
            spacing: 1.5,
            max_points: 32,
            min_gradient: 2.5,
        };
        let mut normal = Normal(0x9e37_79b9_7f4a_7c15);
        let mut scratch = Scratch::default();
        let mut pixels = vec![0u8; SIZE * SIZE];
        let (mut sum, mut outer, mut predicted) =
            (SVector::<f64, 8>::zeros(), CornerCovariance::zeros(), CornerCovariance::zeros());
        let runs = 300;
        for _ in 0..runs {
            for (i, value) in pixels.iter_mut().enumerate() {
                let d = Vec2::new((i % SIZE) as f32, (i / SIZE) as f32) - centre;
                let (u, v) = (c * d.x + s * d.y, -s * d.x + c * d.y);
                let outside = u.abs().max(v.abs()) - half;
                let clean = 40.0 + 160.0 * 0.5 * f64::from(1.0 + (outside / 0.8).tanh());
                *value = (clean + 4.0 * normal.sample()).round().clamp(0.0, 255.0) as u8;
            }
            let image =
                ImageView::new(&pixels, SIZE, SIZE, SIZE).expect("test image fits its buffer");
            let quad = fit_quad(&image, &start, &search, None, &mut scratch)
                .expect("noisy square still fits");
            let x = SVector::<f64, 8>::from_fn(|r, _| {
                let p = quad.corners[r / 2];
                if r % 2 == 0 { f64::from(p.x) } else { f64::from(p.y) }
            });
            sum += x;
            outer += x * x.transpose();
            predicted += quad.covariance().expect("fitted quad has a covariance")
                - edge_bias(&quad.corners.map(|p| [f64::from(p.x), f64::from(p.y)]))
                    .expect("fitted quad is convex");
        }
        let mean = sum / f64::from(runs);
        let empirical = (outer - mean * mean.transpose() * f64::from(runs)) / f64::from(runs - 1);
        let predicted = predicted / f64::from(runs);
        for i in 0..8 {
            let ratio = empirical[(i, i)] / predicted[(i, i)];
            assert!((0.7..1.4).contains(&ratio), "coordinate {i}: {empirical} vs {predicted}");
        }
    }
}
