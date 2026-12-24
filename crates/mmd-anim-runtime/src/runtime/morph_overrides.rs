use super::{ArmIk, IkSolveOptions, RuntimeInstance};
use crate::{AnimationClip, MorphIndex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MorphOverrideError {
    #[error("morph override indices and weights must have equal lengths")]
    LengthMismatch,
    #[error("morph override index {0} is out of range")]
    InvalidIndex(u32),
    #[error("morph override weight {0} must be finite")]
    NonFiniteWeight(usize),
    #[error("morph override frame must be finite")]
    NonFiniteFrame,
}

use crate::BoneIndex;
use glam::{Quat, Vec3A};

/// A preweighted correction for one evaluation.
#[derive(Clone, Copy, Debug)]
pub struct BoneDelta {
    pub bone: BoneIndex,
    /// Translation in parent coordinates.
    pub translation: Vec3A,
    /// Unit rotation in bone axes, applied as sampled * local_rotation.
    pub local_rotation: Quat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PoseLayerError {
    #[error(transparent)]
    Morph(#[from] MorphOverrideError),
    #[error("invalid bone index, translation or unit rotation at delta {0}")]
    InvalidDelta(usize),
    #[error("invalid arm chain or parameters at index {0}")]
    InvalidArm(usize),
}

impl RuntimeInstance {
    /// Evaluate a fresh clip (or rest) pose with sparse direct morph overrides.
    /// Overrides replace sampled weights before group expansion and bone morphs,
    /// then Append/IK run normally. Duplicate indices use the last value; weights
    /// are not clamped. Inputs are validated before any output is changed.
    /// Overrides only affect this call, so an empty input restores sampled values.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_with_morph_overrides(
        &mut self,
        clip: Option<&AnimationClip>,
        frame: f32,
        indices: &[u32],
        weights: &[f32],
        options: IkSolveOptions,
        ik_enabled: bool,
    ) -> Result<(), MorphOverrideError> {
        self.validate_overrides(frame, indices, weights)?;
        self.apply_layer(clip, frame, &[], indices, weights, &[], options, ik_enabled);
        Ok(())
    }

    /// Evaluate from clip or rest with one-shot deltas and direct morph overrides.
    /// Deltas compose in slice order before morph expansion, append and IK.
    /// Morph duplicates use the last weight. Errors leave the prior pose intact.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_with_pose_layer(
        &mut self,
        clip: Option<&AnimationClip>,
        frame: f32,
        deltas: &[BoneDelta],
        indices: &[u32],
        weights: &[f32],
        options: IkSolveOptions,
        ik_enabled: bool,
    ) -> Result<(), PoseLayerError> {
        self.evaluate_with_arm_ik(
            clip,
            frame,
            deltas,
            indices,
            weights,
            &[],
            options,
            ik_enabled,
        )
    }

    /// Apply arms in slice order after morph expansion and before append and MMD IK.
    /// Each arm sees preceding corrections. ik_enabled controls only MMD IK.
    /// All inputs are validated before changing the pose.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_with_arm_ik(
        &mut self,
        clip: Option<&AnimationClip>,
        frame: f32,
        deltas: &[BoneDelta],
        indices: &[u32],
        weights: &[f32],
        arms: &[ArmIk],
        options: IkSolveOptions,
        ik_enabled: bool,
    ) -> Result<(), PoseLayerError> {
        self.validate_overrides(frame, indices, weights)?;
        for (i, d) in deltas.iter().enumerate() {
            if d.bone.as_usize() >= self.pose.local_rotations().len()
                || !d.translation.is_finite()
                || !d.local_rotation.is_normalized()
            {
                return Err(PoseLayerError::InvalidDelta(i));
            }
        }
        for (i, arm) in arms.iter().enumerate() {
            if !arm.valid(&self.model) {
                return Err(PoseLayerError::InvalidArm(i));
            }
        }
        self.apply_layer(
            clip, frame, deltas, indices, weights, arms, options, ik_enabled,
        );
        Ok(())
    }

    fn validate_overrides(
        &self,
        frame: f32,
        indices: &[u32],
        weights: &[f32],
    ) -> Result<(), MorphOverrideError> {
        if !frame.is_finite() {
            return Err(MorphOverrideError::NonFiniteFrame);
        }
        if indices.len() != weights.len() {
            return Err(MorphOverrideError::LengthMismatch);
        }
        for (i, (&index, &weight)) in indices.iter().zip(weights).enumerate() {
            if index as usize >= self.pose.morph_weights().len() {
                return Err(MorphOverrideError::InvalidIndex(index));
            }
            if !weight.is_finite() {
                return Err(MorphOverrideError::NonFiniteWeight(i));
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_layer(
        &mut self,
        clip: Option<&AnimationClip>,
        frame: f32,
        deltas: &[BoneDelta],
        indices: &[u32],
        weights: &[f32],
        arms: &[ArmIk],
        options: IkSolveOptions,
        ik_enabled: bool,
    ) {
        if let Some(clip) = clip {
            clip.apply_to_pose(frame, &mut self.pose);
        } else {
            self.pose.reset_local_pose();
        }
        for d in deltas {
            self.pose.set_local_position_offset(
                d.bone,
                self.pose.local_position_offset(d.bone) + d.translation,
            );
            self.pose.set_local_rotation(
                d.bone,
                (self.pose.local_rotation(d.bone) * d.local_rotation).normalize(),
            );
        }
        for (&index, &weight) in indices.iter().zip(weights) {
            self.pose.set_morph_weight(MorphIndex(index), weight);
        }
        self.expand_morphs();
        for arm in arms {
            self.solve_arm(arm);
        }
        if !ik_enabled {
            for index in 0..self.pose.ik_enabled().len() {
                self.pose.set_ik_enabled(index, false);
            }
        }
        self.evaluate_current_pose_with_ik_options(options);
    }
}
