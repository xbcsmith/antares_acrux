// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the meadow area (OnAreaEnter). Greets the party on the first visit
// only, guarded by a story flag.

fn on_area_enter(ctx, event) {
    if ctx.get_flag("meadow_welcomed") {
        return;
    }
    ctx.set_flag("meadow_welcomed", true);
    ctx.bark("Narrator", "Wind stirs the long grass of the meadow.");
}
