// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the crypt area (OnAreaEnter). Hints at the lever puzzle every time
// the sealed door is still locked.

fn on_area_enter(ctx, event) {
    ctx.set_flag("crypt_visited", true);
    if !ctx.get_flag("crypt_lever_pulled") {
        ctx.bark("Narrator", "A rusted lever juts from the foyer wall. The northern door is sealed.");
    }
}
