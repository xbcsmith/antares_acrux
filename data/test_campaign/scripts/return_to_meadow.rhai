// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Bound to the crypt trigger `crypt_exit_trigger` (OnTriggerEnter).
// Demonstrates the return transition; the arrival waypoint sits clear of the
// meadow's own entrance trigger so the party does not bounce back.

fn on_trigger_enter(ctx, event) {
    ctx.transition_area("outdoor_meadow", "crypt_return");
}
