// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Drawing of the character creation and multiclass level-up wizards. Every
//! click records a [`ScreenAction`]; the view models decide what is allowed.

use super::creation::{
    ATTRIBUTES, CreationEdit, CreationStep, FeatRow, MAX_DESCRIPTION_CHARS, attribute_label,
    attribute_rows, feat_rows,
};
use super::draw_common::{DrawCtx, as_gate, gated_button, member_bar, notice_line};
use super::levelup::{levelup_members, levelup_view, member_feat_rows};
use super::state::ScreenAction;
use acrux_domain::character::Sex;
use acrux_domain::items::types::Alignment;
use bevy_egui::egui;

const WARN: egui::Color32 = egui::Color32::from_rgb(230, 190, 90);
const LABEL_WIDTH: f32 = 120.0;

fn edit(ctx: &DrawCtx<'_>, edit: CreationEdit) {
    ctx.act(ScreenAction::Creation(edit));
}

/// Draws the character creation wizard.
pub fn draw_creation(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let draft = &ctx.state.creation;
    ui.horizontal_wrapped(|ui| {
        for step in CreationStep::ALL {
            if step == draft.step {
                ui.strong(step.title());
            } else {
                ui.weak(step.title());
            }
        }
    });
    ui.separator();
    match draft.step {
        CreationStep::Name => {
            ui.label("What is the character called?");
            let mut name = draft.name.clone();
            if ui.text_edit_singleline(&mut name).changed() {
                edit(ctx, CreationEdit::SetName(name));
            }
            ui.add_space(6.0);
            ui.label("Sex:");
            ui.horizontal(|ui| {
                for sex in [Sex::Male, Sex::Female, Sex::Other] {
                    if ui.selectable_label(draft.sex == sex, sex.label()).clicked() {
                        edit(ctx, CreationEdit::SetSex(sex));
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(format!(
                "Description (optional, max {MAX_DESCRIPTION_CHARS} chars):"
            ));
            let mut description = draft.description.clone();
            if ui.text_edit_singleline(&mut description).changed() {
                edit(ctx, CreationEdit::SetDescription(description));
            }
        }
        CreationStep::Race => {
            for race in ctx.rules.races.iter() {
                let selected = draft.race.as_ref() == Some(&race.id);
                if ui.selectable_label(selected, &race.name).clicked() {
                    edit(ctx, CreationEdit::SetRace(race.id.clone()));
                }
                if selected && !race.description.is_empty() {
                    ui.weak(&race.description);
                }
            }
        }
        CreationStep::Class => {
            for class in ctx.rules.classes.iter() {
                let selected = draft.class.as_ref() == Some(&class.id);
                if ui
                    .selectable_label(selected, format!("{} (d{})", class.name, class.hit_die))
                    .clicked()
                {
                    edit(ctx, CreationEdit::SetClass(class.id.clone()));
                }
                if selected && !class.description.is_empty() {
                    ui.weak(&class.description);
                }
            }
        }
        CreationStep::Alignment => {
            for (alignment, label) in [
                (Alignment::Good, "Good"),
                (Alignment::Neutral, "Neutral"),
                (Alignment::Evil, "Evil"),
            ] {
                if ui
                    .selectable_label(draft.alignment == alignment, label)
                    .clicked()
                {
                    edit(ctx, CreationEdit::SetAlignment(alignment));
                }
            }
        }
        CreationStep::Attributes => {
            let race = draft.race.as_ref().and_then(|r| ctx.rules.races.get(r));
            ui.strong(format!(
                "Points remaining: {} / {}",
                draft.points_remaining(),
                super::creation::CreationDraft::rules().budget
            ));
            for (index, row) in attribute_rows(draft, race).iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [LABEL_WIDTH, 18.0],
                        egui::Label::new(attribute_label(ATTRIBUTES[index])),
                    );
                    if ui
                        .add_enabled(row.can_decrease, egui::Button::new("-"))
                        .clicked()
                    {
                        edit(ctx, CreationEdit::Adjust(index, false));
                    }
                    ui.label(format!("{:>2}", row.score));
                    if ui
                        .add_enabled(row.can_increase, egui::Button::new("+"))
                        .clicked()
                    {
                        edit(ctx, CreationEdit::Adjust(index, true));
                    }
                    ui.weak(format!("cost {}", row.cost));
                    if row.race_modifier != 0 {
                        ui.label(format!(
                            "race {:+} = {}",
                            row.race_modifier, row.final_score
                        ));
                    }
                });
            }
        }
        CreationStep::Feat => draw_feat_pick(
            ui,
            &feat_rows(draft, ctx.rules),
            |feat| {
                edit(ctx, CreationEdit::SetFeat(feat));
            },
            draft.feat.as_ref(),
        ),
        CreationStep::Confirm => {
            let name_of = |id: &Option<acrux_domain::types::ContentId>, race: bool| {
                id.as_ref().map_or_else(
                    || "-".to_string(),
                    |id| {
                        if race {
                            ctx.rules.races.get(id).map(|r| r.name.clone())
                        } else {
                            ctx.rules.classes.get(id).map(|c| c.name.clone())
                        }
                        .unwrap_or_else(|| id.to_string())
                    },
                )
            };
            ui.label(format!("Name: {}", draft.name.trim()));
            ui.label(format!("Sex: {}", draft.sex.label()));
            ui.label(format!("Race: {}", name_of(&draft.race, true)));
            ui.label(format!("Class: {}", name_of(&draft.class, false)));
            ui.label(format!("Alignment: {:?}", draft.alignment));
            if !draft.description.trim().is_empty() {
                ui.label(format!("Description: {}", draft.description.trim()));
            }
            let attrs: Vec<String> = ATTRIBUTES
                .iter()
                .zip(draft.scores)
                .map(|(attr, score)| format!("{} {score}", attribute_label(*attr)))
                .collect();
            ui.label(format!("Attributes: {}", attrs.join(", ")));
            ui.label(format!(
                "Feat: {}",
                draft.feat.as_ref().map_or("none".to_string(), |f| ctx
                    .rules
                    .feats
                    .get(f)
                    .map_or_else(|| f.to_string(), |d| d.name.clone()))
            ));
        }
    }
    ui.separator();
    if let Some(error) = draft.step_error() {
        ui.colored_label(WARN, error.to_string());
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(draft.step != CreationStep::Name, egui::Button::new("Back"))
            .clicked()
        {
            edit(ctx, CreationEdit::Back);
        }
        if draft.step == CreationStep::Confirm {
            let gate = if ctx.in_combat {
                Err("Not during combat")
            } else if draft.awaiting {
                Err("Creating...")
            } else {
                draft.step_error().map_or(Ok(()), |_| Err("Incomplete"))
            };
            if gated_button(ui, "Create character", gate) {
                ctx.act(ScreenAction::CreateCharacter);
            }
        } else {
            let gate = draft
                .step_error()
                .map_or(Ok(()), |_| Err("Finish this step"));
            if gated_button(ui, "Next", gate) {
                edit(ctx, CreationEdit::Next);
            }
        }
        if ui.button("Reset").clicked() {
            edit(ctx, CreationEdit::Reset);
        }
    });
    notice_line(ui, ctx);
}

/// A feat list with unmet prerequisites greyed and explained. `pick` is called
/// with the chosen feat, or `None` to clear.
fn draw_feat_pick(
    ui: &mut egui::Ui,
    rows: &[FeatRow],
    mut pick: impl FnMut(Option<acrux_domain::types::ContentId>),
    chosen: Option<&acrux_domain::types::ContentId>,
) {
    if rows.is_empty() {
        ui.weak("No feat slot is free or no feats are available.");
        return;
    }
    if ui.selectable_label(chosen.is_none(), "No feat").clicked() {
        pick(None);
    }
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            for row in rows {
                let selected = chosen == Some(&row.id);
                let response = ui.add_enabled(
                    row.selectable(),
                    egui::Button::selectable(selected, &row.name),
                );
                if response.clicked() {
                    pick(Some(row.id.clone()));
                }
                if !row.description.is_empty() {
                    ui.weak(&row.description);
                }
                if !row.selectable() {
                    ui.colored_label(WARN, format!("Requires: {}", row.unmet.join(", ")));
                }
            }
        });
}

/// Draws the multiclass level-up wizard for the acting member.
pub fn draw_levelup(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let ready = levelup_members(ctx.party, ctx.rules);
    if ready.is_empty()
        && ctx
            .party
            .members()
            .iter()
            .all(|m| member_feat_rows(m, ctx.rules).is_empty())
    {
        ui.label("Nobody has earned a level or has a free feat slot.");
        notice_line(ui, ctx);
        return;
    }
    member_bar(ui, ctx);
    let Some(member) = ctx.party.member(ctx.member()) else {
        return;
    };
    ui.separator();
    match levelup_view(member, ctx.rules) {
        Some(view) => {
            ui.strong(format!(
                "{} - level {} ({})",
                view.name, view.level, view.split
            ));
            ui.label("Choose the class to advance:");
            for choice in &view.choices {
                ui.horizontal(|ui| {
                    ui.add_sized([LABEL_WIDTH, 18.0], egui::Label::new(&choice.name));
                    let text = if choice.held_levels > 0 {
                        format!("Advance (level {})", choice.held_levels)
                    } else {
                        "Take new class".to_string()
                    };
                    if gated_button(ui, &text, as_gate(&choice.gate)) {
                        ctx.act(ScreenAction::LevelUp {
                            member: view.member,
                            class_id: choice.class_id.clone(),
                        });
                    }
                    ui.weak(format!(
                        "{} (avg +{} HP), +{} SP",
                        choice.hit_die, choice.avg_hp, choice.sp_gain
                    ));
                    if let Some(requirement) = &choice.requirement {
                        ui.weak(format!("needs {requirement}"));
                    }
                    if let Err(reason) = &choice.gate {
                        ui.colored_label(WARN, reason);
                    }
                });
            }
        }
        None => {
            ui.weak("This member has not earned a level.");
        }
    }
    let feats = member_feat_rows(member, ctx.rules);
    if !feats.is_empty() {
        ui.separator();
        ui.strong("A feat slot is open");
        let uid = member.uid;
        draw_feat_pick(
            ui,
            &feats,
            |feat| {
                if let Some(feat_id) = feat {
                    ctx.act(ScreenAction::TakeFeat {
                        member: uid,
                        feat_id,
                    });
                }
            },
            None,
        );
    }
    notice_line(ui, ctx);
}
