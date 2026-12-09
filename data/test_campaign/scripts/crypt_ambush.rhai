// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the crypt trigger `ambush_alcove` (OnTriggerEnter).
// Ambush: a goblin leaps out of the alcove at the `ambush_point` waypoint and
// combat begins. Fires once, guarded by a flag.

fn on_trigger_enter(ctx, event) {
    if ctx.get_flag("crypt_ambush_sprung") {
        return;
    }
    ctx.set_flag("crypt_ambush_sprung", true);
    ctx.spawn_actor("goblin", "ambush_point", "ambush_goblin");
    ctx.bark("Goblin", "Fresh meat for the crypt!");
    ctx.start_combat();
}
