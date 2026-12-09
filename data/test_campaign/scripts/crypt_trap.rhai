// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the crypt trigger `dart_trap_plate` (OnTriggerEnter).
// A one-shot trap: a perception check spots it, otherwise the stepping party
// member is poisoned. The `crypt_dart_trap_sprung` flag keeps it from firing
// twice.

fn on_trigger_enter(ctx, event) {
    if ctx.get_flag("crypt_dart_trap_sprung") {
        return;
    }
    ctx.set_flag("crypt_dart_trap_sprung", true);
    ctx.bark("Trap", "A pressure plate clicks underfoot.");

    if ctx.roll_skill_check("perception", 12) {
        ctx.bark("Trap", "Sharp eyes spot the dart nozzles in time. The darts clatter harmlessly.");
    } else {
        ctx.bark("Trap", "Poisoned darts hiss out of the wall!");
        ctx.apply_condition(event.other, "poisoned");
    }
}
