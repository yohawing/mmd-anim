#[path = "../src/test_alloc.rs"]
mod test_alloc;
use glam::{Quat, Vec3A};
use mmd_anim_runtime::*;
use std::sync::Arc;

fn fixture() -> RuntimeInstance {
    let morphs = build_morph_init_from_offsets(
        2,
        vec![(
            MorphIndex(1),
            BoneMorphOffset {
                target_bone: BoneIndex(0),
                position_offset: Vec3A::Y,
                rotation_offset: Quat::IDENTITY,
            },
        )],
        vec![(
            MorphIndex(0),
            GroupMorphOffset {
                child_morph: MorphIndex(1),
                ratio: 0.5,
            },
        )],
    )
    .unwrap();
    RuntimeInstance::new(Arc::new(
        ModelArena::new_with_morphs(
            vec![
                BoneInit::new(None, Vec3A::ZERO),
                BoneInit::new(None, Vec3A::ZERO),
            ],
            vec![],
            vec![AppendTransformInit::new(BoneIndex(1), BoneIndex(0), 2.0).with_translation()],
            morphs,
        )
        .unwrap(),
    ))
}

fn clip() -> AnimationClip {
    AnimationClip::new_with_morphs(
        vec![],
        vec![MorphAnimationBinding {
            morph: MorphIndex(0),
            track: MorphTrack::from_keyframes(vec![MorphKeyframe::new(0, 0.8)]),
        }],
    )
}

#[test]
fn override_precedes_group_bone_and_append_and_release_restores_clip() {
    let mut runtime = fixture();
    let clip = clip();
    for _ in 0..3 {
        runtime
            .evaluate_with_morph_overrides(
                Some(&clip),
                0.0,
                &[0, 0, 1],
                &[1.0, 0.5, 0.25],
                IkSolveOptions::default(),
                true,
            )
            .unwrap();
        assert_eq!(runtime.morph_weights(), &[0.5, 0.5]);
        assert_eq!(runtime.world_matrices()[0].w_axis.y, 0.5);
        assert_eq!(runtime.world_matrices()[1].w_axis.y, 1.0);
    }
    runtime
        .evaluate_with_morph_overrides(
            Some(&clip),
            0.0,
            &[0],
            &[0.0],
            IkSolveOptions::default(),
            true,
        )
        .unwrap();
    assert_eq!(runtime.world_matrices()[1].w_axis.y, 0.0);
    runtime.evaluate_clip_frame(&clip, 0.0);
    assert!((runtime.world_matrices()[1].w_axis.y - 0.8).abs() < 1e-6);
    for _ in 0..3 {
        runtime
            .evaluate_with_morph_overrides(
                None,
                0.0,
                &[1],
                &[-0.5],
                IkSolveOptions::default(),
                true,
            )
            .unwrap();
        assert_eq!(runtime.world_matrices()[1].w_axis.y, -1.0);
    }
    runtime.evaluate_rest_pose();
    assert_eq!(runtime.world_matrices()[1].w_axis.y, 0.0);
}

#[test]
fn invalid_overrides_preserve_previous_pose_and_output() {
    let mut runtime = fixture();
    runtime.evaluate_clip_frame(&clip(), 0.0);
    let before = runtime.world_matrices().to_vec();
    let weights = runtime.morph_weights().to_vec();
    for (indices, values) in [
        (&[0][..], &[][..]),
        (&[0, 2][..], &[0.0, 1.0][..]),
        (&[0][..], &[f32::NAN][..]),
        (&[0][..], &[f32::INFINITY][..]),
    ] {
        assert!(
            runtime
                .evaluate_with_morph_overrides(
                    None,
                    0.0,
                    indices,
                    values,
                    IkSolveOptions::default(),
                    true
                )
                .is_err()
        );
        assert_eq!(runtime.world_matrices(), before);
        assert_eq!(runtime.morph_weights(), weights);
    }
}

#[test]
fn bone_morph_moves_ik_goal_before_solving() {
    let morphs = build_morph_init_from_offsets(
        1,
        vec![(
            MorphIndex(0),
            BoneMorphOffset {
                target_bone: BoneIndex(2),
                position_offset: Vec3A::new(-1.0, 1.0, 0.0),
                rotation_offset: Quat::IDENTITY,
            },
        )],
        vec![],
    )
    .unwrap();
    let mut runtime = RuntimeInstance::new(Arc::new(
        ModelArena::new_with_morphs(
            vec![
                BoneInit::new(None, Vec3A::ZERO),
                BoneInit::new(Some(BoneIndex(0)), Vec3A::X),
                BoneInit::new(None, Vec3A::X),
            ],
            vec![IkSolverInit::new(
                BoneIndex(2),
                BoneIndex(1),
                vec![IkLinkInit::new(BoneIndex(0))],
            )],
            vec![],
            morphs,
        )
        .unwrap(),
    ));
    runtime
        .evaluate_with_morph_overrides(None, 0.0, &[0], &[1.0], IkSolveOptions::default(), true)
        .unwrap();
    assert!((runtime.world_matrices()[1].w_axis.truncate() - glam::Vec3::Y).length() < 0.02);
    runtime
        .evaluate_with_morph_overrides(None, 0.0, &[0], &[1.0], IkSolveOptions::default(), false)
        .unwrap();
    assert_eq!(runtime.world_matrices()[1].w_axis.truncate(), glam::Vec3::X);
}

#[test]
fn pose_layer_is_transient_ordered_and_atomic() {
    let mut r = fixture();
    let c = clip();
    let opts = IkSolveOptions::default();
    r.evaluate_with_morph_overrides(Some(&c), 0., &[], &[], opts, true)
        .unwrap();
    let bits = |r: &RuntimeInstance| {
        r.world_matrices()
            .iter()
            .map(|m| m.to_cols_array().map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let original = bits(&r);
    let x = BoneDelta {
        bone: BoneIndex(0),
        translation: Vec3A::X,
        local_rotation: Quat::from_rotation_x(0.6),
    };
    let y = BoneDelta {
        local_rotation: Quat::from_rotation_y(0.7),
        ..x
    };
    for _ in 0..3 {
        r.evaluate_with_pose_layer(Some(&c), 0., &[x, y], &[0], &[0.5], opts, true)
            .unwrap();
        assert_eq!(
            r.world_matrices()[0].w_axis.truncate(),
            glam::Vec3::new(2., 0.25, 0.)
        );
        assert!(
            r.pose()
                .local_rotation(x.bone)
                .abs_diff_eq(x.local_rotation * y.local_rotation, 1e-6)
        );
    }
    let before = bits(&r);
    for bad in [
        BoneDelta {
            bone: BoneIndex(2),
            ..x
        },
        BoneDelta {
            translation: Vec3A::NAN,
            ..x
        },
        BoneDelta {
            local_rotation: Quat::NAN,
            ..x
        },
    ] {
        assert_eq!(
            r.evaluate_with_pose_layer(None, 1., &[x, bad], &[], &[], opts, true),
            Err(PoseLayerError::InvalidDelta(1))
        );
        assert_eq!(bits(&r), before);
    }
    r.evaluate_with_pose_layer(Some(&c), 0., &[], &[], &[], opts, true)
        .unwrap();
    assert_eq!(bits(&r), original);
}

#[test]
fn pose_layer_drives_knee_and_append() {
    let model = ModelArena::new_full(
        vec![
            BoneInit::new(None, Vec3A::ZERO),
            BoneInit::new(Some(BoneIndex(0)), -Vec3A::Y),
            BoneInit::new(None, -Vec3A::Y),
            BoneInit::new(None, Vec3A::ZERO),
            BoneInit::new(None, Vec3A::ZERO),
        ],
        vec![IkSolverInit {
            ik_bone: BoneIndex(2),
            target_bone: BoneIndex(1),
            links: vec![IkLinkInit::new(BoneIndex(0))],
            iteration_count: 8,
            limit_angle: 0.5,
        }],
        vec![AppendTransformInit::new(BoneIndex(4), BoneIndex(3), 1.).with_rotation()],
    )
    .unwrap();
    let mut r = RuntimeInstance::new(Arc::new(model));
    let rot = Quat::from_rotation_x(0.5);
    let ds = [
        BoneDelta {
            bone: BoneIndex(2),
            translation: Vec3A::Y + Vec3A::Z,
            local_rotation: Quat::IDENTITY,
        },
        BoneDelta {
            bone: BoneIndex(3),
            translation: Vec3A::ZERO,
            local_rotation: rot,
        },
    ];
    r.evaluate_with_pose_layer(None, 0., &ds, &[], &[], Default::default(), true)
        .unwrap();
    assert_eq!(
        test_alloc::count_test_allocations(|| {
            for _ in 0..32 {
                r.evaluate_with_pose_layer(None, 0., &ds, &[], &[], Default::default(), true)
                    .unwrap();
            }
        }),
        0
    );
    assert!(r.world_matrices()[1].w_axis.z > 0.99);
    assert!(r.world_matrices()[4].abs_diff_eq(glam::Mat4::from_quat(rot), 1e-5));
}
