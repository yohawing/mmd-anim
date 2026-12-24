use std::sync::Arc;

use glam::{Quat, Vec3A};

use crate::ik_primitive::ChainLinkState;
use crate::{AnimationClip, ModelArena, PoseArena};

mod arm;
pub use arm::{ArmIk, ArmTarget, WristMode};
mod host_rig;
mod ik;
mod morph;
mod morph_overrides;
pub use morph_overrides::{BoneDelta, MorphOverrideError, PoseLayerError};
mod physics;
mod world;

#[cfg(test)]
use crate::ik_primitive::{
    LimitedAxesLinkStepInput, PlaneLinkStepInput, axis_vec, decompose_euler_xyz, euler_xyz_to_quat,
    limit_axis_bounds, quat_to_rotation_mat3, signed_projected_angle, solve_limited_axes_link_step,
    solve_plane_link_step,
};

#[derive(Debug)]
struct IkScratch {
    links: Vec<crate::IkLink>,
    base_rotations: Vec<Quat>,
    base_ik_rotations: Vec<Quat>,
    ik_rotations: Vec<Quat>,
    chain_states: Vec<ChainLinkState>,
}

impl IkScratch {
    fn new(model: &ModelArena) -> Self {
        let max_links = model
            .ik_solvers()
            .iter()
            .map(|s| s.links.len())
            .max()
            .unwrap_or(0);
        IkScratch {
            links: Vec::with_capacity(max_links),
            base_rotations: Vec::with_capacity(max_links),
            base_ik_rotations: Vec::with_capacity(max_links),
            ik_rotations: Vec::with_capacity(max_links),
            chain_states: Vec::with_capacity(max_links),
        }
    }
}

#[derive(Debug)]
struct GroupMorphFrame {
    morph_idx: usize,
    weight: f32,
    next_offset: u32,
}

#[derive(Debug)]
struct MorphScratch {
    expanded_weights: Vec<f32>,
    group_stack: Vec<GroupMorphFrame>,
}

impl MorphScratch {
    fn new(morph_count: usize) -> Self {
        Self {
            expanded_weights: vec![0.0; morph_count],
            // Grow to the graph depth on first use, then reuse that allocation.
            // Reserving morph_count here would penalize models with many
            // non-group morphs and every additional runtime instance.
            group_stack: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IkSolverRuntimeStats {
    pub solver_evaluations: u64,
    pub configured_iterations: u64,
    pub executed_iterations: u64,
    pub tolerance_precheck_breaks: u64,
    pub tolerance_post_iteration_breaks: u64,
    /// Retained for diagnostic compatibility; MMD CCD does not roll back.
    pub rollback_breaks: u64,
    pub max_iteration_exhaustions: u64,
    pub link_visits: u64,
    pub link_steps: u64,
    pub final_distance_sum: f64,
    pub final_distance_max: f32,
    pub exhausted_final_distance_sum: f64,
    pub exhausted_final_distance_max: f32,
}

impl IkSolverRuntimeStats {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IkSolveOptions {
    /// Goal distance at or below which the solver stops. Defaults to `1e-4` model units.
    /// Zero disables only this distance test; MMD directional convergence remains active.
    pub tolerance: f32,
    /// Optional per-chain iteration cap, applied after the MMD minimum-budget correction.
    pub max_iterations_cap: Option<u32>,
}

pub use host_rig::{HostRigDefinition, HostRigError, HostRigEvaluation};
pub use physics::{PhysicsMode, PhysicsStepStats, PhysicsTickConfig};

impl Default for IkSolveOptions {
    fn default() -> Self {
        Self {
            // Distance tolerance supplements MMD directional convergence.
            tolerance: 1.0e-4,
            max_iterations_cap: None,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum WorldMatrixBoneUpdateCategory {
    LeadingBookend,
    PhaseLoop,
    TrailingBookend,
    IkLinkChange,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct HostPoseView<'a> {
    pub local_position_offsets: &'a [Vec3A],
    pub local_rotations: &'a [Quat],
    pub local_scales: &'a [Vec3A],
    pub morph_weights: &'a [f32],
    pub ik_enabled: &'a [u8],
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HostPoseError {
    #[error("bone count mismatch: expected {expected}, got {got}")]
    BoneCountMismatch { expected: usize, got: usize },
    #[error("morph count mismatch: expected {expected}, got {got}")]
    MorphCountMismatch { expected: usize, got: usize },
    #[error("ik count mismatch: expected {expected}, got {got}")]
    IkCountMismatch { expected: usize, got: usize },
    #[error("non-finite value in {field} at index {index}")]
    NonFiniteValue { field: &'static str, index: usize },
    #[error("non-normalized quaternion at local_rotations[{index}]")]
    NonNormalizedQuaternion { index: usize },
}

/// Evaluates a model pose, including MMD's retained IK accumulators for links
/// dependent on IK-sourced append transforms. All evaluation entry points share
/// this history. Use [`Self::reset_ik_history`] to begin an independent sequence.
#[derive(Debug)]
pub struct RuntimeInstance {
    // Rest-relative world transforms, independent of caller-supplied inverse binds.
    // Keeping these matrices avoids quaternion round trips between CCD updates.
    transform_matrices: Vec<glam::Mat4>,
    host_rig: Option<host_rig::HostRigScratch>,
    model: Arc<ModelArena>,
    pose: PoseArena,
    physics_mode: PhysicsMode,
    physics_tick_config: PhysicsTickConfig,
    physics_accumulator_seconds: f32,
    ik_scratch: IkScratch,
    ik_history: Vec<Option<Quat>>,
    ik_target_history: Vec<(crate::BoneIndex, glam::Mat4)>,
    evaluation_layer_bones: [Vec<Vec<crate::BoneIndex>>; 2],
    ik_deferred_append_bones: Vec<bool>,
    morph_scratch: MorphScratch,
    ik_stats: Vec<IkSolverRuntimeStats>,
    ik_link_change_update_bones: Vec<Option<Vec<crate::BoneIndex>>>,
    ik_link_step_update_scopes: Vec<Option<ik::IkLinkStepUpdateScope>>,
    /// Reused cycle guard for recursive append updates, kept here so the
    /// per-bone append refresh does not allocate.
    append_visiting: Vec<crate::BoneIndex>,
    /// Pure per-bone cache of the last world update, keyed by the bit patterns
    /// of its effective local channels and parent transform. See
    /// `world::WorldMemoEntry`.
    world_memo: Vec<Option<world::WorldMemoEntry>>,
    /// Pure per-append cache of the last solved append transform, indexed by
    /// append index. See `world::AppendMemoEntry`.
    append_memo: Vec<Option<world::AppendMemoEntry>>,
    /// Set only while an IK solver's final link-change refresh runs. That
    /// refresh revisits hundreds of bones per solver whose inputs rarely
    /// changed; elsewhere most memo lookups miss and only add overhead.
    evaluation_memo_active: bool,
    /// Test-only switch that bypasses both evaluation memos, used to prove the
    /// memoized evaluation is bit-identical to recomputing every bone.
    #[cfg(test)]
    evaluation_memo_disabled: bool,
    #[cfg(test)]
    world_memo_hit_count: usize,
    #[cfg(test)]
    world_memo_miss_count: usize,
    #[cfg(test)]
    append_memo_hit_count: usize,
    #[cfg(test)]
    append_memo_miss_count: usize,
    /// Test-only switch back to refreshing the full link-change scope after
    /// every CCD link step, used to prove the narrowed step scope is exact.
    #[cfg(test)]
    ik_link_step_uses_full_scope: bool,
    #[cfg(test)]
    world_matrix_bone_update_count: usize,
    #[cfg(test)]
    world_matrix_bone_update_category: WorldMatrixBoneUpdateCategory,
    #[cfg(test)]
    world_matrix_bone_update_leading_bookend_count: usize,
    #[cfg(test)]
    world_matrix_bone_update_phase_loop_count: usize,
    #[cfg(test)]
    world_matrix_bone_update_trailing_bookend_count: usize,
    #[cfg(test)]
    world_matrix_bone_update_ik_link_change_count: usize,
    #[cfg(test)]
    world_matrix_bone_update_other_count: usize,
}

impl RuntimeInstance {
    pub fn new(model: Arc<ModelArena>) -> Self {
        let morph_count = model.morph_count() as usize;
        Self::new_with_morph_count(model, morph_count)
    }

    pub fn new_with_morph_count(model: Arc<ModelArena>, morph_count: usize) -> Self {
        let ik_count = model.ik_count();
        Self::new_with_counts(model, morph_count, ik_count)
    }

    pub fn new_with_counts(model: Arc<ModelArena>, morph_count: usize, ik_count: usize) -> Self {
        let morph_count = morph_count.max(model.morph_count() as usize);
        let ik_count = ik_count.max(model.ik_count());
        let pose = PoseArena::new_with_counts(model.bone_count(), morph_count, ik_count);
        let ik_scratch = IkScratch::new(&model);
        let ik_history = Self::initial_ik_history(&model);
        let ik_target_history = Self::initial_ik_target_history(&model);
        let ik_deferred_append_bones = Self::ik_deferred_append_bones(&model);
        let layers = Self::evaluation_layers(&model);
        let evaluation_layer_bones = std::array::from_fn(|phase| {
            let mut groups = std::collections::BTreeMap::<i32, Vec<crate::BoneIndex>>::new();
            for &bone in model.eval_order_for_phase(phase != 0) {
                groups
                    .entry(layers[bone.as_usize()])
                    .or_default()
                    .push(bone);
            }
            groups.into_values().collect()
        });
        let morph_scratch = MorphScratch::new(morph_count);
        let ik_stats = vec![IkSolverRuntimeStats::default(); model.ik_count()];
        let ik_link_change_update_bones = vec![None; model.ik_count()];
        let ik_link_step_update_scopes = vec![None; model.ik_count()];
        let world_memo = vec![None; model.bone_count()];
        let append_memo = vec![None; model.append_transforms().len()];
        Self {
            transform_matrices: vec![glam::Mat4::IDENTITY; model.bone_count()],
            host_rig: None,
            model,
            pose,
            physics_mode: PhysicsMode::default(),
            physics_tick_config: PhysicsTickConfig::default(),
            physics_accumulator_seconds: 0.0,
            ik_scratch,
            ik_history,
            ik_target_history,
            evaluation_layer_bones,
            ik_deferred_append_bones,
            morph_scratch,
            ik_stats,
            ik_link_change_update_bones,
            ik_link_step_update_scopes,
            append_visiting: Vec::new(),
            world_memo,
            append_memo,
            evaluation_memo_active: false,
            #[cfg(test)]
            evaluation_memo_disabled: false,
            #[cfg(test)]
            world_memo_hit_count: 0,
            #[cfg(test)]
            world_memo_miss_count: 0,
            #[cfg(test)]
            append_memo_hit_count: 0,
            #[cfg(test)]
            append_memo_miss_count: 0,
            #[cfg(test)]
            ik_link_step_uses_full_scope: false,
            #[cfg(test)]
            world_matrix_bone_update_count: 0,
            #[cfg(test)]
            world_matrix_bone_update_category: WorldMatrixBoneUpdateCategory::default(),
            #[cfg(test)]
            world_matrix_bone_update_leading_bookend_count: 0,
            #[cfg(test)]
            world_matrix_bone_update_phase_loop_count: 0,
            #[cfg(test)]
            world_matrix_bone_update_trailing_bookend_count: 0,
            #[cfg(test)]
            world_matrix_bone_update_ik_link_change_count: 0,
            #[cfg(test)]
            world_matrix_bone_update_other_count: 0,
        }
    }

    #[inline]
    pub fn model(&self) -> &ModelArena {
        &self.model
    }

    #[inline]
    pub fn pose(&self) -> &PoseArena {
        &self.pose
    }

    #[inline]
    pub fn pose_mut(&mut self) -> &mut PoseArena {
        &mut self.pose
    }

    /// Clear retained MMD IK accumulators and effector history before a fresh sequence.
    ///
    /// This does not change the input pose or world matrices. Apply a fresh input
    /// pose (or evaluate a clip frame) after clearing. Resetting local pose data
    /// alone does not clear this history. Recreate or reset the history explicitly
    /// when independent, reproducible samples are required.
    pub fn reset_ik_history(&mut self) {
        for rotation in self.ik_history.iter_mut().flatten() {
            *rotation = Quat::IDENTITY;
        }
        self.ik_target_history = Self::initial_ik_target_history(&self.model);
    }

    pub fn evaluate_current_pose(&mut self) {
        self.pose.reset_ik_rotations();
        self.evaluate_current_pose_ordered(IkSolveOptions::default());
    }

    pub fn evaluate_current_pose_with_ik_options(&mut self, options: IkSolveOptions) {
        self.pose.reset_ik_rotations();
        self.evaluate_current_pose_ordered(options);
    }

    /// Evaluate the current pose by updating world matrices only, without
    /// running any IK solver. This is useful for diagnostics that need to
    /// inspect clip/VMD state before IK is applied.
    pub fn evaluate_current_pose_without_ik(&mut self) {
        self.pose.reset_ik_rotations();
        self.update_world_matrices();
    }

    fn evaluate_current_pose_ordered(&mut self, options: IkSolveOptions) {
        self.begin_current_pose_evaluation();
        let mut earliest_after_physics_eval_order_position = None;
        self.evaluate_current_pose_phase(
            false,
            options,
            &mut earliest_after_physics_eval_order_position,
        );
        self.evaluate_current_pose_phase(
            true,
            options,
            &mut earliest_after_physics_eval_order_position,
        );
        self.finish_current_pose_evaluation(earliest_after_physics_eval_order_position);
    }

    pub fn evaluate_current_pose_before_physics(&mut self) {
        self.evaluate_current_pose_before_physics_with_ik_options(IkSolveOptions::default());
    }

    pub fn evaluate_current_pose_before_physics_with_ik_options(
        &mut self,
        options: IkSolveOptions,
    ) {
        self.pose.reset_ik_rotations();
        self.begin_current_pose_evaluation();
        let mut earliest_after_physics_eval_order_position = None;
        self.evaluate_current_pose_phase(
            false,
            options,
            &mut earliest_after_physics_eval_order_position,
        );
    }

    pub fn evaluate_current_pose_after_physics(&mut self) {
        self.evaluate_current_pose_after_physics_with_ik_options(IkSolveOptions::default());
    }

    pub fn evaluate_current_pose_after_physics_with_ik_options(&mut self, options: IkSolveOptions) {
        let mut earliest_after_physics_eval_order_position = None;
        self.evaluate_current_pose_phase(
            true,
            options,
            &mut earliest_after_physics_eval_order_position,
        );
        self.finish_current_pose_evaluation(earliest_after_physics_eval_order_position);
    }

    fn begin_current_pose_evaluation(&mut self) {
        self.pose.reset_append_transforms();
        #[cfg(test)]
        self.set_world_matrix_bone_update_category(WorldMatrixBoneUpdateCategory::LeadingBookend);
        self.update_world_matrices_using_current_append_from_eval_order_position(0);
        // A later layer has not executed its world pass yet. CcdIk observes
        // the preceding evaluation's effector matrix (initially the rest pose).
        for &(bone, world) in &self.ik_target_history {
            if !self.is_host_driven(bone) {
                self.pose.set_world_matrix(bone, world);
                self.transform_matrices[bone.as_usize()] = world
                    * glam::Mat4::from_translation((-self.model.rest_world_position(bone)).into());
                self.pose
                    .set_skinning_matrix(bone, world * self.model.inverse_bind_matrix(bone));
            }
        }
    }

    fn evaluate_current_pose_phase(
        &mut self,
        after_physics: bool,
        options: IkSolveOptions,
        earliest_after_physics_eval_order_position: &mut Option<usize>,
    ) {
        // BoneFrameTransform in MikuMikuStudio 1b9acad6: finish the layer's
        // world pass before its CCD pass, including targets after controllers.
        let phase = usize::from(after_physics);
        for layer in 0..self.evaluation_layer_bones[phase].len() {
            let bone_count = self.evaluation_layer_bones[phase][layer].len();
            for index in 0..bone_count {
                let bone = self.evaluation_layer_bones[phase][layer][index];
                if after_physics {
                    let position = self.model.eval_order_position(bone);
                    *earliest_after_physics_eval_order_position = Some(
                        (*earliest_after_physics_eval_order_position)
                            .map_or(position, |earliest| earliest.min(position)),
                    );
                }
                if self.model.append_transform_index(bone).is_some() {
                    self.pose.reset_append_transform(bone);
                    self.update_append_transform_for_bone(bone);
                }
                #[cfg(test)]
                self.set_world_matrix_bone_update_category(
                    WorldMatrixBoneUpdateCategory::PhaseLoop,
                );
                self.update_world_matrix_for_bone(bone);
            }
            for index in 0..bone_count {
                let bone = self.evaluation_layer_bones[phase][layer][index];
                let ik_solver_count = self.model.ik_solver_count_for_bone(bone);
                for local_index in 0..ik_solver_count {
                    let ik_index = self.model.ik_solver_index_for_bone(bone, local_index);
                    self.solve_ik_solver(ik_index, options, after_physics);
                }
            }
            // PostIkPass updates append-dependent effectors after all solvers
            // in their layer, even when their own IK controller is disabled.
            for index in 0..bone_count {
                let bone = self.evaluation_layer_bones[phase][layer][index];
                if self.ik_deferred_append_bones[bone.as_usize()] {
                    self.update_append_transform_for_bone(bone);
                    self.update_world_matrix_for_bone(bone);
                }
            }
        }
    }

    fn finish_current_pose_evaluation(
        &mut self,
        earliest_after_physics_eval_order_position: Option<usize>,
    ) {
        let mut trailing_refresh_start = earliest_after_physics_eval_order_position;
        for append in self.model.append_transforms() {
            let source_position = self.model.eval_order_position(append.source_bone);
            let target_position = self.model.eval_order_position(append.target_bone);
            if target_position < source_position {
                trailing_refresh_start = Some(
                    trailing_refresh_start
                        .map_or(target_position, |start| start.min(target_position)),
                );
            }
        }

        if let Some(start_position) = trailing_refresh_start {
            let start_position =
                self.expand_update_start_for_append_dependencies(start_position, None);
            #[cfg(test)]
            self.set_world_matrix_bone_update_category(
                WorldMatrixBoneUpdateCategory::TrailingBookend,
            );
            self.update_world_matrices_from_eval_order_position(start_position);
        }
        for (bone, world) in &mut self.ik_target_history {
            *world = self.pose.world_matrices()[bone.as_usize()];
        }
    }

    pub fn evaluate_rest_pose(&mut self) {
        self.pose.reset_local_pose();
        self.evaluate_current_pose();
    }

    /// Apply a complete host-owned pose and expand its morphs.
    ///
    /// The supplied local offsets are the base pose. Group morph weights are
    /// expanded and bone-morph offsets are applied after all input validation
    /// and pose slices have been copied, matching clip evaluation semantics.
    pub fn apply_host_pose(&mut self, view: &HostPoseView) -> Result<(), HostPoseError> {
        self.validate_host_pose(view)?;
        self.apply_validated_host_pose(view);
        Ok(())
    }

    fn apply_validated_host_pose(&mut self, view: &HostPoseView) {
        self.pose
            .set_local_position_offsets_from_slice(view.local_position_offsets);
        self.pose
            .set_local_rotations_from_slice(view.local_rotations);
        self.pose.set_local_scales_from_slice(view.local_scales);
        self.pose.set_morph_weights_from_slice(view.morph_weights);
        self.pose.set_ik_enabled_from_slice(view.ik_enabled);
        self.expand_morphs();
    }

    fn validate_host_pose(&self, view: &HostPoseView) -> Result<(), HostPoseError> {
        let bone_count = self.model.bone_count();
        let morph_count = self.pose.morph_weights().len();
        let ik_count = self.pose.ik_enabled().len();

        if view.local_position_offsets.len() != bone_count {
            return Err(HostPoseError::BoneCountMismatch {
                expected: bone_count,
                got: view.local_position_offsets.len(),
            });
        }
        if view.local_rotations.len() != bone_count {
            return Err(HostPoseError::BoneCountMismatch {
                expected: bone_count,
                got: view.local_rotations.len(),
            });
        }
        if view.local_scales.len() != bone_count {
            return Err(HostPoseError::BoneCountMismatch {
                expected: bone_count,
                got: view.local_scales.len(),
            });
        }
        if view.morph_weights.len() != morph_count {
            return Err(HostPoseError::MorphCountMismatch {
                expected: morph_count,
                got: view.morph_weights.len(),
            });
        }
        if view.ik_enabled.len() != ik_count {
            return Err(HostPoseError::IkCountMismatch {
                expected: ik_count,
                got: view.ik_enabled.len(),
            });
        }

        for (i, v) in view.local_position_offsets.iter().enumerate() {
            if !v.is_finite() {
                return Err(HostPoseError::NonFiniteValue {
                    field: "local_position_offsets",
                    index: i,
                });
            }
        }
        for (i, q) in view.local_rotations.iter().enumerate() {
            if !q.is_finite() {
                return Err(HostPoseError::NonFiniteValue {
                    field: "local_rotations",
                    index: i,
                });
            }
            if (q.length_squared() - 1.0).abs() > 1e-3 {
                return Err(HostPoseError::NonNormalizedQuaternion { index: i });
            }
        }
        for (i, v) in view.local_scales.iter().enumerate() {
            if !v.is_finite() {
                return Err(HostPoseError::NonFiniteValue {
                    field: "local_scales",
                    index: i,
                });
            }
        }
        for (i, w) in view.morph_weights.iter().enumerate() {
            if !w.is_finite() {
                return Err(HostPoseError::NonFiniteValue {
                    field: "morph_weights",
                    index: i,
                });
            }
        }

        Ok(())
    }

    /// Evaluate a clip sample. MMD IK links under an IK-dependent append transform
    /// retain their accumulated rotation across evaluations, including repeated
    /// evaluations of the same frame. Use [`Self::reset_ik_history`] to begin an
    /// independent sequence; ordinary IK links remain stateless.
    pub fn evaluate_clip_frame(&mut self, clip: &AnimationClip, frame: f32) {
        clip.apply_to_pose(frame, &mut self.pose);
        self.expand_morphs();
        self.evaluate_current_pose();
    }

    pub fn evaluate_clip_frame_with_ik_options(
        &mut self,
        clip: &AnimationClip,
        frame: f32,
        options: IkSolveOptions,
    ) {
        clip.apply_to_pose(frame, &mut self.pose);
        self.expand_morphs();
        self.evaluate_current_pose_with_ik_options(options);
    }

    pub fn evaluate_clip_frame_before_physics(&mut self, clip: &AnimationClip, frame: f32) {
        self.evaluate_clip_frame_before_physics_with_ik_options(
            clip,
            frame,
            IkSolveOptions::default(),
        );
    }

    pub fn evaluate_clip_frame_before_physics_with_ik_options(
        &mut self,
        clip: &AnimationClip,
        frame: f32,
        options: IkSolveOptions,
    ) {
        clip.apply_to_pose(frame, &mut self.pose);
        self.expand_morphs();
        self.evaluate_current_pose_before_physics_with_ik_options(options);
    }

    /// Evaluate a clip frame but stop before solving IK. Applies the clip to
    /// the pose, expands morphs, and updates world matrices - the same setup
    /// as [`Self::evaluate_clip_frame`] but without calling `solve_enabled_ik`.
    /// Useful for diagnostics that need to inspect pre-IK runtime state.
    pub fn evaluate_clip_frame_without_ik(&mut self, clip: &AnimationClip, frame: f32) {
        clip.apply_to_pose(frame, &mut self.pose);
        self.expand_morphs();
        self.pose.reset_ik_rotations();
        self.update_world_matrices();
    }

    pub fn reset_ik_runtime_stats(&mut self) {
        for stats in &mut self.ik_stats {
            stats.reset();
        }
    }

    pub fn ik_runtime_stats(&self) -> &[IkSolverRuntimeStats] {
        &self.ik_stats
    }

    #[inline]
    pub fn append_position_offset(&self, bone: crate::BoneIndex) -> glam::Vec3A {
        self.pose.append_position_offset(bone)
    }

    #[inline]
    pub fn append_rotation(&self, bone: crate::BoneIndex) -> glam::Quat {
        self.pose.append_rotation(bone)
    }

    #[inline]
    pub fn ik_enabled(&self) -> &[u8] {
        self.pose.ik_enabled()
    }
}

#[cfg(test)]
mod tests;
