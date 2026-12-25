use super::RuntimeInstance;
use crate::{BoneIndex, ModelArena};
use glam::{Quat, Vec3A};

/// Both variants use model-space axes before append and MMD IK.
#[derive(Clone, Copy, Debug)]
pub enum ArmTarget {
    Position(Vec3A),
    /// Relative to the corrected, morph-expanded wrist.
    Offset(Vec3A),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WristMode {
    PreserveModelRotation,
    FollowArm,
}

/// A host-defined chain. Intermediate bones keep their local rotations.
/// Active corrections require unrestricted upper arm and elbow rotations.
/// Preserving the wrist also requires an unrestricted wrist.
/// Zero-length segments are skipped. Targets outside reach clamp to the reach shell.
#[derive(Clone, Copy, Debug)]
pub struct ArmIk {
    pub upper_arm: BoneIndex,
    pub elbow: BoneIndex,
    pub wrist: BoneIndex,
    pub target: ArmTarget,
    /// Model-space pole point. Defaults to the current bend transported to the new axis.
    pub elbow_hint: Option<Vec3A>,
    /// Blend local rotations from the incoming pose (0) to the solution (1).
    pub weight: f32,
    pub wrist_mode: WristMode,
}

impl ArmIk {
    pub(super) fn valid(&self, m: &ModelArena) -> bool {
        let ancestor =
            |a, b| std::iter::successors(m.parent_index(b), |&i| m.parent_index(i)).any(|i| i == a);
        let (ArmTarget::Position(t) | ArmTarget::Offset(t)) = self.target;
        (0.0..=1.0).contains(&self.weight)
            && t.is_finite()
            && self.elbow_hint.is_none_or(|p| p.is_finite())
            && [self.upper_arm, self.elbow, self.wrist]
                .iter()
                .all(|i| i.as_usize() < m.bone_count())
            && ancestor(self.upper_arm, self.elbow)
            && ancestor(self.elbow, self.wrist)
            && (self.weight == 0.0
                || (m.fixed_axis_constraint(self.upper_arm).is_none()
                    && m.fixed_axis_constraint(self.elbow).is_none()
                    && (self.wrist_mode == WristMode::FollowArm
                        || m.fixed_axis_constraint(self.wrist).is_none())))
    }
}

// Avoid the near-parallel cutoff of from_rotation_arc for small edits.
fn swing(from: Vec3A, to: Vec3A, fallback: Vec3A) -> Quat {
    // Keep cancellation near 180 degrees from tilting the rotation axis.
    let cross = from.as_dvec3().cross(to.as_dvec3()).as_vec3a();
    let dot = from.dot(to);
    if let Some(axis) = cross.try_normalize() {
        Quat::from_axis_angle(axis.into(), cross.length().atan2(dot))
    } else if dot < 0.0 {
        Quat::from_axis_angle(fallback.into(), std::f32::consts::PI)
    } else {
        Quat::IDENTITY
    }
}

impl RuntimeInstance {
    // Read the fresh local channels only. Cached world matrices include previous IK.
    fn arm_transform(&self, bone: BoneIndex) -> (Vec3A, Quat) {
        let mut pos = Vec3A::ZERO;
        let mut rot = Quat::IDENTITY;
        for i in std::iter::successors(Some(bone), |&i| self.model.parent_index(i)) {
            let mut q = self.pose.local_rotation(i);
            if let Some(axis) = self.model.fixed_axis_constraint(i) {
                q = crate::ik_primitive::constrain_rotation_to_axis(q, axis);
            }
            pos = self.model.rest_position(i) + self.pose.local_position_offset(i) + q * pos;
            rot = q * rot;
        }
        (pos, rot.normalize())
    }

    fn rotate_arm_joint(&mut self, b: BoneIndex, world: Quat, delta: Quat, weight: f32) {
        let local = self.pose.local_rotation(b);
        let solved = (local * world.conjugate() * delta * world).normalize();
        self.pose
            .set_local_rotation(b, local.slerp(solved, weight).normalize());
    }

    pub(super) fn solve_arm(&mut self, a: &ArmIk) {
        if a.weight == 0.0 {
            return;
        }
        let (s, upper) = self.arm_transform(a.upper_arm);
        let (e, elbow) = self.arm_transform(a.elbow);
        let (w, wrist) = self.arm_transform(a.wrist);
        let goal = match a.target {
            ArmTarget::Position(t) => t.as_dvec3(),
            ArmTarget::Offset(t) => w.as_dvec3() + t.as_dvec3(),
        };
        if goal == w.as_dvec3() && a.elbow_hint.is_none() {
            return;
        }
        let u = e - s;
        let v = w - e;
        let (l, r) = (u.length(), v.length());
        if l <= 1e-6 || r <= 1e-6 || !(l + r).is_finite() {
            return;
        }
        let old = (w - s).try_normalize().unwrap_or(u / l);
        // A finite f32 target can overflow when squared before reach clamping.
        let reach = goal - s.as_dvec3();
        let axis = reach.try_normalize().map(|v| v.as_vec3a()).unwrap_or(old);
        let project = |p: Vec3A, n: Vec3A| {
            let d = n.cross(p.cross(n));
            if d.length_squared() > 1e-10 * p.length_squared() {
                d.try_normalize()
            } else {
                None
            }
        };
        // A straight arm has no bend plane. Anchor it to the upper arm so
        // crossing a model-space coordinate plane cannot flip the elbow.
        let bend = project(u, old).unwrap_or_else(|| {
            let rest = self.model.rest_world_position(a.elbow)
                - self.model.rest_world_position(a.upper_arm);
            let rest_axis = rest.try_normalize().unwrap_or(Vec3A::X);
            let reference = upper * rest_axis.any_orthonormal_vector();
            swing(upper * rest_axis, old, reference) * reference
        });
        let pole = a
            .elbow_hint
            .and_then(|p| project(p - s, axis))
            .unwrap_or_else(|| swing(old, axis, bend) * bend);
        let distance = (reach.length() as f32).clamp((l - r).abs(), l + r);
        let along = if distance == 0.0 {
            0.0
        } else if distance >= l + r {
            l
        } else if distance <= (l - r).abs() {
            l.copysign(l - r)
        } else {
            ((l - r) * (l + r) / distance + distance) * 0.5
        };
        let desired = axis * along + pole * ((l - along) * (l + along)).max(0.0).sqrt();
        let forearm = axis * distance - desired;
        let Some(dir) = desired.try_normalize() else {
            return;
        };
        let Some(end) = forearm.try_normalize() else {
            return;
        };
        let first = swing(u / l, dir, (u / l).any_orthonormal_vector());
        let next = first * (v / r);
        let second = swing(next, end, next.any_orthonormal_vector());
        self.rotate_arm_joint(a.upper_arm, upper, first, a.weight);
        self.rotate_arm_joint(a.elbow, first * elbow, second, a.weight);
        if a.wrist_mode == WristMode::PreserveModelRotation {
            let (_, now) = self.arm_transform(a.wrist);
            let local = self.pose.local_rotation(a.wrist);
            self.pose
                .set_local_rotation(a.wrist, (local * now.conjugate() * wrist).normalize());
        }
    }
}
