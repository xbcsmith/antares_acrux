// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure helpers for creating and switching procedural / baked-in template
//! records in `data/models.ron`.
//!
//! Kept outside the `gui` module so every transformation is exercised by
//! headless unit tests without an `egui` context.

use acrux_domain::models::{ColliderSpec, ModelAssetDef, ModelSockets};
use acrux_domain::procedural::{BodyPlan, HumanoidTemplate, ProceduralModelSpec};
use acrux_domain::types::ContentId;
use serde_json::Value;

/// Builds a new [`ModelAssetDef`] JSON record backed by a procedural spec.
fn build_procedural_record(id_slug: &str, spec: ProceduralModelSpec) -> Result<Value, String> {
    let id = ContentId::new(id_slug).map_err(|e| e.to_string())?;
    let collider = spec.recommended_collider();
    let sockets = spec.default_sockets();
    let model = ModelAssetDef {
        id,
        glb_path: String::new(),
        ahmt_path: String::new(),
        procedural: Some(spec),
        scene_index: 0,
        scale: 1.0,
        axis_scale: [1.0, 1.0, 1.0],
        y_offset: 0.0,
        yaw_offset_deg: 0.0,
        collider,
        sockets,
        animations: Default::default(),
    };
    serde_json::to_value(&model).map_err(|e| e.to_string())
}

/// Creates a new `models.ron` record from one of the baked-in humanoid
/// templates (or [`HumanoidTemplate::ProceduralLoft`]).
///
/// The resulting record has an empty `glb_path` and `ahmt_path`, a valid
/// biped [`ProceduralModelSpec::Actor`], the recommended capsule collider,
/// and standard equipment sockets.
///
/// # Errors
///
/// Returns an error string if serialization fails.
///
/// # Examples
///
/// ```
/// use acrux_domain::models::ModelAssetDef;
/// use acrux_domain::procedural::HumanoidTemplate;
/// use acrux_sdk::editor::model_templates::new_from_humanoid_template;
///
/// let value = new_from_humanoid_template(HumanoidTemplate::FemaleRegular)?;
/// let model: ModelAssetDef = serde_json::from_value(value)?;
/// assert!(model.glb_path.is_empty());
/// assert_eq!(model.id.as_str(), "female_regular");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn new_from_humanoid_template(template: HumanoidTemplate) -> Result<Value, String> {
    build_procedural_record(
        template.slug(),
        ProceduralModelSpec::humanoid_template(template),
    )
}

/// Creates a new `models.ron` record for a procedural model kind (`"Actor"`,
/// `"Tree"`, `"Shrub"`, `"Boulder"`, or `"Building"`).
///
/// # Errors
///
/// Returns an error string if `kind` is unknown or serialization fails.
///
/// # Examples
///
/// ```
/// use acrux_domain::models::ModelAssetDef;
/// use acrux_sdk::editor::model_templates::new_from_procedural_kind;
///
/// let value = new_from_procedural_kind("Tree")?;
/// let model: ModelAssetDef = serde_json::from_value(value)?;
/// assert!(model.glb_path.is_empty());
/// assert!(model.procedural.is_some());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn new_from_procedural_kind(kind: &str) -> Result<Value, String> {
    let spec = ProceduralModelSpec::default_for_kind(kind)
        .ok_or_else(|| format!("unknown procedural model kind '{kind}'"))?;
    let slug = format!("new_{}", kind.to_ascii_lowercase());
    build_procedural_record(&slug, spec)
}

/// Returns whether a model record currently uses an external `.glb` or `.ahmt`
/// file rather than its `procedural` specification.
fn has_external_override(record: &Value) -> bool {
    let glb = record["glb_path"].as_str().unwrap_or_default().trim();
    let ahmt = record["ahmt_path"].as_str().unwrap_or_default().trim();
    !glb.is_empty() || !ahmt.is_empty()
}

/// Returns the active [`HumanoidTemplate`] when `record` currently resolves to
/// a procedural biped actor (no `.glb` or `.ahmt` override and no custom
/// `template_path`).
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::HumanoidTemplate;
/// use acrux_sdk::editor::model_templates::{
///     active_humanoid_template, new_from_humanoid_template,
/// };
///
/// let value = new_from_humanoid_template(HumanoidTemplate::MaleBrute)?;
/// assert_eq!(active_humanoid_template(&value), Some(HumanoidTemplate::MaleBrute));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn active_humanoid_template(record: &Value) -> Option<HumanoidTemplate> {
    if has_external_override(record) {
        return None;
    }
    let spec: ProceduralModelSpec = serde_json::from_value(record["procedural"].clone()).ok()?;
    match spec {
        ProceduralModelSpec::Actor(actor) => match actor.body_plan {
            BodyPlan::Biped(biped)
                if biped
                    .template_path
                    .as_deref()
                    .is_none_or(|p| p.trim().is_empty()) =>
            {
                Some(biped.template)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Returns the active procedural model kind (`"Actor"`, `"Tree"`, `"Shrub"`,
/// `"Boulder"`, `"Building"`) when `record` resolves to a procedural spec.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::model_templates::{active_procedural_kind, new_from_procedural_kind};
///
/// let value = new_from_procedural_kind("Boulder")?;
/// assert_eq!(active_procedural_kind(&value), Some("Boulder"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn active_procedural_kind(record: &Value) -> Option<&'static str> {
    if has_external_override(record) {
        return None;
    }
    let spec: ProceduralModelSpec = serde_json::from_value(record["procedural"].clone()).ok()?;
    Some(spec.kind_name())
}

/// Applies `template` to an existing `models.ron` record.
///
/// Clears any `glb_path` and `ahmt_path` so the procedural actor becomes the
/// active visual source. If the record already holds a biped procedural actor,
/// its colors, attachments, proportions, seed, and variant count are preserved
/// while updating `template` (and clearing `template_path`). Otherwise a new
/// biped actor spec is installed along with default sockets and a recommended
/// collider when none are configured.
///
/// # Errors
///
/// Returns an error string if serialization fails.
///
/// # Examples
///
/// ```
/// use acrux_domain::procedural::HumanoidTemplate;
/// use acrux_sdk::editor::model_templates::{
///     active_humanoid_template, apply_humanoid_template, new_from_humanoid_template,
/// };
///
/// let mut record = new_from_humanoid_template(HumanoidTemplate::FemaleRegular)?;
/// apply_humanoid_template(&mut record, HumanoidTemplate::MaleThin)?;
/// assert_eq!(active_humanoid_template(&record), Some(HumanoidTemplate::MaleThin));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn apply_humanoid_template(
    record: &mut Value,
    template: HumanoidTemplate,
) -> Result<(), String> {
    record["glb_path"] = Value::from("");
    record["ahmt_path"] = Value::from("");

    let next_spec =
        match serde_json::from_value::<ProceduralModelSpec>(record["procedural"].clone()) {
            Ok(ProceduralModelSpec::Actor(mut actor)) => {
                match &mut actor.body_plan {
                    BodyPlan::Biped(biped) => {
                        biped.template = template;
                        biped.template_path = None;
                    }
                    other => {
                        *other = BodyPlan::Biped(acrux_domain::procedural::BipedSpec {
                            template,
                            ..Default::default()
                        });
                    }
                }
                ProceduralModelSpec::Actor(actor)
            }
            _ => ProceduralModelSpec::humanoid_template(template),
        };

    populate_defaults_if_empty(record, &next_spec)?;
    record["procedural"] = serde_json::to_value(&next_spec).map_err(|e| e.to_string())?;
    Ok(())
}

/// Switches an existing `models.ron` record to the procedural model kind
/// (`"Actor"`, `"Tree"`, `"Shrub"`, `"Boulder"`, or `"Building"`).
///
/// Clears any `glb_path` and `ahmt_path`. If the record already has a
/// procedural spec of `kind`, that spec is preserved; otherwise a default spec
/// for `kind` is installed and the collider is updated to the new kind's
/// recommended collider.
///
/// # Errors
///
/// Returns an error string if `kind` is unknown or serialization fails.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::model_templates::{
///     active_procedural_kind, apply_procedural_kind, new_from_procedural_kind,
/// };
///
/// let mut record = new_from_procedural_kind("Tree")?;
/// apply_procedural_kind(&mut record, "Building")?;
/// assert_eq!(active_procedural_kind(&record), Some("Building"));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn apply_procedural_kind(record: &mut Value, kind: &str) -> Result<(), String> {
    record["glb_path"] = Value::from("");
    record["ahmt_path"] = Value::from("");

    if let Ok(existing) =
        serde_json::from_value::<ProceduralModelSpec>(record["procedural"].clone())
        && existing.kind_name() == kind
    {
        return Ok(());
    }

    let next_spec = ProceduralModelSpec::default_for_kind(kind)
        .ok_or_else(|| format!("unknown procedural model kind '{kind}'"))?;
    record["collider"] =
        serde_json::to_value(next_spec.recommended_collider()).map_err(|e| e.to_string())?;
    if matches!(next_spec, ProceduralModelSpec::Actor(_)) {
        populate_sockets_if_empty(record, &next_spec)?;
    }
    record["procedural"] = serde_json::to_value(&next_spec).map_err(|e| e.to_string())?;
    Ok(())
}

fn populate_defaults_if_empty(
    record: &mut Value,
    spec: &ProceduralModelSpec,
) -> Result<(), String> {
    let collider_is_none = serde_json::from_value::<ColliderSpec>(record["collider"].clone())
        .map_or(true, |c| matches!(c, ColliderSpec::None));
    if collider_is_none {
        record["collider"] =
            serde_json::to_value(spec.recommended_collider()).map_err(|e| e.to_string())?;
    }
    populate_sockets_if_empty(record, spec)
}

fn populate_sockets_if_empty(record: &mut Value, spec: &ProceduralModelSpec) -> Result<(), String> {
    let sockets_empty = serde_json::from_value::<ModelSockets>(record["sockets"].clone())
        .map_or(true, |s| s.all_entries().is_empty());
    if sockets_empty {
        record["sockets"] =
            serde_json::to_value(spec.default_sockets()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::models::ModelVisualSource;
    use acrux_domain::procedural::ActorAttachment;

    #[test]
    fn test_new_from_humanoid_template_all_baked_in_produce_valid_models()
    -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(HumanoidTemplate::BAKED_IN.len(), 10);
        for template in HumanoidTemplate::BAKED_IN {
            let value = new_from_humanoid_template(template)?;
            let model: ModelAssetDef = serde_json::from_value(value.clone())?;
            assert_eq!(model.id.as_str(), template.slug());
            assert!(model.glb_path.is_empty());
            assert!(model.ahmt_path.is_empty());
            assert_eq!(active_humanoid_template(&value), Some(template));
            assert_eq!(active_procedural_kind(&value), Some("Actor"));
            let Some(ModelVisualSource::Procedural(spec)) = model.visual_source() else {
                return Err(format!("expected procedural visual source for {template:?}").into());
            };
            spec.validate()?;
            assert!(!model.sockets.all_entries().is_empty());
            assert!(!matches!(model.collider, ColliderSpec::None));
        }
        Ok(())
    }

    #[test]
    fn test_apply_humanoid_template_switches_glb_and_preserves_biped_customizations()
    -> Result<(), Box<dyn std::error::Error>> {
        // 1. Existing .glb model switched to a baked-in template clears glb_path.
        let mut glb_record = serde_json::json!({
            "id": "custom_hero",
            "glb_path": "assets/models/old.glb",
            "ahmt_path": "",
            "procedural": null,
            "scene_index": 0,
            "scale": 1.0,
            "axis_scale": [1.0, 1.0, 1.0],
            "y_offset": 0.0,
            "yaw_offset_deg": 0.0,
            "collider": "None",
            "sockets": {},
            "animations": {}
        });
        assert_eq!(active_humanoid_template(&glb_record), None);
        apply_humanoid_template(&mut glb_record, HumanoidTemplate::FemaleBrute)?;
        let switched: ModelAssetDef = serde_json::from_value(glb_record.clone())?;
        assert!(switched.glb_path.is_empty());
        assert_eq!(
            active_humanoid_template(&glb_record),
            Some(HumanoidTemplate::FemaleBrute)
        );
        assert!(!matches!(switched.collider, ColliderSpec::None));

        // 2. Switching template on an existing biped preserves seed and attachments.
        let mut model = switched;
        if let Some(ProceduralModelSpec::Actor(ref mut actor)) = model.procedural {
            actor.seed = 777;
            actor.attachments.push(ActorAttachment::Pauldrons {
                scale: 1.2,
                material: acrux_domain::procedural::MaterialSlot::Primary,
            });
        }
        let mut customized = serde_json::to_value(&model)?;
        apply_humanoid_template(&mut customized, HumanoidTemplate::MaleShort)?;
        let updated: ModelAssetDef = serde_json::from_value(customized.clone())?;
        assert_eq!(
            active_humanoid_template(&customized),
            Some(HumanoidTemplate::MaleShort)
        );
        let Some(ProceduralModelSpec::Actor(actor)) = updated.procedural else {
            return Err("expected actor spec".into());
        };
        assert_eq!(actor.seed, 777);
        assert_eq!(actor.attachments.len(), 1);
        Ok(())
    }

    #[test]
    fn test_apply_procedural_kind_switches_across_all_kinds()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut record = new_from_humanoid_template(HumanoidTemplate::FemaleRegular)?;
        for kind in ProceduralModelSpec::KIND_NAMES {
            apply_procedural_kind(&mut record, kind)?;
            assert_eq!(active_procedural_kind(&record), Some(kind));
            let model: ModelAssetDef = serde_json::from_value(record.clone())?;
            let Some(ModelVisualSource::Procedural(spec)) = model.visual_source() else {
                return Err(format!("expected procedural for {kind}").into());
            };
            spec.validate()?;
        }
        assert!(apply_procedural_kind(&mut record, "Invalid").is_err());
        Ok(())
    }
}
