// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the meadow trigger `crypt_entrance_trigger` (OnTriggerEnter).
// Demonstrates an area transition: the party descends into the crypt and
// arrives at its `crypt_entrance` waypoint.

fn on_trigger_enter(ctx, event) {
    ctx.bark("Narrator", "The stairs descend into the cold dark of the Sunken Crypt.");
    ctx.transition_area("dungeon_crypt", "crypt_entrance");
}
