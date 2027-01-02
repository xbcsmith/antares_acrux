// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Drawing code for the Auto Journal screen (Quests, Chronicle, and Notes).

use super::draw_common::{DrawCtx, notice_line};
use super::layout::columns;
use super::state::ScreenAction;
use super::view_journal::{
    ChronicleFilter, JournalTab, QuestFilter, chronicle_rows, note_rows, quest_detail, quest_rows,
};
use bevy_egui::egui;

/// Renders the Auto Journal screen inside the `Journal` window.
pub fn draw_journal(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let mut search = ctx.state.journal_search.clone();
    ui.horizontal(|ui| {
        for (tab, label) in [
            (JournalTab::Quests, "Quests"),
            (JournalTab::Chronicle, "Chronicle"),
            (JournalTab::Notes, "Notes"),
        ] {
            if ui
                .selectable_label(ctx.state.journal_tab == tab, label)
                .clicked()
            {
                ctx.act(ScreenAction::JournalTab(tab));
            }
        }
        ui.separator();
        ui.label("Search:");
        if ui
            .add(egui::TextEdit::singleline(&mut search).desired_width(220.0))
            .changed()
        {
            ctx.act(ScreenAction::JournalSearch(search));
        }
    });
    ui.separator();

    match ctx.state.journal_tab {
        JournalTab::Quests => draw_quests_tab(ui, ctx),
        JournalTab::Chronicle => draw_chronicle_tab(ui, ctx),
        JournalTab::Notes => draw_notes_tab(ui, ctx),
    }

    notice_line(ui, ctx);
}

fn draw_quests_tab(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let rows = quest_rows(
        ctx.quest_log,
        ctx.journal,
        ctx.rules,
        ctx.state.journal_quest_filter,
        &ctx.state.journal_search,
    );
    let selected_id = ctx
        .state
        .selected_quest
        .clone()
        .filter(|id| rows.iter().any(|r| &r.quest_id == id))
        .or_else(|| rows.first().map(|r| r.quest_id.clone()));

    let mut left = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            for (filter, label) in [
                (QuestFilter::Active, "Active"),
                (QuestFilter::Completed, "Completed"),
            ] {
                if ui
                    .selectable_label(ctx.state.journal_quest_filter == filter, label)
                    .clicked()
                {
                    ctx.act(ScreenAction::JournalQuestFilter(filter));
                }
            }
        });
        ui.separator();
        if rows.is_empty() {
            ui.label("No matching quests.");
            return;
        }
        for row in &rows {
            let prefix = if row.tracked { "* " } else { "" };
            let tag = if row.main_quest { "[Main] " } else { "" };
            let text = format!("{prefix}{tag}{} ({})", row.name, row.stage_name);
            let is_selected = selected_id.as_ref() == Some(&row.quest_id);
            if ui.selectable_label(is_selected, text).clicked() {
                ctx.act(ScreenAction::SelectQuest(row.quest_id.clone()));
            }
        }
    };

    let mut right = |ui: &mut egui::Ui| {
        let Some(ref qid) = selected_id else {
            ui.label("Select a quest to view its details.");
            return;
        };
        let Some(detail) = quest_detail(qid, ctx.quest_log, ctx.journal, ctx.rules, ctx.area_names)
        else {
            ui.label("Quest details unavailable.");
            return;
        };

        ui.horizontal(|ui| {
            ui.heading(&detail.name);
            if detail.main_quest {
                ui.label(egui::RichText::new("[Main Quest]").strong());
            }
        });
        ui.horizontal(|ui| {
            if !detail.completed {
                let track_label = if detail.tracked {
                    "Untrack"
                } else {
                    "Track Quest"
                };
                if ui.button(track_label).clicked() {
                    let next = if detail.tracked {
                        None
                    } else {
                        Some(detail.quest_id.clone())
                    };
                    ctx.act(ScreenAction::TrackQuest(next));
                }
            }
            if let Some((area_id, position)) = detail.objective_map_target
                && ui.button("Show on Map").clicked()
            {
                ctx.act(ScreenAction::FocusAutomapOn { area_id, position });
            }
        });
        ui.separator();

        if !detail.summary.is_empty() {
            ui.label(&detail.summary);
            ui.add_space(6.0);
        }

        if !detail.objectives.is_empty() {
            ui.strong("Objectives");
            for obj in &detail.objectives {
                let mark = if obj.completed { "[x]" } else { "[ ]" };
                ui.label(format!("{mark} {}", obj.label));
            }
            ui.add_space(6.0);
        }

        if !detail.stage_descriptions.is_empty() {
            ui.strong("Journal");
            for (stage_name, desc) in &detail.stage_descriptions {
                ui.label(egui::RichText::new(stage_name).strong());
                if !desc.is_empty() {
                    ui.label(desc);
                }
            }
            ui.add_space(6.0);
        }

        if !detail.rewards.is_empty() {
            ui.strong("Rewards");
            for reward in &detail.rewards {
                ui.label(format!("- {reward}"));
            }
        }
    };

    columns(
        ui,
        "journal_quests",
        &[0.38, 0.62],
        &mut [&mut left, &mut right],
    );
}

fn draw_chronicle_tab(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let rows = chronicle_rows(
        ctx.journal,
        ctx.rules,
        ctx.state.journal_chronicle_filter,
        &ctx.state.journal_search,
    );
    let selected_id = ctx
        .state
        .selected_journal_entry
        .filter(|id| rows.iter().any(|r| &r.id == id))
        .or_else(|| rows.first().map(|r| r.id));

    let mut left = |ui: &mut egui::Ui| {
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (ChronicleFilter::All, "All"),
                (ChronicleFilter::Exploration, "Exploration"),
                (ChronicleFilter::People, "People"),
                (ChronicleFilter::Lore, "Lore"),
            ] {
                if ui
                    .selectable_label(ctx.state.journal_chronicle_filter == filter, label)
                    .clicked()
                {
                    ctx.act(ScreenAction::JournalChronicleFilter(filter));
                }
            }
        });
        ui.separator();
        if rows.is_empty() {
            ui.label("No chronicle entries yet.");
            return;
        }
        for row in &rows {
            let label = format!("{} - {}", row.date_stamp, row.title);
            let is_selected = selected_id == Some(row.id);
            if ui.selectable_label(is_selected, label).clicked() {
                ctx.act(ScreenAction::SelectJournalEntry(row.id));
            }
        }
    };

    let mut right = |ui: &mut egui::Ui| {
        let Some(entry) = selected_id.and_then(|id| rows.iter().find(|r| r.id == id)) else {
            ui.label("Select an entry to read.");
            return;
        };
        ui.heading(&entry.title);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(entry.category.label()).strong());
            if let Some(ref area) = entry.area_id {
                let area_label = ctx
                    .area_names
                    .get(area)
                    .map_or(area.as_str(), String::as_str);
                ui.label(format!("| Area: {area_label}"));
            }
            ui.label(format!("| {}", entry.date_stamp));
        });
        ui.separator();
        ui.label(&entry.body);
    };

    columns(
        ui,
        "journal_chronicle",
        &[0.38, 0.62],
        &mut [&mut left, &mut right],
    );
}

fn draw_notes_tab(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let rows = note_rows(ctx.journal, ctx.rules, &ctx.state.journal_search);

    let mut left = |ui: &mut egui::Ui| {
        if ui.button("+ New Note").clicked() {
            ctx.act(ScreenAction::NewJournalNote);
        }
        ui.separator();
        if rows.is_empty() {
            ui.label("No personal notes yet.");
            return;
        }
        for row in &rows {
            let is_selected = ctx.state.editing_note_id == Some(row.id);
            let label = format!("{} - {}", row.date_stamp, row.title);
            if ui.selectable_label(is_selected, label).clicked() {
                ctx.act(ScreenAction::SelectNoteForEdit {
                    id: row.id,
                    title: row.title.clone(),
                    body: row.body.clone(),
                });
            }
        }
    };

    let mut right = |ui: &mut egui::Ui| {
        let mut title = ctx.state.note_draft_title.clone();
        let mut body = ctx.state.note_draft_body.clone();
        ui.label("Title");
        if ui
            .add(egui::TextEdit::singleline(&mut title).desired_width(f32::INFINITY))
            .changed()
        {
            ctx.act(ScreenAction::SetNoteDraftTitle(title.clone()));
        }
        ui.add_space(6.0);
        ui.label("Notes");
        if ui
            .add(
                egui::TextEdit::multiline(&mut body)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12),
            )
            .changed()
        {
            ctx.act(ScreenAction::SetNoteDraftBody(body.clone()));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Save Note").clicked() {
                if let Some(id) = ctx.state.editing_note_id {
                    ctx.act(ScreenAction::EditJournalNote { id, title, body });
                } else {
                    ctx.act(ScreenAction::AddJournalNote {
                        title,
                        body,
                        area_id: ctx.current_area_id.cloned(),
                    });
                }
            }
            if let Some(id) = ctx.state.editing_note_id
                && ui.button("Delete Note").clicked()
            {
                ctx.act(ScreenAction::DeleteJournalNote(id));
            }
        });
    };

    columns(
        ui,
        "journal_notes",
        &[0.38, 0.62],
        &mut [&mut left, &mut right],
    );
}
