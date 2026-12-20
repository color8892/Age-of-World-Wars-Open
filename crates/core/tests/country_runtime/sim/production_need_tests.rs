use super::EquipmentType;
use super::production_shares;
use super::production_shares_for;

fn factories(shares: &[(EquipmentType, u32)], kind: EquipmentType) -> u32 {
    shares.iter().find(|s| s.0 == kind).map_or(0, |s| s.1)
}

#[test]
fn a_shortage_of_infantry_weapons_moves_factories_from_air_and_rail_to_the_army() {
    use EquipmentType::*;
    let even = production_shares_for(true, 30, [false; 3]);
    let short = production_shares_for(true, 30, [true, false, false]);
    assert_eq!(short.iter().map(|s| s.1).sum::<u32>(), 30, "no factory is created or lost");
    assert!(factories(&short, InfantryWeapons) > factories(&even, InfantryWeapons));
    for kind in [Fighter, Cas, Train] {
        assert!(factories(&short, kind) < factories(&even, kind), "{kind:?} gives way");
        assert!(factories(&short, kind) >= 1, "but keeps its line");
    }
    assert_eq!(production_shares_for(true, 30, [false; 3]), production_shares(true, 30), "no shortage changes nothing");
}

#[test]
fn shares_stay_complete_under_any_shortage() {
    for bits in 0..8u32 {
        let short = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0];
        for full_range in [false, true] {
            for mil in 1..=120 {
                assert_eq!(production_shares_for(full_range, mil, short).iter().map(|s| s.1).sum::<u32>(), mil);
            }
        }
    }
}
