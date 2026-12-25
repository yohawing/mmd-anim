use BoneIndex as B;
use glam::{Mat4, Quat, Vec3A};
use mmd_anim_runtime::*;

fn fixture() -> RuntimeInstance {
    let mut bones = vec![BoneInit::new(None, Vec3A::Y)];
    for (i, x) in [0., 0.4, 0.6, 0.25, 0.75].into_iter().enumerate() {
        bones.push(BoneInit::new(Some(B(i as u32)), Vec3A::X * x));
    }
    bones.extend([
        BoneInit::new(None, Vec3A::ZERO),
        BoneInit::new(Some(B(6)), -Vec3A::Y),
        BoneInit::new(None, Vec3A::Z),
    ]);
    RuntimeInstance::new(
        ModelArena::new_with_ik(
            bones,
            vec![IkSolverInit {
                ik_bone: B(8),
                target_bone: B(7),
                links: vec![IkLinkInit::new(B(6))],
                iteration_count: 8,
                limit_angle: 0.5,
            }],
        )
        .unwrap()
        .into(),
    )
}
fn arm() -> ArmIk {
    ArmIk {
        upper_arm: B(1),
        elbow: B(3),
        wrist: B(5),
        weight: 1.,
        elbow_hint: None,
        target: ArmTarget::Position(Vec3A::new(1., 1.5, 0.5)),
        wrist_mode: WristMode::PreserveModelRotation,
    }
}
fn edits() -> [BoneDelta; 4] {
    [
        (0, Quat::from_rotation_z(0.3)),
        (2, Quat::from_rotation_x(0.5)),
        (3, Quat::from_rotation_y(0.8)),
        (4, Quat::from_rotation_x(-0.2)),
    ]
    .map(|(bone, local_rotation)| BoneDelta {
        bone: B(bone),
        translation: Vec3A::ZERO,
        local_rotation,
    })
}
fn run(r: &mut RuntimeInstance, arms: &[ArmIk]) {
    r.evaluate_with_arm_ik(None, 0., &edits(), &[], &[], arms, Default::default(), true)
        .unwrap();
}
fn pos(r: &RuntimeInstance, i: usize) -> Vec3A {
    r.world_matrices()[i].w_axis.truncate().into()
}
fn rotation(m: Mat4) -> Quat {
    Quat::from_mat4(&m)
}
#[test]
fn offset_uses_corrected_pose_and_preserves_twist() {
    let mut r = fixture();
    run(&mut r, &[]);
    let original = r.world_matrices().to_vec();
    let start = pos(&r, 5);
    let mut a = arm();
    a.weight = 0.;
    run(&mut r, &[a]);
    assert_eq!(r.world_matrices(), original);
    let delta = Vec3A::new(-0.5, 0.2, 0.3);
    a.target = ArmTarget::Offset(delta);
    for weight in [0.5, 1.] {
        a.weight = weight;
        run(&mut r, &[a]);
        assert!(
            rotation(original[5])
                .dot(rotation(r.world_matrices()[5]))
                .abs()
                > 0.999999
        );
        for d in &edits()[1..] {
            if d.bone != B(3) {
                assert_eq!(
                    r.pose().local_rotation(d.bone),
                    d.local_rotation.normalize()
                );
            }
        }
    }
    assert!(pos(&r, 5).distance(start + delta) < 1e-5);
    a.wrist_mode = WristMode::FollowArm;
    run(&mut r, &[a]);
    assert_eq!(r.pose().local_rotation(B(5)), Quat::IDENTITY);
    assert!(
        rotation(original[5])
            .dot(rotation(r.world_matrices()[5]))
            .abs()
            < 0.999
    );
    assert!(pos(&r, 5).distance(start + delta) < 1e-5);
}
#[test]
fn elbow_is_continuous_through_extension() {
    let mut r = fixture();
    let mut a = arm();
    let mut prev = None::<Vec3A>;
    for i in 0..=150 {
        let x = 1. + i as f32 * 0.01;
        a.target = ArmTarget::Position(Vec3A::Y + Vec3A::X * x);
        run(&mut r, &[a]);
        assert!(pos(&r, 5).distance(Vec3A::Y + Vec3A::X * x.min(2.)) < 1e-5);
        let e = pos(&r, 3);
        if let Some(p) = prev {
            assert!(e.distance(p) < 0.11);
        }
        prev = Some(e);
    }
}
#[test]
fn pole_controls_bend_and_bad_chain_is_atomic() {
    let mut r = fixture();
    let mut a = arm();
    a.target = ArmTarget::Position(Vec3A::Y + Vec3A::X);
    for sign in [-1., 1.] {
        a.elbow_hint = Some(Vec3A::Y + Vec3A::Z * sign);
        run(&mut r, &[a]);
        assert!(pos(&r, 3).z * sign > 0.86);
    }
    let before = r.world_matrices().to_vec();
    for bad in [
        ArmIk { elbow: B(5), ..a },
        ArmIk { wrist: B(99), ..a },
        ArmIk {
            weight: f32::NAN,
            ..a
        },
    ] {
        assert_eq!(
            r.evaluate_with_arm_ik(None, 0., &[], &[], &[], &[a, bad], Default::default(), true),
            Err(PoseLayerError::InvalidArm(1))
        );
        assert_eq!(r.world_matrices(), before);
    }
}

#[test]
fn straight_arm_can_fold_to_shoulder_and_reverse() {
    let mut r = fixture();
    for x in [0., -1., -3.] {
        let a = ArmIk {
            target: ArmTarget::Position(Vec3A::Y + x * Vec3A::X),
            ..arm()
        };
        r.evaluate_with_arm_ik(None, 0., &[], &[], &[], &[a], Default::default(), false)
            .unwrap();
        assert!(pos(&r, 5).distance(Vec3A::Y + x.max(-2.) * Vec3A::X) < 1e-5);
        assert!(r.world_matrices().iter().all(|m| m.is_finite()));
    }
}

#[test]
fn arm_does_not_change_mmd_leg_solver() {
    let mut r = fixture();
    r.evaluate_with_pose_layer(None, 0., &edits(), &[], &[], Default::default(), true)
        .unwrap();
    let leg = r.world_matrices()[6..].to_vec();
    assert!(pos(&r, 7).z > 0.99);
    run(&mut r, &[arm()]);
    assert_eq!(&r.world_matrices()[6..], leg);
}

#[test]
fn constrained_parent_matches_world_evaluation() {
    let mut r = RuntimeInstance::new(
        ModelArena::new(vec![
            BoneInit::new(None, Vec3A::ZERO).with_fixed_axis(Vec3A::X),
            BoneInit::new(Some(B(0)), Vec3A::X),
            BoneInit::new(Some(B(1)), Vec3A::X).with_fixed_axis(Vec3A::Z),
            BoneInit::new(Some(B(2)), Vec3A::X),
            BoneInit::new(Some(B(3)), Vec3A::X),
            BoneInit::new(Some(B(4)), Vec3A::X),
        ])
        .unwrap()
        .into(),
    );
    run(&mut r, &[arm()]);
    assert!(pos(&r, 5).distance(Vec3A::new(1., 1.5, 0.5)) < 1e-5);
    let bad = ArmIk {
        elbow: B(2),
        ..arm()
    };
    assert_eq!(
        r.evaluate_with_arm_ik(None, 0., &[], &[], &[], &[bad], Default::default(), true),
        Err(PoseLayerError::InvalidArm(0))
    );
}

#[test]
fn nearly_opposite_oblique_target() {
    let direction = Vec3A::new(1., 2.3, 3.1).normalize();
    let mut r = RuntimeInstance::new(
        ModelArena::new(vec![
            BoneInit::new(None, Vec3A::ZERO),
            BoneInit::new(Some(B(0)), direction),
            BoneInit::new(Some(B(1)), direction),
        ])
        .unwrap()
        .into(),
    );
    let target = Vec3A::new(-1., -2.3, -3.099999).normalize();
    let a = ArmIk {
        upper_arm: B(0),
        elbow: B(1),
        wrist: B(2),
        target: ArmTarget::Position(target * 3.),
        ..arm()
    };
    r.evaluate_with_arm_ik(None, 0., &[], &[], &[], &[a], Default::default(), true)
        .unwrap();
    assert!(pos(&r, 2).distance(target * 2.) < 1e-5);
}

#[test]
fn straight_arm_bend_stays_on_one_side_across_zero_yaw() {
    let mut r = fixture();
    let a = ArmIk {
        target: ArmTarget::Position(Vec3A::Y + Vec3A::X),
        ..arm()
    };
    let mut previous = None::<Vec3A>;
    for yaw in [-0.001, 0.0, 0.001] {
        let delta = BoneDelta {
            bone: B(1),
            translation: Vec3A::ZERO,
            local_rotation: Quat::from_rotation_y(yaw),
        };
        r.evaluate_with_arm_ik(None, 0., &[delta], &[], &[], &[a], Default::default(), true)
            .unwrap();
        let elbow = pos(&r, 3);
        if let Some(last) = previous {
            assert!(elbow.distance(last) < 0.01);
        }
        previous = Some(elbow);
    }
}

#[test]
fn rotating_intermediate_bone_keeps_straight_arm_bend_continuous() {
    let mut r = RuntimeInstance::new(
        ModelArena::new(vec![
            BoneInit::new(None, Vec3A::ZERO),
            BoneInit::new(Some(B(0)), Vec3A::ZERO),
            BoneInit::new(Some(B(1)), Vec3A::Y),
            BoneInit::new(Some(B(2)), Vec3A::Y),
        ])
        .unwrap()
        .into(),
    );
    let a = ArmIk {
        upper_arm: B(0),
        elbow: B(2),
        wrist: B(3),
        target: ArmTarget::Position(Vec3A::Y),
        ..arm()
    };
    let mut previous = None::<Vec3A>;
    for angle in [0.8999_f32.acos(), 0.9001_f32.acos()] {
        let delta = BoneDelta {
            bone: B(1),
            translation: Vec3A::ZERO,
            local_rotation: Quat::from_rotation_x(angle),
        };
        r.evaluate_with_arm_ik(None, 0., &[delta], &[], &[], &[a], Default::default(), true)
            .unwrap();
        let elbow = pos(&r, 2);
        if let Some(last) = previous {
            assert!(elbow.distance(last) < 0.01);
        }
        previous = Some(elbow);
    }
}

#[test]
fn distant_finite_targets_preserve_direction_when_clamped() {
    let mut r = fixture();
    for target in [
        ArmTarget::Position(Vec3A::Y * 1e20),
        ArmTarget::Offset(Vec3A::Y * 1e20),
    ] {
        r.evaluate_with_arm_ik(
            None,
            0.,
            &[],
            &[],
            &[],
            &[ArmIk { target, ..arm() }],
            Default::default(),
            true,
        )
        .unwrap();
        assert!(pos(&r, 5).distance(Vec3A::Y * 3.) < 1e-5);
    }
}
