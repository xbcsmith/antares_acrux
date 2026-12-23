// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless tests of the audio mix and playback decisions.

use super::*;
use acrux_domain::config::AudioConfig;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::{PartyDefinition, PartyMemberDef};
use acrux_domain::types::WorldPos;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sdk::ContentDatabase;
use acrux_sim::FlatGround;
use std::path::Path;
use std::time::Duration;

fn id(value: &str) -> ContentId {
    let Ok(id) = ContentId::new(value) else {
        panic!("valid content id: {value}");
    };
    id
}

fn clip(name: &str, bus: AudioBus) -> AudioClipDef {
    AudioClipDef {
        id: id(name),
        path: format!("assets/audio/{name}.wav"),
        bus,
        volume: 0.5,
        looping: false,
    }
}

/// The test campaign with a controlled manifest and its starting area loaded.
fn campaign() -> ActiveCampaign {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let Ok(mut database) = ContentDatabase::load_campaign(&root) else {
        panic!("test campaign loads");
    };
    database.audio = AudioManifest {
        clips: vec![
            clip("theme", AudioBus::Music),
            clip("dirge", AudioBus::Music),
            clip("wind", AudioBus::Ambient),
            clip("ui_click", AudioBus::Ui),
            clip(CUE_LEAD_SWITCH, AudioBus::Sfx),
            clip(CUE_BLOCKED, AudioBus::Sfx),
            clip(CUE_FOOTSTEP, AudioBus::Sfx),
        ],
    };
    let Ok(mut campaign) = ActiveCampaign::new(database, None, None) else {
        panic!("starting area exists");
    };
    campaign.loaded_area_id = Some(campaign.active_area_id.clone());
    campaign
}

fn set_loops(app: &mut App, music: Option<&str>, ambience: Option<&str>) {
    let mut campaign = app.world_mut().resource_mut::<ActiveCampaign>();
    let area_id = campaign.active_area_id.clone();
    let Some(area) = campaign.database.areas.get_mut(&area_id) else {
        panic!("active area exists");
    };
    area.music = music.map(id);
    area.ambience = ambience.map(id);
}

fn app() -> App {
    let mut app = App::new();
    app.insert_resource(campaign()).add_plugins(AudioPlugin);
    set_loops(&mut app, Some("theme"), Some("wind"));
    app
}

fn loops(app: &mut App) -> Vec<(Entity, String, LoopVoice, f32)> {
    let world = app.world_mut();
    let mut found: Vec<_> = world
        .query::<(Entity, &AudioVoice, &LoopVoice)>()
        .iter(world)
        .map(|(e, v, l)| (e, v.id.as_str().to_string(), *l, v.volume))
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

fn one_shots(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut found: Vec<_> = world
        .query_filtered::<&AudioVoice, With<OneShotVoice>>()
        .iter(world)
        .map(|v| v.id.as_str().to_string())
        .collect();
    found.sort();
    found
}

fn advance_clock(app: &mut App, secs: f32) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs_f32(secs));
    app.update();
}

#[test]
fn test_effective_volume_multiplies_master_bus_and_clip() {
    let config = AudioConfig {
        master_volume: 0.5,
        music_volume: 0.8,
        ambient_volume: 0.6,
        sfx_volume: 0.4,
        ui_volume: 0.2,
    };
    for (bus, bus_level) in [
        (AudioBus::Music, 0.8),
        (AudioBus::Ambient, 0.6),
        (AudioBus::Sfx, 0.4),
        (AudioBus::Ui, 0.2),
    ] {
        let volume = effective_volume(&config, bus, 0.5);
        assert!((volume - 0.5 * bus_level * 0.5).abs() < 1e-6, "{bus:?}");
    }
    assert_eq!(effective_volume(&config, AudioBus::Sfx, f32::NAN), 0.0);
    assert!((effective_volume(&config, AudioBus::Sfx, 9.0) - 0.2).abs() < 1e-6);
}

#[test]
fn test_cue_for_event_maps_every_audible_event() {
    let uid = EntityUid::new();
    let interacted = |kind| GameEvent::Interacted {
        actor_uid: uid,
        target_uid: uid,
        kind,
        name: "thing".into(),
    };
    let cases = [
        (GameEvent::LeadChanged { entity_uid: uid }, "lead_switch"),
        (
            GameEvent::MoveOrdered {
                target: WorldPos::from_xyz(0.0, 0.0, 0.0),
            },
            "move_order",
        ),
        (GameEvent::MovementBlocked { entity_uid: uid }, "blocked"),
        (GameEvent::CommandRejected { reason: "x".into() }, "blocked"),
        (interacted(InteractableKind::Npc), "interact_npc"),
        (interacted(InteractableKind::Monster), "interact_monster"),
        (interacted(InteractableKind::Door), "interact_door"),
        (
            interacted(InteractableKind::Container),
            "interact_container",
        ),
        (interacted(InteractableKind::GroundItem), "interact_item"),
    ];
    for (event, expected) in cases {
        assert_eq!(cue_for_event(&event), Some(expected));
    }
    assert_eq!(
        cue_for_event(&GameEvent::InteractionCancelled { target_uid: uid }),
        None
    );
}

#[test]
fn test_area_loops_start_once_and_survive_further_updates() {
    let mut app = app();
    app.update();
    let first = loops(&mut app);
    app.update();
    let second = loops(&mut app);

    let names: Vec<_> = first.iter().map(|l| l.1.as_str()).collect();
    assert_eq!(names, ["theme", "wind"]);
    assert_eq!(first[0].2.channel, LoopChannel::Music);
    assert_eq!(first[1].2.channel, LoopChannel::Ambience);
    assert_eq!(
        first.iter().map(|l| l.0).collect::<Vec<_>>(),
        second.iter().map(|l| l.0).collect::<Vec<_>>()
    );
}

#[test]
fn test_area_change_replaces_music_and_keeps_shared_ambience() {
    let mut app = app();
    app.update();
    let before = loops(&mut app);

    set_loops(&mut app, Some("dirge"), Some("wind"));
    app.update();
    let after = loops(&mut app);

    let names: Vec<_> = after.iter().map(|l| l.1.as_str()).collect();
    assert_eq!(names, ["dirge", "wind"]);
    assert_eq!(after[1].0, before[1].0, "ambience must not restart");

    set_loops(&mut app, None, None);
    app.update();
    assert!(loops(&mut app).is_empty());
}

#[test]
fn test_area_change_cross_fades_and_revives_returning_loop() {
    let mut app = app();
    app.init_resource::<Time>();
    for _ in 0..12 {
        advance_clock(&mut app, 0.1);
    }
    let original = loops(&mut app);
    assert_eq!(original[0].2.gain, 1.0);

    set_loops(&mut app, Some("dirge"), Some("wind"));
    advance_clock(&mut app, 0.1);
    let fading = loops(&mut app);
    let names: Vec<_> = fading.iter().map(|l| l.1.as_str()).collect();
    assert_eq!(names, ["dirge", "theme", "wind"]);
    assert!(fading[1].2.stopping && fading[1].3 < original[0].3);
    assert!(!fading[0].2.stopping && fading[0].3 > 0.0);

    set_loops(&mut app, Some("theme"), Some("wind"));
    for _ in 0..12 {
        advance_clock(&mut app, 0.1);
    }
    let revived = loops(&mut app);
    assert_eq!(revived.len(), 2);
    assert_eq!(revived[0].0, original[0].0);
}

#[test]
fn test_volume_settings_apply_live() {
    let mut app = app();
    app.update();
    let audio = app.world().resource::<ClientSettings>().0.audio;
    let expected = effective_volume(&audio, AudioBus::Music, 0.5);
    assert!((loops(&mut app)[0].3 - expected).abs() < 1e-6);

    app.world_mut()
        .resource_mut::<ClientSettings>()
        .0
        .audio
        .master_volume = 0.0;
    app.update();
    assert!(loops(&mut app).iter().all(|l| l.3 == 0.0));
}

#[test]
fn test_events_and_requests_spawn_one_shots_once_per_frame() {
    let mut app = app();
    let uid = EntityUid::new();
    let world = app.world_mut();
    world.write_message(SimEvent(GameEvent::LeadChanged { entity_uid: uid }));
    world.write_message(SimEvent(GameEvent::MovementBlocked { entity_uid: uid }));
    world.write_message(SimEvent(GameEvent::MovementBlocked { entity_uid: uid }));
    world.write_message(PlayAudioCue(id("ui_click")));
    app.update();

    assert_eq!(one_shots(&mut app), ["blocked", "lead_switch", "ui_click"]);
}

#[test]
fn test_unknown_ids_are_recorded_and_ignored() {
    let mut app = app();
    set_loops(&mut app, Some("missing_music"), Some("wind"));
    app.world_mut()
        .write_message(PlayAudioCue(id("missing_cue")));
    app.update();
    app.update();

    assert!(one_shots(&mut app).is_empty());
    assert_eq!(loops(&mut app).len(), 1);
    let unknown = &app.world().resource::<UnknownAudioIds>().0;
    assert_eq!(unknown.len(), 2);
}

#[test]
fn test_one_shots_are_capped_and_expire_without_a_device() {
    let mut app = app();
    app.init_resource::<Time>();
    for _ in 0..MAX_ONE_SHOTS + 4 {
        app.world_mut().write_message(PlayAudioCue(id("ui_click")));
        app.update();
    }
    assert_eq!(one_shots(&mut app).len(), MAX_ONE_SHOTS);

    advance_clock(&mut app, UNPLAYED_ONE_SHOT_SECS);
    assert!(one_shots(&mut app).is_empty());
}

#[test]
fn test_asset_server_without_audio_asset_type_does_not_panic() {
    let mut app = App::new();
    app.add_plugins((
        bevy::app::TaskPoolPlugin::default(),
        bevy::asset::AssetPlugin::default(),
    ))
    .insert_resource(campaign())
    .add_plugins(AudioPlugin);
    set_loops(&mut app, Some("theme"), None);
    app.world_mut().write_message(PlayAudioCue(id("ui_click")));
    app.update();

    assert_eq!(loops(&mut app).len(), 1);
    assert_eq!(one_shots(&mut app), ["ui_click"]);
}

#[test]
fn test_registered_audio_assets_get_playback_components() {
    let mut app = App::new();
    app.add_plugins((
        bevy::app::TaskPoolPlugin::default(),
        bevy::asset::AssetPlugin::default(),
    ))
    .init_asset::<AudioSource>()
    .insert_resource(campaign())
    .add_plugins(AudioPlugin);
    set_loops(&mut app, Some("theme"), None);
    app.world_mut().write_message(PlayAudioCue(id("ui_click")));
    app.update();

    let world = app.world_mut();
    let mut players = world.query::<(&AudioVoice, &AudioPlayer, &PlaybackSettings)>();
    let mut seen = 0;
    for (voice, _, playback) in players.iter(world) {
        assert_eq!(playback.volume, Volume::Linear(voice.volume));
        let looping = matches!(playback.mode, bevy::audio::PlaybackMode::Loop);
        assert_eq!(looping, voice.id.as_str() == "theme");
        seen += 1;
    }
    assert_eq!(seen, 2);
}

#[test]
fn test_footsteps_sound_only_while_the_lead_moves() {
    let mut app = app();
    app.init_resource::<Time>();
    let party = PartyDefinition {
        recruits: Vec::new(),
        members: vec![PartyMemberDef {
            id: id("hero"),
            name: "Hero".into(),
            model_id: id("hero_knight"),
            max_hp: 10,
            portrait_color: [1.0; 3],
            equipment: BTreeMap::new(),
            stealth_modifier: 0,
            class_id: None,
            race_id: None,
            stats: None,
            starting_items: Vec::new(),
            known_spells: Vec::new(),
            in_party: true,
            sex: Default::default(),
            alignment: Default::default(),
            portrait_path: None,
            description: String::new(),
            lore_file: None,
            lore: None,
            starting_gold: 0,
            starting_gems: 0,
        }],
    };
    let spawned = app
        .world_mut()
        .resource_mut::<GameSession>()
        .0
        .spawn_party(&party, WorldPos::from_xyz(0.0, 0.0, 0.0), 0.0, &FlatGround)
        .is_ok();
    assert!(spawned);

    let step = |app: &mut App, command: Option<GameCommand>| {
        let session = &mut app.world_mut().resource_mut::<GameSession>().0;
        if let Some(command) = command {
            session.step(command);
        }
        session.step(GameCommand::Advance { delta_secs: 0.1 });
        advance_clock(app, 0.1);
    };

    for _ in 0..10 {
        step(&mut app, None);
    }
    assert!(one_shots(&mut app).is_empty());

    step(
        &mut app,
        Some(GameCommand::SteerLead {
            direction: [0.0, 1.0],
            run: false,
        }),
    );
    for _ in 0..10 {
        step(&mut app, None);
    }
    let steps = one_shots(&mut app);
    assert!(steps.len() >= 2 && steps.len() <= 3, "{steps:?}");
    assert!(steps.iter().all(|s| s == CUE_FOOTSTEP));
}
