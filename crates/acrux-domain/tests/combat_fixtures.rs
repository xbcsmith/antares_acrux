//! The authored combat fixtures load and cross-reference each other.

use acrux_domain::combat::monster::MonsterDatabase;
use acrux_domain::conditions::ConditionDatabase;
use acrux_domain::magic::{SpellDatabase, SpellEffect};

#[test]
fn test_combat_fixtures_load_and_references_resolve() -> Result<(), Box<dyn std::error::Error>> {
    let read = |name: &str| {
        std::fs::read_to_string(format!(
            "{}/../../data/test_campaign/data/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
    };
    let conditions = ConditionDatabase::from_ron_str(&read("conditions.ron")?)?;
    let spells = SpellDatabase::from_ron_str(&read("spells.ron")?)?;
    let monsters = MonsterDatabase::from_ron_str(&read("monsters.ron")?)?;

    let mut referenced = Vec::new();
    for effect in spells.iter().flat_map(|spell| &spell.effects) {
        if let SpellEffect::ApplyCondition { condition_id, .. }
        | SpellEffect::CureCondition(condition_id) = effect
        {
            referenced.push(condition_id);
        }
    }
    for monster in monsters.iter() {
        referenced.extend(&monster.immune_conditions);
        referenced.extend(
            monster
                .attacks
                .iter()
                .filter_map(|a| a.on_hit.as_ref().map(|h| &h.condition_id)),
        );
    }
    for id in referenced {
        assert!(conditions.get(id).is_some(), "unknown condition {id}");
    }
    assert_eq!(monsters.iter().count(), 2);
    Ok(())
}
