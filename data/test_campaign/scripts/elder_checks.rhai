// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Called from the `elder_greeting` dialogue.
// `has_pulled_lever` is a DialogueCondition::Script (takes ctx, returns bool).
// `reward` is a DialogueAction::Script (takes ctx).

fn has_pulled_lever(ctx) {
    ctx.get_flag("crypt_lever_pulled") && !ctx.get_flag("elder_lever_rewarded")
}

fn reward(ctx) {
    ctx.set_flag("elder_lever_rewarded", true);
    ctx.give_gold(25);
}
