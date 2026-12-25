use super::{WasmMmdClip, WasmMmdRuntimeInstance, morph_overrides::ik_options};
use glam::{Quat, Vec3A};
use mmd_anim_runtime::{ArmIk, ArmTarget, BoneDelta, BoneIndex, WristMode};
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub(super) struct LayerScratch {
    deltas: Vec<BoneDelta>,
    arms: Vec<ArmIk>,
}

impl LayerScratch {
    fn decode(
        &mut self,
        bones: &[u32],
        values: &[f32],
        arms: &[u32],
        targets: &[f32],
    ) -> Result<(), JsValue> {
        if bones.len().checked_mul(7) != Some(values.len()) {
            return Err(JsValue::from_str(
                "boneValues must have 7 floats per bone index",
            ));
        }
        if !arms.len().is_multiple_of(4) || targets.len() != arms.len() / 4 * 7 {
            return Err(JsValue::from_str(
                "each arm requires 4 indices/flags and 7 floats",
            ));
        }
        self.deltas.clear();
        self.arms.clear();
        self.deltas.extend(
            bones
                .iter()
                .zip(values.chunks_exact(7))
                .map(|(&bone, v)| BoneDelta {
                    bone: BoneIndex(bone),
                    translation: Vec3A::from_slice(v),
                    local_rotation: Quat::from_slice(&v[3..]),
                }),
        );
        for (ids, v) in arms.chunks_exact(4).zip(targets.chunks_exact(7)) {
            let flags = ids[3];
            if flags & !7 != 0 {
                return Err(JsValue::from_str("unknown arm flags"));
            }
            let point = Vec3A::from_slice(v);
            self.arms.push(ArmIk {
                upper_arm: BoneIndex(ids[0]),
                elbow: BoneIndex(ids[1]),
                wrist: BoneIndex(ids[2]),
                target: if flags & 1 == 0 {
                    ArmTarget::Position(point)
                } else {
                    ArmTarget::Offset(point)
                },
                elbow_hint: (flags & 2 != 0).then(|| Vec3A::from_slice(&v[3..])),
                wrist_mode: if flags & 4 == 0 {
                    WristMode::PreserveModelRotation
                } else {
                    WristMode::FollowArm
                },
                weight: v[6],
            });
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl WasmMmdRuntimeInstance {
    /// One evaluation only. Bone values: parent xyz, local quaternion xyzw.
    /// Arm indices: upper, elbow, wrist, flags (1 offset, 2 hint, 4 follow).
    /// Arm values: model-space target xyz, hint xyz, weight.
    #[wasm_bindgen(js_name=evaluateClipFrameWithPoseLayer)]
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_clip_frame_with_pose_layer(
        &mut self,
        clip: &WasmMmdClip,
        frame: f32,
        bone_indices: &[u32],
        bone_values: &[f32],
        arm_indices: &[u32],
        arm_values: &[f32],
        morph_indices: &[u32],
        morph_weights: &[f32],
        ik_tolerance: Option<f32>,
        ik_max_iterations_cap: u32,
        ik_enabled: bool,
    ) -> Result<(), JsValue> {
        self.evaluate_layer(
            Some(clip),
            frame,
            bone_indices,
            bone_values,
            arm_indices,
            arm_values,
            morph_indices,
            morph_weights,
            ik_tolerance,
            ik_max_iterations_cap,
            ik_enabled,
        )
    }
    /// One evaluation only. Bone values: parent xyz, local quaternion xyzw.
    /// Arm indices: upper, elbow, wrist, flags (1 offset, 2 hint, 4 follow).
    /// Arm values: model-space target xyz, hint xyz, weight.
    #[wasm_bindgen(js_name=evaluateRestPoseWithPoseLayer)]
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_rest_pose_with_pose_layer(
        &mut self,
        bone_indices: &[u32],
        bone_values: &[f32],
        arm_indices: &[u32],
        arm_values: &[f32],
        morph_indices: &[u32],
        morph_weights: &[f32],
        ik_tolerance: Option<f32>,
        ik_max_iterations_cap: u32,
        ik_enabled: bool,
    ) -> Result<(), JsValue> {
        self.evaluate_layer(
            None,
            0.0,
            bone_indices,
            bone_values,
            arm_indices,
            arm_values,
            morph_indices,
            morph_weights,
            ik_tolerance,
            ik_max_iterations_cap,
            ik_enabled,
        )
    }
}

impl WasmMmdRuntimeInstance {
    #[allow(clippy::too_many_arguments)]
    fn evaluate_layer(
        &mut self,
        clip: Option<&WasmMmdClip>,
        frame: f32,
        bone_indices: &[u32],
        bone_values: &[f32],
        arm_indices: &[u32],
        arm_values: &[f32],
        morph_indices: &[u32],
        morph_weights: &[f32],
        ik_tolerance: Option<f32>,
        ik_max_iterations_cap: u32,
        ik_enabled: bool,
    ) -> Result<(), JsValue> {
        let options = ik_options(ik_tolerance, ik_max_iterations_cap)?;
        self.layer
            .decode(bone_indices, bone_values, arm_indices, arm_values)?;
        self.runtime
            .evaluate_with_arm_ik(
                clip.map(|c| &c.clip),
                frame,
                &self.layer.deltas,
                morph_indices,
                morph_weights,
                &self.layer.arms,
                options,
                ik_enabled,
            )
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.refresh_caches();
        Ok(())
    }
}
