// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Multi-column layout helpers for the management screens.
//!
//! [`column_widths`] is the pure sizing rule; [`columns`] applies it with
//! `egui` `allocate_ui_with_layout` so each column gets its own scroll area
//! and the columns stay side by side whatever the window size.

use bevy_egui::egui;

/// Gap between columns in points.
pub const COLUMN_GAP: f32 = 8.0;

/// Splits `total` points among columns weighted by `weights`, leaving
/// [`COLUMN_GAP`] between them. Zero weights count as one so a column never
/// collapses.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::column_widths;
///
/// let widths = column_widths(408.0, &[1.0, 2.0]);
/// assert!((widths[0] - 133.333).abs() < 0.01);
/// assert!((widths[1] - 266.667).abs() < 0.01);
/// assert!(column_widths(100.0, &[]).is_empty());
/// ```
#[must_use]
pub fn column_widths(total: f32, weights: &[f32]) -> Vec<f32> {
    if weights.is_empty() {
        return Vec::new();
    }
    let weights: Vec<f32> = weights
        .iter()
        .map(|w| if *w > 0.0 { *w } else { 1.0 })
        .collect();
    let gaps = COLUMN_GAP * (weights.len() - 1) as f32;
    let usable = (total - gaps).max(0.0);
    let sum: f32 = weights.iter().sum();
    weights.iter().map(|w| usable * w / sum).collect()
}

/// Lays out one scrollable column per entry of `columns`, sized by weight.
///
/// Each closure draws into its own column; `id` keeps scroll positions apart.
pub fn columns(
    ui: &mut egui::Ui,
    id: &str,
    weights: &[f32],
    columns: &mut [&mut dyn FnMut(&mut egui::Ui)],
) {
    let height = ui.available_height().max(160.0);
    let widths = column_widths(ui.available_width(), weights);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = COLUMN_GAP;
        for (index, (width, draw)) in widths.into_iter().zip(columns.iter_mut()).enumerate() {
            ui.allocate_ui_with_layout(
                egui::vec2(width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    egui::ScrollArea::vertical()
                        .id_salt((id, index))
                        // Shrink to the column's width, never its height.
                        .auto_shrink([true, false])
                        .max_height(height)
                        .show(ui, |ui| draw(ui));
                },
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_column_widths_with_various_weights_fill_space_minus_gaps() {
        let cases: [(f32, &[f32]); 4] = [
            (408.0, &[1.0, 2.0]),
            (100.0, &[1.0]),
            (20.0, &[1.0, 1.0, 1.0]),
            (300.0, &[0.0, 3.0]),
        ];
        for (total, weights) in cases {
            let widths = column_widths(total, weights);
            let gaps = COLUMN_GAP * (weights.len() - 1) as f32;
            let sum: f32 = widths.iter().sum();
            assert!(
                (sum - (total - gaps).max(0.0)).abs() < 1e-3,
                "{total} {weights:?}"
            );
            assert!(widths.iter().all(|w| *w >= 0.0));
        }
    }
}
