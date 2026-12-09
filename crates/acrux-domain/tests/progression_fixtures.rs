//! Loads the example rule files and checks their cross references.

use acrux_domain::classes::ClassDatabase;
use acrux_domain::levels::LevelDatabase;
use acrux_domain::proficiency::ProficiencyDatabase;
use acrux_domain::races::RaceDatabase;
use acrux_domain::skills::SkillDatabase;
use std::path::Path;

#[test]
fn test_fixtures_load_and_cross_reference() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
    let classes = ClassDatabase::load_from_file(&dir.join("classes.ron"))?;
    let races = RaceDatabase::load_from_file(&dir.join("races.ron"))?;
    let proficiencies = ProficiencyDatabase::load_from_file(&dir.join("proficiencies.ron"))?;
    let skills = SkillDatabase::load_from_file(&dir.join("skills.ron"))?;
    let levels = LevelDatabase::load_from_file(&dir.join("levels.ron"))?;
    assert_eq!(classes.len(), 6);
    let all_proficiencies = classes
        .iter()
        .flat_map(|c| &c.proficiencies)
        .chain(races.iter().flat_map(|r| &r.proficiencies));
    for id in all_proficiencies {
        assert!(proficiencies.get(id).is_some(), "{id}");
    }
    let grants = classes
        .iter()
        .flat_map(|c| &c.skill_grants)
        .chain(races.iter().flat_map(|r| &r.skill_grants));
    for grant in grants {
        assert!(skills.get(&grant.skill_id).is_some(), "{}", grant.skill_id);
    }
    assert!(classes.iter().all(|c| levels.get(&c.id).is_some()));
    Ok(())
}
