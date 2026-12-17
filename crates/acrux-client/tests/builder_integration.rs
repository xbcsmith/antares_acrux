// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A campaign made by the Campaign Builder, packaged and installed, loads and
//! plays in the client with "Playtest From Cursor" arguments.

use acrux_sdk::editor::playtest::Playtest;
use acrux_sdk::packager::CampaignPackager;
use acrux_sdk::{CampaignSpec, init_campaign};
use std::process::Command;

#[test]
fn test_playtest_of_new_builder_campaign_passes_headless_verification()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let campaign = dir.path().join("fresh");
    let spec = CampaignSpec {
        id: "fresh".to_string(),
        name: "Fresh".to_string(),
        author: "Tester".to_string(),
    };
    init_campaign(&campaign, &spec)?;
    let package = dir.path().join("fresh.tar.gz");
    let packager = CampaignPackager::default();
    packager.package(&campaign, &package)?;
    let installed = packager.install(&package, &dir.path().join("installed"))?;
    let request = Playtest {
        campaign: installed,
        area: "start".to_string(),
        spawn: [-4.0, 2.0, 3.0],
    };
    let output = Command::new(env!("CARGO_BIN_EXE_acrux-client"))
        .args(request.args())
        .arg("--headless-verify")
        .output()?;
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
