// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the interactable `foyer_lever` (OnUsed).
// Lever puzzle: pulling it once records a flag and unlocks `sealed_door`.

fn on_used(ctx, event) {
    if ctx.get_flag("crypt_lever_pulled") {
        ctx.bark("Lever", "The lever is already down.");
        return;
    }
    ctx.set_flag("crypt_lever_pulled", true);
    ctx.set_door_locked("sealed_door", false);
    ctx.bark("Lever", "Stone grinds somewhere to the north. The sealed door has unlocked.");
}
