// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Play-session checks: config ranges, party, interactables, and audio.

use crate::database::ContentDatabase;
use crate::validation::CampaignValidationError;
use acrux_domain::areas::AreaDefinition;
use acrux_domain::audio::AudioBus;
use acrux_domain::campaign::GameConfig;
use acrux_domain::models::{AnimationAction, EquipmentSocket, ModelVisualSource};
use acrux_domain::party::PartyMemberDef;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::ProceduralModelSpec;
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;
use std::path::Path;

/// Clips every party member needs to be moved around convincingly.
const LOCOMOTION: [AnimationAction; 3] = [
    AnimationAction::Idle,
    AnimationAction::Walk,
    AnimationAction::Run,
];

pub(crate) fn validate_config(config: &GameConfig) -> Vec<CampaignValidationError> {
    [
        config.camera.validate(),
        config.controls.validate(),
        config.audio.validate(),
        config.automap.validate(),
    ]
    .into_iter()
    .filter_map(Result::err)
    .map(|err| CampaignValidationError::InvalidConfigValue {
        field: err.field.to_string(),
        reason: err.reason.to_string(),
    })
    .collect()
}

/// Problems in the campaign's stat and leveling rules.
pub(crate) fn validate_system_rules(db: &ContentDatabase) -> Vec<CampaignValidationError> {
    db.metadata
        .rules
        .problems()
        .into_iter()
        .map(|reason| CampaignValidationError::InvalidConfigValue {
            field: "rules".to_string(),
            reason,
        })
        .collect()
}

use acrux_domain::character::CharacterLore;

/// Supported campaign portrait image extensions (lowercase).
pub const PORTRAIT_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

pub(crate) fn validate_party(db: &ContentDatabase) -> Vec<CampaignValidationError> {
    let Some(party) = &db.party else {
        return vec![CampaignValidationError::MissingPartyFile];
    };
    let mut findings = Vec::new();
    if let Err(err) = party.validate() {
        findings.push(CampaignValidationError::InvalidParty {
            reason: err.to_string(),
        });
    }
    for member in party.members.iter().chain(&party.recruits) {
        validate_member(db, member, &mut findings);
    }
    findings
}

fn validate_member(
    db: &ContentDatabase,
    member: &PartyMemberDef,
    findings: &mut Vec<CampaignValidationError>,
) {
    let invalid = |reason: String| CampaignValidationError::InvalidPartyMember {
        member_id: member.id.clone(),
        reason,
    };
    if member.max_hp == 0 {
        findings.push(invalid("max_hp must be > 0".to_string()));
    }
    if !member
        .portrait_color
        .iter()
        .all(|c| (0.0..=1.0).contains(c))
    {
        findings.push(invalid(format!(
            "portrait_color components must be within 0..=1, got {:?}",
            member.portrait_color
        )));
    }

    if let Some(path) = member.portrait_path.as_deref() {
        match validate_campaign_relative_path(&db.campaign_root, path) {
            Err(err) => findings.push(CampaignValidationError::InvalidCharacterPortrait {
                member_id: member.id.clone(),
                path: path.to_string(),
                reason: err.to_string(),
            }),
            Ok(resolved) if !resolved.is_file() => {
                findings.push(CampaignValidationError::InvalidCharacterPortrait {
                    member_id: member.id.clone(),
                    path: path.to_string(),
                    reason: "portrait file does not exist".to_string(),
                });
            }
            Ok(resolved) => {
                let ext = resolved
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                if !ext
                    .as_deref()
                    .is_some_and(|e| PORTRAIT_EXTENSIONS.contains(&e))
                {
                    findings.push(CampaignValidationError::InvalidCharacterPortrait {
                        member_id: member.id.clone(),
                        path: path.to_string(),
                        reason: format!(
                            "unsupported portrait extension; expected one of {}",
                            PORTRAIT_EXTENSIONS.join(", ")
                        ),
                    });
                }
            }
        }
    }

    if let Some(path) = member.lore_file.as_deref() {
        match validate_campaign_relative_path(&db.campaign_root, path) {
            Err(err) => findings.push(CampaignValidationError::InvalidCharacterLore {
                member_id: member.id.clone(),
                path: path.to_string(),
                reason: err.to_string(),
            }),
            Ok(resolved) if !resolved.is_file() => {
                findings.push(CampaignValidationError::InvalidCharacterLore {
                    member_id: member.id.clone(),
                    path: path.to_string(),
                    reason: "lore file does not exist".to_string(),
                });
            }
            Ok(resolved) => {
                if let Err(err) = CharacterLore::load_from_file(&resolved) {
                    findings.push(CampaignValidationError::InvalidCharacterLore {
                        member_id: member.id.clone(),
                        path: path.to_string(),
                        reason: err.to_string(),
                    });
                }
            }
        }
    }

    if let Some(stats) = &member.stats {
        let limits = &db.metadata.rules.stats;
        for (name, pair) in [
            ("might", stats.might),
            ("intellect", stats.intellect),
            ("personality", stats.personality),
            ("endurance", stats.endurance),
            ("speed", stats.speed),
            ("accuracy", stats.accuracy),
            ("luck", stats.luck),
        ] {
            if !limits.contains(pair.base) {
                findings.push(invalid(format!(
                    "{name} {} is outside the campaign's stat range {}..={}",
                    pair.base, limits.min, limits.max
                )));
            }
        }
    }

    let unknown_model =
        |context: String, model_id: &ContentId| CampaignValidationError::UnknownPartyModel {
            member_id: member.id.clone(),
            context,
            model_id: model_id.clone(),
        };
    for (socket, equip_id) in &member.equipment {
        if !db.models.contains(equip_id) {
            findings.push(unknown_model(format!("equipment '{socket}'"), equip_id));
        }
    }

    let Some(model) = db.models.get(&member.model_id) else {
        findings.push(unknown_model("model_id".to_string(), &member.model_id));
        return;
    };
    let is_procedural_actor = matches!(
        model.visual_source(),
        Some(ModelVisualSource::Procedural(ProceduralModelSpec::Actor(_)))
    );
    let resolved_sockets = model.resolved_sockets();
    for (socket, equip_id) in &member.equipment {
        let is_skinned_gear = db
            .models
            .get(equip_id)
            .is_some_and(|m| match m.visual_source() {
                Some(ModelVisualSource::Ahmt { .. }) => true,
                Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(g))) => {
                    g.template.is_skinned()
                }
                _ => false,
            });
        if is_procedural_actor && is_skinned_gear {
            continue;
        }
        let key = EquipmentSocket::from_key(socket);
        if resolved_sockets.bone_name(&key).is_none() {
            findings.push(CampaignValidationError::UnknownPartyEquipmentSocket {
                member_id: member.id.clone(),
                socket: socket.clone(),
                model_id: member.model_id.clone(),
            });
        }
    }
    if !is_procedural_actor {
        for action in LOCOMOTION {
            if model.animations.clip_name(action).is_none() {
                findings.push(CampaignValidationError::MissingPartyLocomotionClip {
                    member_id: member.id.clone(),
                    model_id: member.model_id.clone(),
                    action,
                });
            }
        }
    }
}

/// Checks interactables, actor/interactable ID uniqueness, and area audio.
pub(crate) fn validate_area_session(
    db: &ContentDatabase,
    area_id: &ContentId,
    area: &AreaDefinition,
    findings: &mut Vec<CampaignValidationError>,
) {
    let mut seen = BTreeSet::new();
    let object_ids = area
        .actors
        .iter()
        .map(|a| &a.id)
        .chain(area.interactables.iter().map(|i| &i.id));
    for object_id in object_ids {
        if !seen.insert(object_id) {
            findings.push(CampaignValidationError::DuplicateAreaObjectId {
                area_id: area_id.clone(),
                object_id: object_id.clone(),
            });
        }
    }

    for prop in &area.interactables {
        if !db.models.contains(&prop.model_id) {
            findings.push(CampaignValidationError::UnknownModelReference {
                area_id: area_id.clone(),
                context: format!("interactable '{}'", prop.id),
                model_id: prop.model_id.clone(),
            });
        }
        if let Some(radius) = prop.interaction_radius_m
            && !(radius.is_finite() && radius > 0.0)
        {
            findings.push(CampaignValidationError::InvalidAreaParameter {
                area_id: area_id.clone(),
                reason: format!(
                    "interactable '{}' interaction_radius_m must be > 0, got {radius}",
                    prop.id
                ),
            });
        }
    }

    for (context, reference, expected) in [
        ("music", &area.music, AudioBus::Music),
        ("ambience", &area.ambience, AudioBus::Ambient),
    ] {
        let Some(audio_id) = reference else {
            continue;
        };
        match db.audio.get(audio_id) {
            None => findings.push(CampaignValidationError::UnknownAudioReference {
                area_id: area_id.clone(),
                context,
                audio_id: audio_id.clone(),
            }),
            Some(clip) if clip.bus != expected => {
                findings.push(CampaignValidationError::WrongAudioBus {
                    area_id: area_id.clone(),
                    context,
                    audio_id: audio_id.clone(),
                    expected,
                    actual: clip.bus,
                });
            }
            Some(_) => {}
        }
    }
}

pub(crate) fn validate_audio_manifest(db: &ContentDatabase) -> Vec<CampaignValidationError> {
    let mut findings = Vec::new();
    for clip in &db.audio.clips {
        if !(0.0..=1.0).contains(&clip.volume) {
            findings.push(CampaignValidationError::InvalidAudioVolume {
                clip_id: clip.id.clone(),
                volume: clip.volume,
            });
        }
        let resolved = match validate_campaign_relative_path(&db.campaign_root, &clip.path) {
            Ok(path) => path,
            Err(err) => {
                findings.push(CampaignValidationError::UnsafeAudioPath {
                    clip_id: clip.id.clone(),
                    path: clip.path.clone(),
                    reason: err.to_string(),
                });
                continue;
            }
        };
        let supported = Path::new(&clip.path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wav") || e.eq_ignore_ascii_case("ogg"));
        if !supported {
            findings.push(CampaignValidationError::UnsupportedAudioFormat {
                clip_id: clip.id.clone(),
                path: clip.path.clone(),
            });
        }
        if !resolved.is_file() {
            findings.push(CampaignValidationError::MissingAudioFile {
                clip_id: clip.id.clone(),
                path: clip.path.clone(),
            });
        }
    }
    findings
}
