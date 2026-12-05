//! Full 6-DOF robot pose from AprilTag corners seen by one camera.
//!
//! Seeds come from a yaw sweep with the robot flat on the floor: for a fixed yaw the camera
//! projection is linear in x and y, so linear least squares finds each local minimum. Every
//! seed is then refined over x, y, z, roll, pitch, and yaw with Levenberg-Marquardt on the
//! pixel reprojection error plus a soft prior toward a flat robot on the floor.
//!
//! Far tags barely constrain height and tilt, so a physically wrong pose can fit the pixels
//! slightly better than the real one (ex. 0.8 m underground and pitched 10°). The prior breaks
//! those near-ties, while tags that clearly show a real tilt or height still win.
//!
//! Each tag's pixel residuals are whitened by its corners' covariance from the detector, so the
//! inverse Gauss-Newton Hessian at a minimum is the pose's covariance, prior included.

use std::f64::consts::{PI, TAU};

use nalgebra::{
    Isometry3, Matrix2, Matrix3, Matrix6, Point3, SVector, UnitQuaternion, Vector2, Vector3,
    Vector6,
};

use crate::apriltag::CornerCovariance;
use crate::config::Calibration;

/// One tag's corners: detected pixels and field positions, in detector order.
pub struct TagObservation {
    pub id: u32,
    pub pixels: [[f64; 2]; 4],
    /// Covariance of `pixels` in pixels², ordered x0, y0, x1, y1, ...
    pub covariance: CornerCovariance,
    pub field: [Point3<f64>; 4],
}

#[derive(Debug, Clone)]
pub struct Candidate {
    /// Robot pose on the field.
    pub pose: Isometry3<f64>,
    /// RMS corner reprojection error in pixels.
    pub error: f64,
    /// One standard deviation of x and y in meters and yaw in radians, from the solver's
    /// covariance with z, roll, and pitch marginalized out.
    pub std_devs: Vector3<f64>,
}

#[derive(Debug, Clone)]
pub struct Estimate {
    pub primary: Candidate,
    pub alternate: Option<Candidate>,
    /// Bit `n` is set when tag `n` (0-63) contributed.
    pub tag_ids: i64,
    /// Mean camera-to-tag-center distance in meters, using the primary candidate.
    pub average_tag_distance: f64,
    /// Sum of tag areas as a fraction of the image area.
    pub tag_area: f64,
}

/// Field positions of a tag's corners in detector order: bottom-left, bottom-right,
/// top-right, top-left as seen facing the tag. WPILib tag frames point +X out of the face.
/// FRC AprilTag (36h11) edge length in meters, measured across the outer black border.
pub const TAG_SIZE: f64 = 0.1651;

pub fn tag_corners(tag: &Isometry3<f64>, size: f64) -> [Point3<f64>; 4] {
    let h = size / 2.0;
    [(-h, -h), (h, -h), (h, h), (-h, h)].map(|(y, z)| tag * Point3::new(0.0, y, z))
}

/// Undistorts a pixel to normalized pinhole coordinates (OpenCV's iterative method), or
/// `None` where the distortion model can't be inverted.
pub fn undistort(pixel: [f64; 2], k: &Calibration) -> Option<Vector2<f64>> {
    let p0 = Vector2::new((pixel[0] - k.cx) / k.fx, (pixel[1] - k.cy) / k.fy);
    let mut p = p0;
    for _ in 0..20 {
        let (radial, tangential) = distortion(p, k);
        let error = p * radial + tangential - p0;
        if (error.x * k.fx).hypot(error.y * k.fy) < 1e-3 {
            return Some(p);
        }
        p = (p0 - tangential) / radial;
    }
    None
}

/// OpenCV's radial factor and tangential shift at a normalized pinhole point.
fn distortion(p: Vector2<f64>, k: &Calibration) -> (f64, Vector2<f64>) {
    let [k1, k2, p1, p2, k3] = k.distortion;
    let r2 = p.norm_squared();
    let radial = 1.0 + r2 * (k1 + r2 * (k2 + r2 * k3));
    let tangential = Vector2::new(
        2.0 * p1 * p.x * p.y + p2 * (r2 + 2.0 * p.x * p.x),
        p1 * (r2 + 2.0 * p.y * p.y) + 2.0 * p2 * p.x * p.y,
    );
    (radial, tangential)
}

/// OpenCV's distortion of a normalized pinhole point.
fn distort_normalized(p: Vector2<f64>, k: &Calibration) -> Vector2<f64> {
    let (radial, tangential) = distortion(p, k);
    p * radial + tangential
}

/// Inverse Cholesky factor of a tag's residual covariance. Residuals are undistorted pixels
/// (normalized coordinates times focal length), so each corner's pixel covariance is mapped
/// through the inverse of the distortion's Jacobian at its undistorted point.
fn whitening(
    covariance: &CornerCovariance,
    undistorted: &[Vector2<f64>; 4],
    k: &Calibration,
) -> Option<CornerCovariance> {
    const H: f64 = 1e-6;
    let focal = Matrix2::new(k.fx, 0.0, 0.0, k.fy);
    let focal_inverse = focal.try_inverse()?;
    let mut jacobian = CornerCovariance::zeros();
    for (i, &p) in undistorted.iter().enumerate() {
        let dx = distort_normalized(p + Vector2::new(H, 0.0), k)
            - distort_normalized(p - Vector2::new(H, 0.0), k);
        let dy = distort_normalized(p + Vector2::new(0.0, H), k)
            - distort_normalized(p - Vector2::new(0.0, H), k);
        // Observed pixels per undistorted residual pixel.
        let observed = focal * Matrix2::from_columns(&[dx, dy]) / (2.0 * H) * focal_inverse;
        jacobian.fixed_view_mut::<2, 2>(2 * i, 2 * i).copy_from(&observed.try_inverse()?);
    }
    (jacobian * covariance * jacobian.transpose()).cholesky()?.l().try_inverse()
}

/// WPILib camera axes (+X forward, +Y left, +Z up) to optical axes (+X right, +Y down, +Z forward).
const OPTICAL: Matrix3<f64> = Matrix3::new(0.0, -1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0);

struct Problem {
    /// Field corner positions.
    field: Vec<Vector3<f64>>,
    /// Undistorted normalized image coordinates.
    image: Vec<Vector2<f64>>,
    /// Optical-from-robot rotation and camera position in the robot frame.
    mount_rotation: Matrix3<f64>,
    mount_offset: Vector3<f64>,
    focal: Vector2<f64>,
    /// Per tag, the inverse Cholesky factor of its pixel residuals' covariance.
    whiten: Vec<CornerCovariance>,
}

/// One standard deviation of the floor prior. Pixel residuals are roughly 1 px, so a robot
/// this far from flat costs as much as 1 px of extra reprojection error.
const FLOOR_HEIGHT_SIGMA: f64 = 0.1;
const FLOOR_TILT_SIGMA: f64 = 5.0 * PI / 180.0;

/// Robot pose parameters: x, y, z in meters, then roll, pitch, yaw in radians.
type Params = [f64; 6];

/// Central-difference steps for the Jacobian: meters for x, y, and z, radians for roll, pitch, and
/// yaw. Small enough that the residuals are linear over them, large enough to stay clear of
/// rounding error.
const JACOBIAN_STEPS: Params = [1e-6, 1e-6, 1e-6, 1e-7, 1e-7, 1e-7];

fn rotation(params: &Params) -> UnitQuaternion<f64> {
    UnitQuaternion::from_euler_angles(params[3], params[4], params[5])
}

impl Problem {
    /// Optical-frame point `o = A (P - T) - c` for the robot rotation and position `T`.
    fn transform(&self, rotation: &UnitQuaternion<f64>) -> (Matrix3<f64>, Vector3<f64>) {
        let a = self.mount_rotation * rotation.to_rotation_matrix().matrix().transpose();
        (a, self.mount_rotation * self.mount_offset)
    }

    /// Best x and y for a flat robot at a fixed yaw, from the linear projection constraints.
    fn translation(&self, theta: f64) -> Option<Vector2<f64>> {
        let (a, c) = self.transform(&UnitQuaternion::from_euler_angles(0.0, 0.0, theta));
        let mut normal = Matrix2::zeros();
        let mut rhs = Vector2::zeros();
        for (p, uv) in self.field.iter().zip(&self.image) {
            let d = a * p - c;
            for (row, value) in [(0, uv.x), (1, uv.y)] {
                let j =
                    Vector2::new(a[(row, 0)] - value * a[(2, 0)], a[(row, 1)] - value * a[(2, 1)]);
                normal += j * j.transpose();
                rhs += j * (d[row] - value * d.z);
            }
        }
        normal.try_inverse().map(|inverse| inverse * rhs)
    }

    /// Undistorted pixel residuals, or `None` if any corner is behind the camera.
    fn pixel_residuals(&self, params: &Params) -> Option<Vec<f64>> {
        let (a, c) = self.transform(&rotation(params));
        let t = Vector3::new(params[0], params[1], params[2]);
        let mut residuals = Vec::with_capacity(self.field.len() * 2);
        for (p, uv) in self.field.iter().zip(&self.image) {
            let o = a * (p - t) - c;
            if o.z <= 1e-6 {
                return None;
            }
            residuals.push((o.x / o.z - uv.x) * self.focal.x);
            residuals.push((o.y / o.z - uv.y) * self.focal.y);
        }
        Some(residuals)
    }

    /// Calls `f` with each whitened pixel residual, then the floor prior, in order. Returns
    /// `false`, possibly after some calls, if any corner is behind the camera.
    fn each_residual(&self, params: &Params, mut f: impl FnMut(f64)) -> bool {
        let (a, c) = self.transform(&rotation(params));
        let t = Vector3::new(params[0], params[1], params[2]);
        let tags = self.field.as_chunks::<4>().0.iter().zip(self.image.as_chunks::<4>().0);
        for ((field, image), whiten) in tags.zip(&self.whiten) {
            let mut pixels = SVector::<f64, 8>::zeros();
            for (i, (p, uv)) in field.iter().zip(image).enumerate() {
                let o = a * (p - t) - c;
                if o.z <= 1e-6 {
                    return false;
                }
                pixels[2 * i] = (o.x / o.z - uv.x) * self.focal.x;
                pixels[2 * i + 1] = (o.y / o.z - uv.y) * self.focal.y;
            }
            for &r in (whiten * pixels).iter() {
                f(r);
            }
        }
        f(params[2] / FLOOR_HEIGHT_SIGMA);
        f(params[3] / FLOOR_TILT_SIGMA);
        f(params[4] / FLOOR_TILT_SIGMA);
        true
    }

    /// Fills `out` with the residuals, or returns `false` if any corner is behind the camera.
    fn residuals(&self, params: &Params, out: &mut Vec<f64>) -> bool {
        out.clear();
        self.each_residual(params, |r| out.push(r))
    }

    fn cost(&self, params: &Params) -> f64 {
        let mut cost = 0.0;
        if self.each_residual(params, |r| cost += r * r) { cost } else { f64::INFINITY }
    }

    /// RMS corner reprojection error in pixels, unweighted and without the prior.
    fn pixel_error(&self, params: &Params) -> f64 {
        self.pixel_residuals(params).map_or(f64::INFINITY, |r| {
            (r.iter().map(|v| v * v).sum::<f64>() / self.field.len() as f64).sqrt()
        })
    }

    /// `JᵀJ` and `Jᵀr` of the residuals, with a central-difference Jacobian, or `None` if a
    /// corner goes behind the camera.
    fn normal_equations(
        &self,
        params: &Params,
        buffers: &mut Buffers,
    ) -> Option<(Matrix6<f64>, Vector6<f64>)> {
        let Buffers { r, plus: rp, minus: rm, jacobian } = buffers;
        if !self.residuals(params, r) {
            return None;
        }
        jacobian.clear();
        jacobian.resize(r.len(), [0.0; 6]);
        for k in 0..6 {
            let (mut plus, mut minus) = (*params, *params);
            plus[k] += JACOBIAN_STEPS[k];
            minus[k] -= JACOBIAN_STEPS[k];
            if !self.residuals(&plus, rp) || !self.residuals(&minus, rm) {
                return None;
            }
            for i in 0..r.len() {
                jacobian[i][k] = (rp[i] - rm[i]) / (2.0 * JACOBIAN_STEPS[k]);
            }
        }
        let mut jtj = Matrix6::zeros();
        let mut jtr = Vector6::zeros();
        for (row, ri) in jacobian.iter().zip(r.iter()) {
            let j = Vector6::from(*row);
            jtj += j * j.transpose();
            jtr += j * *ri;
        }
        Some((jtj, jtr))
    }

    /// Standard deviations of x, y, and yaw at a minimum. The residuals are whitened, so the
    /// inverse of `JᵀJ` is the parameters' covariance, and its diagonal holds each one's marginal
    /// variance.
    fn std_devs(&self, params: &Params, buffers: &mut Buffers) -> Option<Vector3<f64>> {
        let covariance = self.normal_equations(params, buffers)?.0.try_inverse()?;
        Some(
            Vector3::new(covariance[(0, 0)], covariance[(1, 1)], covariance[(5, 5)]).map(f64::sqrt),
        )
    }

    fn refine(&self, mut params: Params, buffers: &mut Buffers) -> Params {
        let mut cost = self.cost(&params);
        let mut lambda = 1e-3;
        for _ in 0..50 {
            let Some((jtj, jtr)) = self.normal_equations(&params, buffers) else { break };
            let mut improved = false;
            while lambda < 1e8 {
                let mut damped = jtj;
                for k in 0..6 {
                    damped[(k, k)] *= 1.0 + lambda;
                }
                let Some(delta) = damped.try_inverse().map(|inverse| -(inverse * jtr)) else {
                    break;
                };
                let next: Params = std::array::from_fn(|k| params[k] + delta[k]);
                let next_cost = self.cost(&next);
                if next_cost < cost {
                    let converged = delta.norm() < 1e-9;
                    (params, cost) = (next, next_cost);
                    lambda = (lambda / 10.0).max(1e-9);
                    improved = !converged;
                    break;
                }
                lambda *= 10.0;
            }
            if !improved {
                break;
            }
        }
        params
    }
}

/// Residual and Jacobian buffers reused across a solve's evaluations.
#[derive(Default)]
struct Buffers {
    r: Vec<f64>,
    plus: Vec<f64>,
    minus: Vec<f64>,
    jacobian: Vec<[f64; 6]>,
}

const SWEEP_STEPS: usize = 72;
/// An alternate must explain the corners nearly as well as the primary to be reported.
const MAX_ALTERNATE_ERROR_RATIO: f64 = 3.0;

/// Solves for up to two distinct robot poses that explain the observed corners.
pub fn solve(
    tags: &[TagObservation],
    calibration: &Calibration,
    mount: &Isometry3<f64>,
    image_size: (u32, u32),
) -> Option<Estimate> {
    if tags.is_empty() {
        return None;
    }
    let image: Vec<Vector2<f64>> = tags
        .iter()
        .flat_map(|t| t.pixels.map(|p| undistort(p, calibration)))
        .collect::<Option<_>>()?;
    let whiten = tags
        .iter()
        .zip(image.as_chunks::<4>().0)
        .map(|(t, uv)| whitening(&t.covariance, uv, calibration))
        .collect::<Option<_>>()?;
    let problem = Problem {
        field: tags.iter().flat_map(|t| t.field.map(|p| p.coords)).collect(),
        image,
        mount_rotation: OPTICAL * mount.rotation.to_rotation_matrix().matrix().transpose(),
        mount_offset: mount.translation.vector,
        focal: Vector2::new(calibration.fx, calibration.fy),
        whiten,
    };

    let sweep: Vec<(Params, f64)> = (0..SWEEP_STEPS)
        .map(|i| {
            let theta = i as f64 * TAU / SWEEP_STEPS as f64;
            match problem.translation(theta) {
                Some(t) => {
                    let params = [t.x, t.y, 0.0, 0.0, 0.0, theta];
                    (params, problem.cost(&params))
                }
                None => ([0.0, 0.0, 0.0, 0.0, 0.0, theta], f64::INFINITY),
            }
        })
        .collect();
    let mut seeds: Vec<&(Params, f64)> = (0..SWEEP_STEPS)
        .filter(|&i| {
            let cost = sweep[i].1;
            cost.is_finite()
                && cost <= sweep[(i + SWEEP_STEPS - 1) % SWEEP_STEPS].1
                && cost <= sweep[(i + 1) % SWEEP_STEPS].1
        })
        .map(|i| &sweep[i])
        .collect();
    seeds.sort_by(|a, b| a.1.total_cmp(&b.1));

    // (params, cost with the prior, pixel error)
    let mut candidates: Vec<(Params, f64, f64)> = Vec::new();
    let mut buffers = Buffers::default();
    for (seed, _) in seeds.into_iter().take(4) {
        let params = problem.refine(*seed, &mut buffers);
        let cost = problem.cost(&params);
        if !cost.is_finite() {
            continue;
        }
        let duplicate = candidates.iter().any(|(other, ..)| {
            let distance = (Vector3::from_column_slice(&params[..3])
                - Vector3::from_column_slice(&other[..3]))
            .norm();
            distance < 0.02 && rotation(&params).angle_to(&rotation(other)) < 0.01
        });
        if !duplicate {
            candidates.push((params, cost, problem.pixel_error(&params)));
        }
    }
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    // Only reported candidates need standard deviations.
    let mut to_candidate = |(params, _, error): &(Params, f64, f64)| {
        Some(Candidate {
            pose: Isometry3::from_parts(
                Vector3::new(params[0], params[1], params[2]).into(),
                rotation(params),
            ),
            error: *error,
            std_devs: problem.std_devs(params, &mut buffers)?,
        })
    };
    let primary = to_candidate(candidates.first()?)?;
    let alternate = candidates
        .get(1)
        .filter(|(.., error)| *error <= MAX_ALTERNATE_ERROR_RATIO * primary.error.max(1.0))
        .and_then(&mut to_candidate);

    let camera = primary.pose * mount;
    let average_tag_distance = tags
        .iter()
        .map(|t| {
            let center = t.field.iter().map(|p| p.coords).sum::<Vector3<f64>>() / 4.0;
            (center - camera.translation.vector).norm()
        })
        .sum::<f64>()
        / tags.len() as f64;
    let area: f64 = tags
        .iter()
        .map(|t| {
            let p = t.pixels;
            (0..4)
                .map(|i| p[i][0] * p[(i + 1) % 4][1] - p[(i + 1) % 4][0] * p[i][1])
                .sum::<f64>()
                .abs()
                / 2.0
        })
        .sum();
    let tag_ids = tags.iter().filter(|t| t.id < 64).fold(0i64, |bits, t| bits | 1 << t.id);
    Some(Estimate {
        primary,
        alternate,
        tag_ids,
        average_tag_distance,
        tag_area: area / (image_size.0 as f64 * image_size.1 as f64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calibration() -> Calibration {
        Calibration {
            fx: 900.0,
            fy: 900.0,
            cx: 640.0,
            cy: 400.0,
            distortion: [-0.1, 0.03, 0.001, -0.002, 0.0],
            rms: None,
        }
    }

    /// Projects field points with OpenCV's distortion model.
    fn project(point: &Point3<f64>, camera: &Isometry3<f64>, k: &Calibration) -> [f64; 2] {
        let o = OPTICAL * (camera.inverse() * point).coords;
        let (x, y) = (o.x / o.z, o.y / o.z);
        let [k1, k2, p1, p2, k3] = k.distortion;
        let r2 = x * x + y * y;
        let radial = 1.0 + r2 * (k1 + r2 * (k2 + r2 * k3));
        let xd = x * radial + 2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x);
        let yd = y * radial + p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y;
        [k.fx * xd + k.cx, k.fy * yd + k.cy]
    }

    fn observe(id: u32, tag: Isometry3<f64>, camera: &Isometry3<f64>) -> TagObservation {
        let field = tag_corners(&tag, TAG_SIZE);
        let pixels = field.map(|p| project(&p, camera, &calibration()));
        TagObservation { id, pixels, covariance: CornerCovariance::identity(), field }
    }

    fn facing(x: f64, y: f64, z: f64, yaw_deg: f64) -> Isometry3<f64> {
        Isometry3::from_parts(
            Vector3::new(x, y, z).into(),
            UnitQuaternion::from_euler_angles(0.0, 0.0, yaw_deg.to_radians()),
        )
    }

    #[test]
    fn recovers_tilted_raised_robot_pose_from_tags_at_several_heights() {
        let mount =
            crate::config::Mount { x: 0.25, y: -0.1, z: 0.4, roll: 2.0, pitch: -12.0, yaw: 15.0 }
                .isometry();
        let robot = Isometry3::from_parts(
            Vector3::new(3.2, 1.7, 0.08).into(),
            UnitQuaternion::from_euler_angles(
                4f64.to_radians(),
                -6f64.to_radians(),
                160f64.to_radians(),
            ),
        );
        let camera = robot * mount;
        let tags = [
            observe(3, facing(0.0, 2.0, 1.2, 0.0), &camera),
            observe(4, facing(0.0, 1.0, 0.45, 0.0), &camera),
            observe(7, facing(0.5, 3.5, 0.4, -60.0), &camera),
        ];
        let estimate = solve(&tags, &calibration(), &mount, (1280, 800)).unwrap();
        // The floor prior pulls slightly toward flat, but close tags at several heights win.
        let error = estimate.primary.pose.inverse() * robot;
        assert!(error.translation.vector.norm() < 0.01, "{:?}", estimate.primary);
        assert!(error.rotation.angle() < 0.5f64.to_radians());
        assert!(estimate.primary.error < 0.1);
        assert_eq!(estimate.tag_ids, 1 << 3 | 1 << 4 | 1 << 7);
    }

    /// A real frame with the robot flat under the trench, seeing two ~19 px tags 4 m away. Without
    /// the floor prior the best pixel fit was 0.8 m underground and pitched 10°.
    #[test]
    fn far_coplanar_tags_stay_on_the_floor() {
        let calibration = Calibration {
            fx: 485.22714440524544,
            fy: 485.2050152053196,
            cx: 324.50469689213844,
            cy: 207.89836185791006,
            distortion: [
                -0.09948349064143425,
                0.13412293525870608,
                -0.00017105212871407996,
                -0.00030704710075745117,
                -0.11360614859723724,
            ],
            rms: None,
        };
        let mount = crate::config::Mount {
            x: -0.318389,
            y: 0.08255,
            z: 0.342468,
            pitch: -20.0,
            yaw: 180.0,
            ..Default::default()
        }
        .isometry();
        let tag = |id, y, pixels, sharp: bool| TagObservation {
            id,
            pixels,
            // One pixel of independent corner noise, which the floor prior's weight was chosen
            // against, or tight noise from sharp edges plus the shared edge bias.
            covariance: if sharp {
                CornerCovariance::identity() * 0.0125
                    + crate::apriltag::edge_bias(&pixels).expect("recorded tag is convex")
            } else {
                CornerCovariance::identity()
            },
            field: tag_corners(&Isometry3::translation(0.007747, y, 0.55245), 0.1651),
        };
        let tags = |sharp| {
            [
                tag(
                    29,
                    0.6659626,
                    [
                        [313.7897644042969, 366.0027770996092],
                        [332.9158325195313, 366.0675964355469],
                        [333.40338134765625, 346.87905883789074],
                        [314.0379943847656, 346.49871826171875],
                    ],
                    sharp,
                ),
                tag(
                    30,
                    1.0977626,
                    [
                        [365.49176025390625, 366.7007141113281],
                        [384.98632812499994, 366.7386779785156],
                        [384.40216064453125, 346.83721923828125],
                        [365.1754455566407, 346.60433959960943],
                    ],
                    sharp,
                ),
            ]
        };
        for sharp in [false, true] {
            let primary = solve(&tags(sharp), &calibration, &mount, (640, 480))
                .expect("tags give an estimate")
                .primary;
            let (roll, pitch, _) = primary.pose.rotation.euler_angles();
            assert!(primary.pose.translation.z.abs() < 0.1, "{primary:?}");
            assert!(roll.abs().max(pitch.abs()) < 2f64.to_radians(), "{primary:?}");
        }
    }

    #[test]
    fn single_distant_tag_returns_the_truth_as_a_candidate() {
        let mount = crate::config::Mount { z: 0.5, pitch: -20.0, ..Default::default() }.isometry();
        let robot = facing(5.0, 0.4, 0.0, 175.0);
        let camera = robot * mount;
        let tags = [observe(1, facing(0.0, 0.0, 1.4, 0.0), &camera)];
        let estimate = solve(&tags, &calibration(), &mount, (1280, 800)).unwrap();
        let close = |c: &Candidate| (c.pose.inverse() * robot).translation.vector.norm() < 1e-4;
        assert!(close(&estimate.primary) || estimate.alternate.as_ref().is_some_and(close));
    }

    /// The reported standard deviations match the scatter of estimates from noisy corners, with
    /// independent noise and with noise correlated across each tag's corners.
    #[test]
    fn std_devs_match_estimates_from_noisy_corners() {
        let mount = crate::config::Mount { z: 0.5, pitch: -15.0, ..Default::default() }.isometry();
        let robot = facing(2.5, 0.3, 0.0, 170.0);
        let camera = robot * mount;
        let clean = [
            observe(1, facing(0.0, 0.0, 0.8, 0.0), &camera),
            observe(2, facing(0.0, 1.2, 0.5, 0.0), &camera),
        ];
        // Deterministic standard normal samples (xorshift and Box-Muller).
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut uniform = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        let mut normal =
            move || (-2.0 * uniform().ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos();
        // A shift shared by all of a tag's corners doesn't average out over them, so treating
        // the corners as independent would understate the scatter.
        let x = SVector::<f64, 8>::from_fn(|r, _| if r % 2 == 0 { 1.0 } else { 0.0 });
        let y = SVector::<f64, 8>::from_fn(|r, _| if r % 2 == 1 { 1.0 } else { 0.0 });
        let shared =
            CornerCovariance::identity() * 0.05 + (x * x.transpose() + y * y.transpose()) * 0.25;
        let cases = [[CornerCovariance::identity() * 0.25; 2], [shared; 2]];
        for (case, covariances) in cases.iter().enumerate() {
            let solve_with = |pixels: &dyn Fn(usize) -> [[f64; 2]; 4]| {
                let tags: Vec<TagObservation> = clean
                    .iter()
                    .zip(covariances)
                    .enumerate()
                    .map(|(i, (t, &covariance))| TagObservation {
                        id: t.id,
                        pixels: pixels(i),
                        covariance,
                        field: t.field,
                    })
                    .collect();
                solve(&tags, &calibration(), &mount, (1280, 800))
                    .expect("tags give an estimate")
                    .primary
            };
            let predicted = solve_with(&|i| clean[i].pixels).std_devs;
            let factors = covariances.map(|c| c.cholesky().expect("covariance is positive").l());
            let runs = 400;
            let samples: Vec<Vector3<f64>> = (0..runs)
                .map(|_| {
                    let noise = factors.map(|l| l * SVector::<f64, 8>::from_fn(|_, _| normal()));
                    let pose = solve_with(&|i| {
                        std::array::from_fn(|c| {
                            let [x, y] = clean[i].pixels[c];
                            [x + noise[i][2 * c], y + noise[i][2 * c + 1]]
                        })
                    })
                    .pose;
                    let yaw = pose.rotation.euler_angles().2;
                    Vector3::new(pose.translation.x, pose.translation.y, yaw)
                })
                .collect();
            let mean = samples.iter().sum::<Vector3<f64>>() / f64::from(runs);
            let std = (samples
                .iter()
                .map(|s| (s - mean).component_mul(&(s - mean)))
                .sum::<Vector3<f64>>()
                / f64::from(runs - 1))
            .map(f64::sqrt);
            for i in 0..3 {
                let ratio = std[i] / predicted[i];
                assert!(
                    (0.85..1.15).contains(&ratio),
                    "case {case}, axis {i}: {std} vs {predicted}"
                );
            }
        }
    }
}
