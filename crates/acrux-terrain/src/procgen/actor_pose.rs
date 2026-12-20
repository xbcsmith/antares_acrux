// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure procedural bone pose solver for articulated procedural actors.
//!
//! Evaluates local-space [`BonePoseDelta`] transforms across all four
//! [`BodyPlan`] archetypes (`Biped`, `MultiLegged`, `Serpentine`, and
//! `Amorphous`) and all ten [`AnimationAction`] variants without Bevy ECS
//! dependencies so clients, previews, and headless tests share identical motion.

use acrux_domain::models::AnimationAction;
use acrux_domain::procedural::{
    AmorphousSpec, BipedSpec, BodyPlan, MultiLeggedSpec, QuadrupedGait, SerpentineLocomotion,
    SerpentineSpec,
};
use bevy_math::{Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Additive local-space skeletal pose offset for one bone node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BonePoseDelta {
    /// Local-space translation offset in meters added to rest translation.
    pub translation_offset: Vec3,
    /// Unit quaternion rotation delta multiplied onto rest rotation.
    pub rotation_offset: Quat,
    /// Local-space multiplicative scale applied per axis.
    pub scale_multiplier: Vec3,
}

impl Default for BonePoseDelta {
    fn default() -> Self {
        Self {
            translation_offset: Vec3::ZERO,
            rotation_offset: Quat::IDENTITY,
            scale_multiplier: Vec3::ONE,
        }
    }
}

impl BonePoseDelta {
    /// Creates a pose delta with only a local rotation offset.
    #[must_use]
    pub fn from_rotation(rotation: Quat) -> Self {
        Self {
            rotation_offset: safe_norm_quat(rotation),
            ..Self::default()
        }
    }
}

/// Evaluates local-space procedural bone pose deltas for `plan`, `action`,
/// normalized cycle/progress `phase`, and locomotion `speed_ratio`.
///
/// Cyclic actions (`Idle`, `Walk`, `Run`, `CombatIdle`) wrap `phase` smoothly
/// modulo `1.0`. One-shot actions (`Interact`, `AttackMelee`, `AttackRanged`,
/// `Cast`, `Hit`, `Die`) clamp `phase` to `0.0..=1.0`, so `Die` holds a flat
/// grounded collapse at `phase = 1.0`.
///
/// Every returned quaternion is finite and normalized, and every translation
/// and scale component is finite.
///
/// # Examples
///
/// ```
/// use acrux_domain::models::AnimationAction;
/// use acrux_domain::procedural::{BipedSpec, BodyPlan};
/// use acrux_terrain::procgen::evaluate_actor_pose;
///
/// let plan = BodyPlan::Biped(BipedSpec::default());
/// let pose = evaluate_actor_pose(&plan, AnimationAction::Walk, 0.25, 1.0);
/// let thigh_l = pose.get("thigh_l").copied().unwrap_or_default();
/// let thigh_r = pose.get("thigh_r").copied().unwrap_or_default();
/// assert!(thigh_l.rotation_offset.x * thigh_r.rotation_offset.x < 0.0);
/// ```
#[must_use]
pub fn evaluate_actor_pose(
    plan: &BodyPlan,
    action: AnimationAction,
    phase: f32,
    speed_ratio: f32,
) -> BTreeMap<String, BonePoseDelta> {
    let clean_phase = if phase.is_finite() { phase } else { 0.0 };
    let speed = if speed_ratio.is_finite() {
        speed_ratio.clamp(0.0, 2.5)
    } else {
        1.0
    };
    let mut out = BTreeMap::new();
    match plan {
        BodyPlan::Biped(b) => eval_biped(&mut out, b, action, clean_phase, speed),
        BodyPlan::MultiLegged(q) => eval_multi_legged(&mut out, q, action, clean_phase, speed),
        BodyPlan::Serpentine(s) => eval_serpentine(&mut out, s, action, clean_phase, speed),
        BodyPlan::Amorphous(a) => eval_amorphous(&mut out, a, action, clean_phase, speed),
    }
    out
}

fn safe_norm_quat(q: Quat) -> Quat {
    if q.is_finite() && q.length_squared() > 1e-10 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn rot_euler(rx: f32, ry: f32, rz: f32) -> Quat {
    safe_norm_quat(
        Quat::from_rotation_y(ry) * Quat::from_rotation_x(rx) * Quat::from_rotation_z(rz),
    )
}

fn smooth01(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

fn cycle_rad(phase: f32) -> f32 {
    phase.rem_euclid(1.0) * TAU
}

fn set_rot(map: &mut BTreeMap<String, BonePoseDelta>, bone: &str, rx: f32, ry: f32, rz: f32) {
    map.insert(
        bone.to_string(),
        BonePoseDelta::from_rotation(rot_euler(rx, ry, rz)),
    );
}

fn set_tr(
    map: &mut BTreeMap<String, BonePoseDelta>,
    bone: &str,
    translation_offset: Vec3,
    rx: f32,
    ry: f32,
    rz: f32,
) {
    map.insert(
        bone.to_string(),
        BonePoseDelta {
            translation_offset,
            rotation_offset: rot_euler(rx, ry, rz),
            scale_multiplier: Vec3::ONE,
        },
    );
}

fn eval_biped(
    out: &mut BTreeMap<String, BonePoseDelta>,
    b: &BipedSpec,
    action: AnimationAction,
    phase: f32,
    speed: f32,
) {
    let w = cycle_rad(phase);
    let p = phase.clamp(0.0, 1.0);
    let leg_h = b.height_m * b.leg_ratio;
    let has_tail = b.tail_length_ratio > 0.01;

    match action {
        AnimationAction::Idle => {
            let breath = w.sin();
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, breath * 0.006 * b.height_m, 0.0),
                0.0,
                0.0,
                0.0,
            );
            out.insert(
                "chest".to_string(),
                BonePoseDelta {
                    translation_offset: Vec3::ZERO,
                    rotation_offset: rot_euler(breath * 0.025, 0.0, 0.0),
                    scale_multiplier: Vec3::new(
                        1.0 + breath * 0.015,
                        1.0 + breath * 0.012,
                        1.0 + breath * 0.022,
                    ),
                },
            );
            set_rot(out, "head", -breath * 0.02, (w * 0.5).sin() * 0.03, 0.0);
            set_rot(out, "upper_arm_l", breath * 0.02, 0.0, 0.04 + breath * 0.02);
            set_rot(
                out,
                "upper_arm_r",
                -breath * 0.02,
                0.0,
                -0.04 - breath * 0.02,
            );
            if has_tail {
                eval_tail_wave(out, w, 0.09);
            }
        }
        AnimationAction::Walk | AnimationAction::Run => {
            let is_run = matches!(action, AnimationAction::Run);
            let s_amp = if is_run { 0.88 } else { 0.48 } * (0.45 + 0.55 * speed.min(1.5));
            let arm_amp = if is_run { 0.95 } else { 0.44 } * (0.45 + 0.55 * speed.min(1.5));
            let swing = w.sin();
            let bob = (w * 2.0).sin().abs() * if is_run { 0.055 } else { 0.024 } * b.height_m;
            let lean = if is_run { 0.24 } else { 0.05 };
            let twist = swing * if is_run { 0.20 } else { 0.11 };

            set_tr(
                out,
                "hips",
                Vec3::new(0.0, bob, 0.0),
                lean * 0.35,
                -twist,
                swing * 0.04,
            );
            set_rot(out, "spine", lean * 0.35, twist * 0.55, 0.0);
            set_rot(out, "chest", lean * 0.30, twist * 0.85, -swing * 0.03);
            set_rot(out, "head", -lean * 0.55, -twist * 0.45, 0.0);

            // Contralateral legs: positive sin swings left leg forward (-X rot), right leg back (+X rot).
            let thigh_l_rx = -s_amp * swing;
            let thigh_r_rx = s_amp * swing;
            let knee_l = (w + 0.6).cos().max(0.0) * if is_run { 1.05 } else { 0.52 };
            let knee_r = (-w.cos() * 0.5 + 0.5).powi(2) * if is_run { 1.05 } else { 0.52 };

            set_rot(out, "thigh_l", thigh_l_rx, 0.0, 0.0);
            set_rot(out, "shin_l", knee_l, 0.0, 0.0);
            set_rot(out, "foot_l", -thigh_l_rx * 0.35 - knee_l * 0.35, 0.0, 0.0);

            set_rot(out, "thigh_r", thigh_r_rx, 0.0, 0.0);
            set_rot(out, "shin_r", knee_r, 0.0, 0.0);
            set_rot(out, "foot_r", -thigh_r_rx * 0.35 - knee_r * 0.35, 0.0, 0.0);

            // Arms swing opposite their same-side leg.
            set_rot(out, "upper_arm_l", arm_amp * swing, 0.0, 0.06);
            set_rot(out, "upper_arm_r", -arm_amp * swing, 0.0, -0.06);
            let elbow_base = if is_run { -1.15 } else { -0.22 };
            set_rot(
                out,
                "forearm_l",
                elbow_base - swing.max(0.0) * 0.25,
                0.0,
                0.0,
            );
            set_rot(
                out,
                "forearm_r",
                elbow_base - (-swing).max(0.0) * 0.25,
                0.0,
                0.0,
            );
            if has_tail {
                eval_tail_wave(out, w, if is_run { 0.28 } else { 0.16 });
            }
        }
        AnimationAction::Interact => {
            let e = (p * std::f32::consts::PI).sin();
            set_rot(out, "spine", 0.24 * e, -0.14 * e, 0.0);
            set_rot(out, "chest", 0.18 * e, -0.18 * e, 0.0);
            set_rot(out, "head", 0.22 * e, 0.0, 0.0);
            set_rot(out, "upper_arm_r", -1.18 * e, -0.18 * e, 0.0);
            set_rot(out, "forearm_r", -0.42 * e, 0.0, 0.0);
            set_rot(out, "hand_r", -0.20 * e, 0.0, 0.0);
            set_rot(out, "upper_arm_l", -0.18 * e, 0.0, 0.08 * e);
        }
        AnimationAction::CombatIdle => {
            let breath = w.sin();
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -0.07 * leg_h + breath * 0.012, 0.0),
                0.10,
                -0.22,
                0.0,
            );
            set_rot(out, "spine", 0.10, 0.14, 0.0);
            set_rot(out, "chest", 0.08 + breath * 0.03, 0.24, 0.0);
            set_rot(out, "head", -0.16, -0.18, 0.0);
            set_rot(out, "thigh_l", -0.32, 0.08, 0.05);
            set_rot(out, "shin_l", 0.48, 0.0, 0.0);
            set_rot(out, "thigh_r", 0.22, -0.08, -0.05);
            set_rot(out, "shin_r", 0.36, 0.0, 0.0);
            set_rot(out, "upper_arm_l", -0.68 + breath * 0.04, 0.24, 0.22);
            set_rot(out, "forearm_l", -1.05, 0.0, 0.0);
            set_rot(out, "upper_arm_r", -0.58 - breath * 0.04, -0.22, -0.22);
            set_rot(out, "forearm_r", -0.95, 0.0, 0.0);
            if has_tail {
                eval_tail_wave(out, w, 0.18);
            }
        }
        AnimationAction::AttackMelee => {
            // Wind-up (0..0.35), cleave (0.35..0.65), recovery (0.65..1.0).
            let (yaw, arm_rx, arm_rz, elbow_rx, lean) = if p < 0.35 {
                let e = smooth01(p / 0.35);
                (-0.55 * e, -1.85 * e, -0.45 * e, -0.65 * e, -0.12 * e)
            } else if p < 0.65 {
                let e = smooth01((p - 0.35) / 0.30);
                (
                    -0.55 + 1.25 * e,
                    -1.85 + 2.35 * e,
                    -0.45 + 0.68 * e,
                    -0.65 + 0.35 * e,
                    -0.12 + 0.46 * e,
                )
            } else {
                let e = 1.0 - smooth01((p - 0.65) / 0.35);
                (0.70 * e, 0.50 * e, 0.23 * e, -0.30 * e, 0.34 * e)
            };
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -0.05 * leg_h * lean.abs(), 0.04 * lean),
                lean * 0.4,
                yaw * 0.4,
                0.0,
            );
            set_rot(out, "spine", lean * 0.5, yaw * 0.5, 0.0);
            set_rot(out, "chest", lean * 0.4, yaw, 0.0);
            set_rot(out, "upper_arm_r", arm_rx, -yaw * 0.35, arm_rz);
            set_rot(out, "forearm_r", elbow_rx, 0.0, 0.0);
            set_rot(out, "upper_arm_l", -0.35 * lean.max(0.0), 0.2, 0.25);
        }
        AnimationAction::AttackRanged => {
            let draw = if p < 0.60 {
                smooth01(p / 0.60)
            } else if p < 0.78 {
                1.0
            } else {
                1.0 - smooth01((p - 0.78) / 0.22)
            };
            let recoil = if (0.65..0.82).contains(&p) {
                ((p - 0.65) / 0.17 * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            set_rot(out, "spine", 0.0, -0.45 * draw, 0.0);
            set_rot(out, "chest", -0.06 * recoil, -0.48 * draw, 0.0);
            set_rot(out, "head", 0.0, 0.85 * draw, 0.0);
            // Left bow arm forward, right draw arm back.
            set_rot(out, "upper_arm_l", -1.48 * draw, 0.45 * draw, 0.0);
            set_rot(out, "forearm_l", -0.10 * draw, 0.0, 0.0);
            set_rot(
                out,
                "upper_arm_r",
                -1.32 * draw + 0.22 * recoil,
                -0.35 * draw,
                -0.45 * draw,
            );
            set_rot(out, "forearm_r", -1.65 * draw + 0.55 * recoil, 0.0, 0.0);
        }
        AnimationAction::Cast => {
            let surge = smooth01((p / 0.55).min(1.0))
                * (1.0 - 0.6 * smooth01(((p - 0.72) / 0.28).max(0.0)));
            let pulse = (p * TAU * 2.0).sin() * 0.08 * surge;
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, 0.02 * surge, 0.0),
                -0.05 * surge,
                0.0,
                0.0,
            );
            set_rot(out, "chest", -0.16 * surge + pulse, 0.0, 0.0);
            set_rot(out, "head", -0.22 * surge, 0.0, 0.0);
            set_rot(
                out,
                "upper_arm_l",
                -2.15 * surge,
                0.25 * surge,
                0.58 * surge + pulse,
            );
            set_rot(
                out,
                "upper_arm_r",
                -2.15 * surge,
                -0.25 * surge,
                -0.58 * surge - pulse,
            );
            set_rot(out, "forearm_l", -0.42 * surge, 0.0, 0.0);
            set_rot(out, "forearm_r", -0.42 * surge, 0.0, 0.0);
        }
        AnimationAction::Hit => {
            let recoil = if p < 0.25 {
                smooth01(p / 0.25)
            } else {
                1.0 - smooth01((p - 0.25) / 0.75)
            };
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -0.04 * leg_h * recoil, -0.10 * recoil),
                -0.28 * recoil,
                0.0,
                0.08 * recoil,
            );
            set_rot(out, "spine", -0.25 * recoil, 0.14 * recoil, 0.0);
            set_rot(out, "chest", -0.32 * recoil, 0.18 * recoil, -0.12 * recoil);
            set_rot(out, "head", -0.38 * recoil, -0.15 * recoil, 0.0);
            set_rot(out, "upper_arm_l", -0.45 * recoil, 0.0, 0.55 * recoil);
            set_rot(out, "upper_arm_r", -0.35 * recoil, 0.0, -0.62 * recoil);
        }
        AnimationAction::Die => {
            let e = smooth01(p);
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -leg_h * 0.88 * e, -0.25 * b.height_m * e),
                -FRAC_PI_2 * 0.96 * e,
                0.15 * e,
                0.0,
            );
            set_rot(out, "spine", 0.08 * e, 0.0, 0.05 * e);
            set_rot(out, "chest", 0.06 * e, 0.0, 0.0);
            set_rot(out, "head", -0.18 * e, 0.32 * e, 0.0);
            set_rot(out, "upper_arm_l", 0.15 * e, 0.0, 0.92 * e);
            set_rot(out, "upper_arm_r", 0.18 * e, 0.0, -0.84 * e);
            set_rot(out, "thigh_l", 0.12 * e, 0.0, 0.18 * e);
            set_rot(out, "thigh_r", 0.08 * e, 0.0, -0.22 * e);
            set_rot(out, "shin_l", 0.25 * e, 0.0, 0.0);
            set_rot(out, "shin_r", 0.15 * e, 0.0, 0.0);
            if has_tail {
                set_rot(out, "tail_01", 0.18 * e, 0.35 * e, 0.0);
                set_rot(out, "tail_02", 0.08 * e, 0.25 * e, 0.0);
            }
        }
    }
}

fn eval_tail_wave(out: &mut BTreeMap<String, BonePoseDelta>, w: f32, amp: f32) {
    for i in 1..=3_usize {
        let name = format!("tail_0{i}");
        let yaw = (w - i as f32 * 0.7).sin() * amp * (0.7 + 0.3 * i as f32);
        set_rot(out, &name, 0.0, yaw, 0.0);
    }
}

fn leg_phase_offset(gait: QuadrupedGait, pair_idx: u8, pairs: u8, side_idx: u8) -> f32 {
    let i = pair_idx as usize;
    let s = side_idx as usize;
    match gait {
        QuadrupedGait::Trot => {
            if i % 2 == s {
                0.0
            } else {
                0.5
            }
        }
        QuadrupedGait::Gallop => {
            let pair_frac = if pairs <= 1 {
                0.0
            } else {
                (i as f32 / (pairs - 1) as f32) * 0.48
            };
            (pair_frac + s as f32 * 0.07).rem_euclid(1.0)
        }
        QuadrupedGait::TripodInsect => {
            if (i + s).is_multiple_of(2) {
                0.10
            } else {
                0.60
            }
        }
        QuadrupedGait::WaveArachnid => {
            let wave = i as f32 / pairs.max(1) as f32;
            (s as f32 * 0.5 + wave * 0.78).rem_euclid(1.0)
        }
    }
}

fn eval_multi_legged(
    out: &mut BTreeMap<String, BonePoseDelta>,
    q: &MultiLeggedSpec,
    action: AnimationAction,
    phase: f32,
    speed: f32,
) {
    let w = cycle_rad(phase);
    let p = phase.clamp(0.0, 1.0);
    let sh = q.shoulder_height_m;
    let has_tail = q.tail_length_ratio > 0.01;

    match action {
        AnimationAction::Idle => {
            let breath = w.sin();
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, breath * 0.012 * sh, 0.0),
                0.0,
                0.0,
                0.0,
            );
            set_rot(out, "chest", breath * 0.03, 0.0, 0.0);
            set_rot(out, "neck", -breath * 0.04, (w * 0.5).sin() * 0.04, 0.0);
            set_rot(out, "head", breath * 0.03, (w * 0.5).cos() * 0.05, 0.0);
            if has_tail {
                eval_tail_wave(out, w, 0.14);
            }
        }
        AnimationAction::Walk | AnimationAction::Run => {
            let is_run = matches!(action, AnimationAction::Run);
            let stride = if is_run { 0.68 } else { 0.42 } * (0.45 + 0.55 * speed.min(1.5));
            let base_phase = phase.rem_euclid(1.0);
            let bounce = (w * 2.0).sin() * if is_run { 0.06 } else { 0.025 } * sh;
            let gallop_flex = if q.gait == QuadrupedGait::Gallop {
                w.cos() * if is_run { 0.24 } else { 0.12 }
            } else {
                0.0
            };

            set_tr(
                out,
                "hips",
                Vec3::new(0.0, bounce, 0.0),
                -gallop_flex * 0.6,
                0.0,
                0.0,
            );
            set_rot(out, "spine", gallop_flex, w.sin() * 0.06, 0.0);
            set_rot(out, "chest", gallop_flex * 0.7, -w.sin() * 0.06, 0.0);
            set_rot(out, "neck", -gallop_flex * 0.5, 0.0, 0.0);

            for i in 0..q.leg_pairs {
                for (side_idx, side) in [(0_u8, "l"), (1_u8, "r")] {
                    let off = leg_phase_offset(q.gait, i, q.leg_pairs, side_idx);
                    let lw = (base_phase + off).rem_euclid(1.0) * TAU;
                    let swing = lw.sin();
                    let lift = lw.cos().max(0.0);
                    let hip_rx = -stride * swing;
                    let knee_rx = lift * if is_run { 0.72 } else { 0.42 };
                    set_rot(out, &format!("leg_hip_{i}_{side}"), hip_rx, 0.0, 0.0);
                    set_rot(out, &format!("leg_knee_{i}_{side}"), knee_rx, 0.0, 0.0);
                    set_rot(
                        out,
                        &format!("leg_foot_{i}_{side}"),
                        -hip_rx * 0.35 - knee_rx * 0.4,
                        0.0,
                        0.0,
                    );
                }
            }
            if has_tail {
                eval_tail_wave(out, w, if is_run { 0.30 } else { 0.18 });
            }
        }
        AnimationAction::Interact => {
            let e = (p * std::f32::consts::PI).sin();
            set_rot(out, "neck", 0.36 * e, 0.12 * e, 0.0);
            set_rot(out, "head", 0.28 * e, -0.10 * e, 0.0);
            set_rot(out, "leg_hip_0_r", -0.52 * e, 0.0, 0.0);
            set_rot(out, "leg_knee_0_r", 0.65 * e, 0.0, 0.0);
        }
        AnimationAction::CombatIdle => {
            let breath = w.sin();
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -0.10 * sh + breath * 0.015, 0.0),
                0.08,
                0.0,
                0.0,
            );
            set_rot(out, "neck", -0.22 + breath * 0.04, 0.0, 0.0);
            set_rot(out, "head", 0.16, 0.0, 0.0);
            for i in 0..q.leg_pairs {
                for side in ["l", "r"] {
                    set_rot(out, &format!("leg_hip_{i}_{side}"), -0.18, 0.0, 0.0);
                    set_rot(out, &format!("leg_knee_{i}_{side}"), 0.32, 0.0, 0.0);
                }
            }
            if has_tail {
                eval_tail_wave(out, w * 2.0, 0.24);
            }
        }
        AnimationAction::AttackMelee => {
            let lunge = if p < 0.35 {
                -smooth01(p / 0.35)
            } else if p < 0.62 {
                -1.0 + 2.2 * smooth01((p - 0.35) / 0.27)
            } else {
                1.2 * (1.0 - smooth01((p - 0.62) / 0.38))
            };
            set_tr(
                out,
                "hips",
                Vec3::new(
                    0.0,
                    -0.06 * sh * lunge.abs(),
                    0.18 * q.body_length_m * lunge.max(0.0),
                ),
                0.12 * lunge,
                0.0,
                0.0,
            );
            set_rot(out, "neck", -0.24 * lunge, 0.0, 0.0);
            set_rot(out, "head", 0.30 * lunge.max(0.0), 0.0, 0.0);
            set_rot(out, "leg_hip_0_l", -0.58 * lunge.max(0.0), 0.0, 0.0);
            set_rot(out, "leg_hip_0_r", -0.58 * lunge.max(0.0), 0.0, 0.0);
        }
        AnimationAction::AttackRanged | AnimationAction::Cast => {
            let e = (p * std::f32::consts::PI).sin();
            let rear = matches!(action, AnimationAction::Cast);
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, 0.04 * sh * e, -0.06 * sh * e),
                if rear { -0.22 * e } else { -0.08 * e },
                0.0,
                0.0,
            );
            set_rot(out, "neck", -0.45 * e, 0.0, 0.0);
            set_rot(out, "head", 0.28 * e, 0.0, 0.0);
        }
        AnimationAction::Hit => {
            let recoil = if p < 0.25 {
                smooth01(p / 0.25)
            } else {
                1.0 - smooth01((p - 0.25) / 0.75)
            };
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -0.08 * sh * recoil, -0.10 * recoil),
                -0.16 * recoil,
                0.10 * recoil,
                0.08 * recoil,
            );
            set_rot(out, "neck", -0.30 * recoil, -0.20 * recoil, 0.0);
        }
        AnimationAction::Die => {
            let e = smooth01(p);
            set_tr(
                out,
                "hips",
                Vec3::new(0.0, -sh * 0.74 * e, 0.0),
                0.0,
                0.0,
                FRAC_PI_2 * 0.94 * e,
            );
            set_rot(out, "neck", 0.22 * e, 0.18 * e, 0.0);
            for i in 0..q.leg_pairs {
                for (sign, side) in [(1.0_f32, "l"), (-1.0_f32, "r")] {
                    set_rot(
                        out,
                        &format!("leg_hip_{i}_{side}"),
                        0.15 * e,
                        0.0,
                        sign * 0.65 * e,
                    );
                    set_rot(out, &format!("leg_knee_{i}_{side}"), 0.35 * e, 0.0, 0.0);
                }
            }
        }
    }
}

fn eval_serpentine(
    out: &mut BTreeMap<String, BonePoseDelta>,
    s: &SerpentineSpec,
    action: AnimationAction,
    phase: f32,
    speed: f32,
) {
    let w = cycle_rad(phase);
    let p = phase.clamp(0.0, 1.0);
    let n = s.segment_count.max(1) as usize;
    let freq = 0.58;

    let (yaw_amp, pitch_amp, lift_amp, head_pitch, jaw_open) = match action {
        AnimationAction::Idle => (
            0.12,
            0.03,
            0.0,
            0.04 * w.sin(),
            0.04 * (w * 0.5).sin().max(0.0),
        ),
        AnimationAction::Walk | AnimationAction::Run => {
            let fast = matches!(action, AnimationAction::Run);
            let mult = (if fast { 1.45 } else { 1.0 }) * (0.45 + 0.55 * speed.min(1.5));
            match s.locomotion {
                SerpentineLocomotion::LateralUndulation => (0.34 * mult, 0.0, 0.0, 0.0, 0.0),
                SerpentineLocomotion::Sidewind => {
                    (0.42 * mult, 0.18 * mult, 0.06 * s.body_radius_m, 0.08, 0.0)
                }
                SerpentineLocomotion::CoiledHover => {
                    (0.24 * mult, 0.10 * mult, 0.16 * s.body_radius_m, -0.14, 0.0)
                }
            }
        }
        AnimationAction::Interact => (
            0.16,
            0.06,
            0.0,
            -0.22 * (p * std::f32::consts::PI).sin(),
            0.18 * (p * std::f32::consts::PI).sin(),
        ),
        AnimationAction::CombatIdle => (
            0.22,
            0.08,
            0.12 * s.body_radius_m,
            -0.32 + 0.05 * w.sin(),
            0.16 + 0.06 * w.sin().max(0.0),
        ),
        AnimationAction::AttackMelee => {
            let strike = (p * std::f32::consts::PI).sin();
            (
                0.18,
                0.18 * strike,
                0.20 * s.body_radius_m * strike,
                0.42 * strike,
                0.72 * strike,
            )
        }
        AnimationAction::AttackRanged | AnimationAction::Cast => {
            let hiss = (p * std::f32::consts::PI).sin();
            (
                0.20,
                0.10 * hiss,
                0.28 * s.body_radius_m * hiss,
                -0.38 * hiss,
                0.85 * hiss,
            )
        }
        AnimationAction::Hit => {
            let recoil = if p < 0.25 {
                smooth01(p / 0.25)
            } else {
                1.0 - smooth01((p - 0.25) / 0.75)
            };
            (
                0.32 * recoil,
                -0.20 * recoil,
                0.0,
                -0.35 * recoil,
                0.35 * recoil,
            )
        }
        AnimationAction::Die => {
            let e = smooth01(p);
            (
                0.06 * (1.0 - e),
                0.0,
                -0.15 * s.body_radius_m * e,
                0.12 * e,
                0.22 * e,
            )
        }
    };

    let head_roll = if matches!(action, AnimationAction::Die) {
        FRAC_PI_2 * 0.90 * smooth01(p)
    } else {
        0.0
    };
    let head_z = match action {
        AnimationAction::AttackMelee => 0.32 * s.total_length_m * (p * std::f32::consts::PI).sin(),
        _ => 0.0,
    };
    set_tr(
        out,
        "head",
        Vec3::new(0.0, lift_amp + lift_amp * 0.25 * w.sin(), head_z),
        head_pitch,
        0.0,
        head_roll,
    );
    set_rot(out, "mouth", jaw_open, 0.0, 0.0);

    for i in 1..=n {
        let frac = i as f32 / n as f32;
        let phase_i = w - i as f32 * freq;
        let die_flat = if matches!(action, AnimationAction::Die) {
            smooth01(p) * 0.16 * (i as f32 * 0.6).sin()
        } else {
            0.0
        };
        let yaw = phase_i.sin() * yaw_amp * (0.45 + 0.55 * frac) + die_flat;
        let pitch = phase_i.cos() * pitch_amp * (0.35 + 0.65 * (1.0 - frac));
        set_rot(out, &format!("body_{i:02}"), pitch, yaw, 0.0);
    }
}

fn eval_amorphous(
    out: &mut BTreeMap<String, BonePoseDelta>,
    a: &AmorphousSpec,
    action: AnimationAction,
    phase: f32,
    speed: f32,
) {
    let w = cycle_rad(phase);
    let p = phase.clamp(0.0, 1.0);
    let r = a.core_radius_m;

    let (bob_y, bob_z, scale, tendril_amp, eye_pitch, eye_yaw) = match action {
        AnimationAction::Idle => {
            let b = w.sin();
            (
                b * 0.06 * r,
                0.0,
                Vec3::new(1.0 + 0.05 * b, 1.0 - 0.06 * b, 1.0 + 0.05 * b),
                0.22,
                0.05 * b,
                0.10 * (w * 0.5).cos(),
            )
        }
        AnimationAction::Walk | AnimationAction::Run => {
            let fast = matches!(action, AnimationAction::Run);
            let m = (if fast { 1.45 } else { 1.0 }) * (0.45 + 0.55 * speed.min(1.5));
            let b = (w * 2.0).sin();
            (
                b.abs() * 0.14 * r * m,
                0.0,
                Vec3::new(1.0 - 0.09 * b * m, 1.0 + 0.12 * b * m, 1.0 + 0.06 * m),
                0.42 * m,
                0.10 * m,
                0.0,
            )
        }
        AnimationAction::Interact => {
            let e = (p * std::f32::consts::PI).sin();
            (
                0.08 * r * e,
                0.16 * r * e,
                Vec3::new(1.0 - 0.08 * e, 1.0 + 0.14 * e, 1.0 + 0.14 * e),
                0.35,
                -0.18 * e,
                0.0,
            )
        }
        AnimationAction::CombatIdle => {
            let b = (w * 1.5).sin();
            (
                0.08 * r * b,
                0.0,
                Vec3::new(1.0 + 0.08 * b, 1.0 - 0.08 * b, 1.0 + 0.08 * b),
                0.38,
                0.0,
                0.16 * w.sin(),
            )
        }
        AnimationAction::AttackMelee => {
            let e = (p * std::f32::consts::PI).sin();
            (
                0.10 * r * e,
                0.42 * r * e,
                Vec3::new(1.0 - 0.18 * e, 1.0 + 0.16 * e, 1.0 + 0.32 * e),
                0.65 * e + 0.18,
                0.25 * e,
                0.0,
            )
        }
        AnimationAction::AttackRanged | AnimationAction::Cast => {
            let e = (p * std::f32::consts::PI).sin();
            (
                0.28 * r * e,
                -0.06 * r * e,
                Vec3::new(1.0 + 0.22 * e, 1.0 + 0.22 * e, 1.0 + 0.22 * e),
                0.72 * e + 0.2,
                -0.22 * e,
                0.0,
            )
        }
        AnimationAction::Hit => {
            let e = if p < 0.25 {
                smooth01(p / 0.25)
            } else {
                1.0 - smooth01((p - 0.25) / 0.75)
            };
            (
                0.0,
                -0.18 * r * e,
                Vec3::new(1.0 + 0.24 * e, 1.0 - 0.28 * e, 1.0 + 0.18 * e),
                0.48 * e + 0.15,
                -0.25 * e,
                0.28 * e,
            )
        }
        AnimationAction::Die => {
            let e = smooth01(p);
            (
                -(a.hover_height_m + r * a.vertical_squash * 0.78) * e,
                0.0,
                Vec3::new(1.0 + 0.45 * e, 1.0 - 0.86 * e, 1.0 + 0.45 * e),
                0.05 * (1.0 - e),
                0.0,
                0.0,
            )
        }
    };

    out.insert(
        "center_mass".to_string(),
        BonePoseDelta {
            translation_offset: Vec3::new(0.0, bob_y, bob_z),
            rotation_offset: Quat::IDENTITY,
            scale_multiplier: scale,
        },
    );
    if a.has_eye_core {
        set_rot(out, "head", eye_pitch, eye_yaw, 0.0);
    }
    for i in 0..a.tendril_count {
        let phase_i = w + (i as f32 / a.tendril_count.max(1) as f32) * TAU;
        let die_splay = if matches!(action, AnimationAction::Die) {
            smooth01(p) * 0.45
        } else {
            0.0
        };
        set_rot(
            out,
            &format!("tendril_{i:02}"),
            phase_i.sin() * tendril_amp + die_splay,
            0.0,
            phase_i.cos() * tendril_amp,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::procedural::{ProceduralActorSpec, ProceduralModelSpec};
    use std::collections::BTreeSet;

    fn assert_pose_valid(
        pose: &BTreeMap<String, BonePoseDelta>,
        expected: &BTreeSet<String>,
        label: &str,
    ) {
        for (name, delta) in pose {
            assert!(expected.contains(name), "{label}: unexpected bone '{name}'");
            assert!(
                delta.translation_offset.is_finite(),
                "{label}: non-finite translation on '{name}'"
            );
            assert!(
                delta.rotation_offset.is_finite()
                    && (delta.rotation_offset.length_squared() - 1.0).abs() < 1e-4,
                "{label}: invalid quaternion on '{name}': {:?}",
                delta.rotation_offset
            );
            assert!(
                delta.scale_multiplier.is_finite()
                    && delta.scale_multiplier.x > 0.0
                    && delta.scale_multiplier.y > 0.0
                    && delta.scale_multiplier.z > 0.0,
                "{label}: invalid scale on '{name}': {:?}",
                delta.scale_multiplier
            );
        }
    }

    #[test]
    fn test_evaluate_actor_pose_all_body_plans_and_actions_valid() {
        let plans = [
            (
                "biped_tailed",
                BodyPlan::Biped(BipedSpec {
                    tail_length_ratio: 0.5,
                    ..BipedSpec::default()
                }),
            ),
            (
                "multi_trot_3",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 3,
                    tail_length_ratio: 0.4,
                    gait: QuadrupedGait::Trot,
                    ..MultiLeggedSpec::default()
                }),
            ),
            (
                "multi_gallop_3",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 3,
                    gait: QuadrupedGait::Gallop,
                    ..MultiLeggedSpec::default()
                }),
            ),
            (
                "multi_tripod_3",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 3,
                    gait: QuadrupedGait::TripodInsect,
                    ..MultiLeggedSpec::default()
                }),
            ),
            (
                "multi_wave_4",
                BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 4,
                    gait: QuadrupedGait::WaveArachnid,
                    ..MultiLeggedSpec::default()
                }),
            ),
            (
                "serpent_lateral",
                BodyPlan::Serpentine(SerpentineSpec {
                    segment_count: 14,
                    locomotion: SerpentineLocomotion::LateralUndulation,
                    ..SerpentineSpec::default()
                }),
            ),
            (
                "serpent_sidewind",
                BodyPlan::Serpentine(SerpentineSpec {
                    segment_count: 12,
                    locomotion: SerpentineLocomotion::Sidewind,
                    ..SerpentineSpec::default()
                }),
            ),
            (
                "serpent_hover",
                BodyPlan::Serpentine(SerpentineSpec {
                    segment_count: 12,
                    locomotion: SerpentineLocomotion::CoiledHover,
                    ..SerpentineSpec::default()
                }),
            ),
            (
                "amorphous",
                BodyPlan::Amorphous(AmorphousSpec {
                    tendril_count: 4,
                    has_eye_core: true,
                    hover_height_m: 0.5,
                    ..AmorphousSpec::default()
                }),
            ),
        ];

        let phases = [0.0_f32, 0.25, 0.5, 0.75, 1.0];
        for (label, plan) in &plans {
            let expected: BTreeSet<String> = ProceduralModelSpec::Actor(ProceduralActorSpec {
                body_plan: plan.clone(),
                ..ProceduralActorSpec::default()
            })
            .expected_bone_names()
            .into_iter()
            .collect();

            for &action in AnimationAction::all() {
                for &phase in &phases {
                    let pose = evaluate_actor_pose(plan, action, phase, 1.0);
                    assert_pose_valid(&pose, &expected, &format!("{label}/{action:?}@{phase}"));
                    assert!(!pose.is_empty(), "{label}/{action:?}@{phase}: empty pose");
                }
            }

            let die_end = evaluate_actor_pose(plan, AnimationAction::Die, 1.0, 1.0);
            let moved = die_end.values().any(|d| {
                d.translation_offset.length() > 0.05
                    || d.rotation_offset.angle_between(Quat::IDENTITY) > 0.1
                    || (d.scale_multiplier - Vec3::ONE).length() > 0.1
            });
            assert!(
                moved,
                "{label}: Die at phase=1.0 must produce grounded collapse"
            );
        }

        // Biped contralateral Walk check: opposite X rotation signs on thigh_l / thigh_r.
        let biped = BodyPlan::Biped(BipedSpec::default());
        let walk = evaluate_actor_pose(&biped, AnimationAction::Walk, 0.25, 1.0);
        let tl = walk
            .get("thigh_l")
            .copied()
            .unwrap_or_default()
            .rotation_offset
            .x;
        let tr = walk
            .get("thigh_r")
            .copied()
            .unwrap_or_default()
            .rotation_offset
            .x;
        assert!(
            tl * tr < 0.0,
            "expected opposite thigh X rotations, got l={tl}, r={tr}"
        );

        // Distinct MultiLegged gait tables produce measurably different limb poses.
        let gaits = [
            QuadrupedGait::Trot,
            QuadrupedGait::Gallop,
            QuadrupedGait::TripodInsect,
            QuadrupedGait::WaveArachnid,
        ];
        let poses: Vec<BTreeMap<String, BonePoseDelta>> = gaits
            .iter()
            .map(|&gait| {
                let p = BodyPlan::MultiLegged(MultiLeggedSpec {
                    leg_pairs: 3,
                    gait,
                    ..MultiLeggedSpec::default()
                });
                evaluate_actor_pose(&p, AnimationAction::Walk, 0.15, 1.0)
            })
            .collect();
        for i in 0..gaits.len() {
            for j in (i + 1)..gaits.len() {
                let differs = poses[i].iter().any(|(k, v)| {
                    poses[j].get(k).is_some_and(|other| {
                        other.rotation_offset.angle_between(v.rotation_offset) > 0.05
                    })
                });
                assert!(
                    differs,
                    "gaits {:?} and {:?} must differ",
                    gaits[i], gaits[j]
                );
            }
        }
    }
}
