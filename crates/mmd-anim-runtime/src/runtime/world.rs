use glam::{Mat4, Quat, Vec3A};

use crate::{
    append_primitive::{AppendPrimitiveInput, AppendPrimitiveOutput, solve_append_transform},
    ik_primitive::constrain_rotation_to_axis,
};

#[cfg(test)]
use super::WorldMatrixBoneUpdateCategory;

use super::RuntimeInstance;

/// Bit patterns of the inputs of one bone's world update that vary per
/// evaluation: effective local rotation (4), offset (3), scale (3) and the
/// parent's rest-relative transform (16, zero for a root bone).
type WorldMemoKey = [u32; 26];

/// Bit patterns of a solved append transform's source rotation (4) and source
/// position offset (3).
type AppendMemoKey = [u32; 7];

/// Pure cache of one bone's last world update.
///
/// Everything else the update reads (rest position, inverse bind, append and
/// fixed-axis configuration, parent index) is a constant of the instance's
/// immutable `Arc<ModelArena>`. A hit writes the cached outputs exactly where
/// the computation writes them, so outputs overwritten elsewhere (host rig,
/// IK target history, physics writeback) never need invalidation.
#[derive(Clone, Copy, Debug)]
pub(super) struct WorldMemoEntry {
    key: WorldMemoKey,
    skin: Mat4,
    world: Mat4,
    skinning: Mat4,
}

/// Pure cache of one append transform's last solve. Ratio and affect flags are
/// constants of the append definition.
#[derive(Clone, Copy, Debug)]
pub(super) struct AppendMemoEntry {
    key: AppendMemoKey,
    output: AppendPrimitiveOutput,
}

fn world_memo_key(
    local_rotation: Quat,
    offset: Vec3A,
    local_scale: Vec3A,
    parent: Option<&Mat4>,
) -> WorldMemoKey {
    let mut key = [0; 26];
    for (slot, value) in key.iter_mut().zip(
        local_rotation
            .to_array()
            .into_iter()
            .chain(offset.to_array())
            .chain(local_scale.to_array()),
    ) {
        *slot = value.to_bits();
    }
    if let Some(parent) = parent {
        for (slot, value) in key[10..].iter_mut().zip(parent.to_cols_array()) {
            *slot = value.to_bits();
        }
    }
    key
}

fn append_memo_key(source_rotation: Quat, source_position_offset: Vec3A) -> AppendMemoKey {
    let mut key = [0; 7];
    for (slot, value) in key.iter_mut().zip(
        source_rotation
            .to_array()
            .into_iter()
            .chain(source_position_offset.to_array()),
    ) {
        *slot = value.to_bits();
    }
    key
}

impl RuntimeInstance {
    #[inline]
    fn evaluation_memo_enabled(&self) -> bool {
        #[cfg(test)]
        if self.evaluation_memo_disabled {
            return false;
        }
        self.evaluation_memo_active
    }

    fn solve_append_transform_memoized(
        &mut self,
        append_index: usize,
        input: AppendPrimitiveInput,
    ) -> AppendPrimitiveOutput {
        if !self.evaluation_memo_enabled() {
            return solve_append_transform(input);
        }
        let key = append_memo_key(input.source_rotation, input.source_position_offset);
        if let Some(entry) = &self.append_memo[append_index] {
            if entry.key == key {
                let output = entry.output;
                #[cfg(test)]
                {
                    self.append_memo_hit_count += 1;
                }
                return output;
            }
        }
        let output = solve_append_transform(input);
        self.append_memo[append_index] = Some(AppendMemoEntry { key, output });
        #[cfg(test)]
        {
            self.append_memo_miss_count += 1;
        }
        output
    }

    pub(super) fn update_world_matrices(&mut self) {
        self.update_world_matrices_from_eval_order_position(0);
    }

    pub(super) fn update_world_matrices_from_eval_order_position(&mut self, start_position: usize) {
        self.update_world_matrices_from_eval_order_position_for_phase(start_position, None);
    }

    pub(super) fn update_world_matrices_from_eval_order_position_for_phase(
        &mut self,
        start_position: usize,
        phase: Option<bool>,
    ) {
        let start_position =
            self.expand_update_start_for_append_dependencies(start_position, phase);
        match phase {
            None => {
                for bone in &self.model.eval_order()[start_position..] {
                    self.pose.reset_append_transform(*bone);
                }
                for position in start_position..self.model.eval_order().len() {
                    let bone = self.model.eval_order()[position];
                    self.update_append_transform_for_bone(bone);
                    self.update_world_matrix_for_bone(bone);
                }
            }
            Some(after_physics) => {
                let phase_bone_count = self.model.eval_order_for_phase(after_physics).len();
                for phase_index in 0..phase_bone_count {
                    let bone = self.model.eval_order_for_phase(after_physics)[phase_index];
                    if self.model.eval_order_position(bone) < start_position {
                        continue;
                    }
                    self.pose.reset_append_transform(bone);
                }
                for phase_index in 0..phase_bone_count {
                    let bone = self.model.eval_order_for_phase(after_physics)[phase_index];
                    if self.model.eval_order_position(bone) < start_position {
                        continue;
                    }
                    self.update_append_transform_for_bone(bone);
                    self.update_world_matrix_for_bone(bone);
                }
            }
        }
    }

    pub(super) fn update_world_matrices_using_current_append_from_eval_order_position(
        &mut self,
        start_position: usize,
    ) {
        self.update_world_matrices_using_current_append_from_eval_order_position_for_phase(
            start_position,
            None,
        );
    }

    pub(super) fn update_world_matrices_using_current_append_from_eval_order_position_for_phase(
        &mut self,
        start_position: usize,
        phase: Option<bool>,
    ) {
        match phase {
            None => {
                for position in start_position..self.model.eval_order().len() {
                    let bone = self.model.eval_order()[position];
                    self.update_world_matrix_for_bone(bone);
                }
            }
            Some(after_physics) => {
                let phase_bone_count = self.model.eval_order_for_phase(after_physics).len();
                for phase_index in 0..phase_bone_count {
                    let bone = self.model.eval_order_for_phase(after_physics)[phase_index];
                    if self.model.eval_order_position(bone) < start_position {
                        continue;
                    }
                    self.update_world_matrix_for_bone(bone);
                }
            }
        }
    }

    #[inline]
    pub(super) fn bone_matches_phase(&self, bone: crate::BoneIndex, phase: Option<bool>) -> bool {
        phase.is_none_or(|after_physics| self.model.transform_after_physics(bone) == after_physics)
    }

    pub(super) fn update_append_transform_for_bone(&mut self, bone: crate::BoneIndex) {
        self.update_append_transform_for_bone_except(bone, None);
    }

    pub(super) fn update_append_transform_for_bone_except(
        &mut self,
        bone: crate::BoneIndex,
        preserved: Option<crate::BoneIndex>,
    ) {
        if self.model.append_transform_index(bone).is_none() {
            return;
        }
        let mut visiting = std::mem::take(&mut self.append_visiting);
        visiting.clear();
        self.update_append_transform_for_bone_inner(bone, &mut visiting, preserved);
        self.append_visiting = visiting;
    }

    fn update_append_transform_for_bone_inner(
        &mut self,
        bone: crate::BoneIndex,
        visiting: &mut Vec<crate::BoneIndex>,
        preserved: Option<crate::BoneIndex>,
    ) {
        if preserved == Some(bone) || self.is_host_driven(bone) {
            return;
        }
        let Some(append_index) = self.model.append_transform_index(bone) else {
            return;
        };
        if visiting.contains(&bone) {
            return;
        }
        visiting.push(bone);
        let append = self.model.append_transform(append_index);
        let source_bone = append.source_bone;
        let ratio = append.ratio;
        let affect_rotation = append.affect_rotation;
        let affect_translation = append.affect_translation;
        let use_source_append = !self.is_host_driven(source_bone)
            && !append.local
            && self.model.append_transform_index(source_bone).is_some();
        if use_source_append {
            self.update_append_transform_for_bone_inner(source_bone, visiting, preserved);
        }
        let mut source_rotation = self.pose.local_rotation(source_bone);
        if use_source_append {
            // MMD inherits the source's local matrix rotation, which includes
            // both its own (possibly IK-updated) rotation and its rotation grant.
            source_rotation = crate::mmd_math::mmd_quaternion_multiply(
                self.pose.append_rotation(source_bone),
                source_rotation,
            );
        }
        let source_position_offset = if use_source_append {
            self.pose.append_position_offset(source_bone)
        } else {
            self.pose.local_position_offset(source_bone)
        };
        let append_output = self.solve_append_transform_memoized(
            append_index,
            AppendPrimitiveInput {
                source_position_offset,
                source_rotation,
                ratio,
                affect_rotation,
                affect_translation,
            },
        );
        self.pose.set_append_rotation(bone, append_output.rotation);
        self.pose
            .set_append_position_offset(bone, append_output.position_offset);
        visiting.pop();
    }

    pub(super) fn update_world_matrix_for_bone(&mut self, bone: crate::BoneIndex) {
        self.update_world_matrix_for_bone_with_rotation(bone, None);
    }
    pub(super) fn update_world_matrix_for_bone_with_rotation(
        &mut self,
        bone: crate::BoneIndex,
        rotation_matrix: Option<Mat4>,
    ) {
        if self.is_host_driven(bone) {
            let world = self.host_rig.as_ref().unwrap().reference_world[bone.as_usize()];
            self.transform_matrices[bone.as_usize()] =
                world * Mat4::from_translation((-self.model.rest_world_position(bone)).into());
            self.pose.set_world_matrix(bone, world);
            self.pose
                .set_skinning_matrix(bone, world * self.model.inverse_bind_matrix(bone));
            return;
        }
        #[cfg(test)]
        {
            self.world_matrix_bone_update_count += 1;
            match self.world_matrix_bone_update_category {
                WorldMatrixBoneUpdateCategory::LeadingBookend => {
                    self.world_matrix_bone_update_leading_bookend_count += 1;
                }
                WorldMatrixBoneUpdateCategory::PhaseLoop => {
                    self.world_matrix_bone_update_phase_loop_count += 1;
                }
                WorldMatrixBoneUpdateCategory::TrailingBookend => {
                    self.world_matrix_bone_update_trailing_bookend_count += 1;
                }
                WorldMatrixBoneUpdateCategory::IkLinkChange => {
                    self.world_matrix_bone_update_ik_link_change_count += 1;
                }
                WorldMatrixBoneUpdateCategory::Other => {
                    self.world_matrix_bone_update_other_count += 1;
                }
            }
        }
        let mut rotation_matrix = rotation_matrix;
        let mut local_rotation = self.pose.local_rotation(bone);
        let local_scale = self.pose.local_scale(bone);

        if let Some(append_index) = self.model.append_transform_index(bone) {
            let append = self.model.append_transform(append_index);
            if append.affect_rotation {
                rotation_matrix = None;
                local_rotation = crate::mmd_math::mmd_quaternion_multiply(
                    self.pose.append_rotation(bone),
                    local_rotation,
                );
            }
        }

        if let Some(axis) = self.model.fixed_axis_constraint(bone) {
            rotation_matrix = None;
            local_rotation = constrain_rotation_to_axis(local_rotation, axis);
        }

        let rest: glam::Vec3 = self.model.rest_world_position(bone).into();
        let mut offset = self.pose.local_position_offset(bone);
        if let Some(ai) = self.model.append_transform_index(bone) {
            if self.model.append_transform(ai).affect_translation {
                offset += self.pose.append_position_offset(bone);
            }
        }
        // An explicit IK link rotation matrix bypasses `local_rotation`, so only
        // the quaternion path is keyed.
        let memo_key = (rotation_matrix.is_none() && self.evaluation_memo_enabled()).then(|| {
            world_memo_key(
                local_rotation,
                offset,
                local_scale,
                self.model
                    .parent_index(bone)
                    .map(|parent| &self.transform_matrices[parent.as_usize()]),
            )
        });
        if let Some(key) = &memo_key {
            if let Some(entry) = self.world_memo[bone.as_usize()] {
                if entry.key == *key {
                    #[cfg(test)]
                    {
                        self.world_memo_hit_count += 1;
                    }
                    self.transform_matrices[bone.as_usize()] = entry.skin;
                    self.pose.set_world_matrix(bone, entry.world);
                    self.pose.set_skinning_matrix(bone, entry.skinning);
                    return;
                }
            }
        }
        let local_delta = Mat4::from_translation(rest)
            * (Mat4::from_translation(offset.into())
                * ((rotation_matrix
                    .unwrap_or_else(|| crate::mmd_math::mmd_rotation_matrix(local_rotation))
                    * Mat4::from_scale(local_scale.into()))
                    * Mat4::from_translation(-rest)));
        let skin = self.model.parent_index(bone).map_or(local_delta, |parent| {
            self.transform_matrices[parent.as_usize()] * local_delta
        });
        let world = skin * Mat4::from_translation(rest);
        self.transform_matrices[bone.as_usize()] = skin;
        self.pose.set_world_matrix(bone, world);
        let skinning = world * self.model.inverse_bind_matrix(bone);
        self.pose.set_skinning_matrix(bone, skinning);
        if let Some(key) = memo_key {
            self.world_memo[bone.as_usize()] = Some(WorldMemoEntry {
                key,
                skin,
                world,
                skinning,
            });
            #[cfg(test)]
            {
                self.world_memo_miss_count += 1;
            }
        }
    }

    pub(super) fn expand_update_start_for_append_dependencies(
        &self,
        start_position: usize,
        phase: Option<bool>,
    ) -> usize {
        let mut start = start_position;
        loop {
            let mut changed = false;
            for append in self.model.append_transforms() {
                if !self.bone_matches_phase(append.target_bone, phase) {
                    continue;
                }
                let source_position = self.model.eval_order_position(append.source_bone);
                let target_position = self.model.eval_order_position(append.target_bone);
                if source_position >= start && target_position < start {
                    start = target_position;
                    changed = true;
                }
            }
            if !changed {
                return start;
            }
        }
    }

    #[inline]
    pub fn world_matrices(&self) -> &[Mat4] {
        self.pose.world_matrices()
    }

    #[cfg(test)]
    pub(super) fn set_world_matrix_bone_update_category(
        &mut self,
        category: WorldMatrixBoneUpdateCategory,
    ) {
        self.world_matrix_bone_update_category = category;
    }

    #[cfg(test)]
    pub(super) fn reset_world_matrix_bone_update_count(&mut self) {
        self.world_matrix_bone_update_count = 0;
        self.world_matrix_bone_update_leading_bookend_count = 0;
        self.world_matrix_bone_update_phase_loop_count = 0;
        self.world_matrix_bone_update_trailing_bookend_count = 0;
        self.world_matrix_bone_update_ik_link_change_count = 0;
        self.world_matrix_bone_update_other_count = 0;
        self.world_matrix_bone_update_category = WorldMatrixBoneUpdateCategory::Other;
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_count(&self) -> usize {
        self.world_matrix_bone_update_count
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_leading_bookend_count(&self) -> usize {
        self.world_matrix_bone_update_leading_bookend_count
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_phase_loop_count(&self) -> usize {
        self.world_matrix_bone_update_phase_loop_count
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_trailing_bookend_count(&self) -> usize {
        self.world_matrix_bone_update_trailing_bookend_count
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_ik_link_change_count(&self) -> usize {
        self.world_matrix_bone_update_ik_link_change_count
    }

    #[cfg(test)]
    pub(super) fn world_matrix_bone_update_other_count(&self) -> usize {
        self.world_matrix_bone_update_other_count
    }

    #[cfg(test)]
    pub(super) fn evaluation_memo_counts(&self) -> EvaluationMemoCounts {
        EvaluationMemoCounts {
            world_hits: self.world_memo_hit_count,
            world_misses: self.world_memo_miss_count,
            append_hits: self.append_memo_hit_count,
            append_misses: self.append_memo_miss_count,
        }
    }

    #[inline]
    pub fn skinning_matrices(&self) -> &[Mat4] {
        self.pose.skinning_matrices()
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct EvaluationMemoCounts {
    pub world_hits: usize,
    pub world_misses: usize,
    pub append_hits: usize,
    pub append_misses: usize,
}
