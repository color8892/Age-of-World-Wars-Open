use crate::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::leader_group;

use crate::testkit::script;

/// A recruited commander of GER with at least one trait.
fn commander(w: &World, c: u16) -> Option<(u32, String, String)> {
    let data = &*w.people.character_data;
    w.people.characters[c as usize].iter().find_map(|id| {
        let &ch = data.by_id.get(id)?;
        let t = data.characters[ch as usize].leader.as_ref()?.traits.first()?.clone();
        Some((ch, id.clone(), t))
    })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unit_leader_traits_can_be_added_and_removed_and_has_trait_follows() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let (ch, id, own) = commander(&w, ger).expect("a German commander with a trait");
    let has = |w: &World, t: &str| crate::script::conditions::trigger(w, &script(&format!("{id} = {{ has_trait = {t} }}")), ger);
    assert_eq!(has(&w, &own), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_unit_leader_trait = {own} }}")), ger);
    assert_eq!(has(&w, &own), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_unit_leader_trait = {own} }}")), ger);
    assert_eq!(has(&w, &own), Some(true), "adding it back cancels the removal");
    assert!(w.people.traits_removed.is_empty() && w.people.traits_added.is_empty(), "no leftovers");
    assert_eq!(has(&w, "probe_trait"), Some(false));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ add_trait = {{ trait = probe_trait }} }}")), ger);
    assert_eq!(has(&w, "probe_trait"), Some(true));
    assert!(aoww_core::testkit::scenarios::unit_leader_has_trait(&w, ch, "probe_trait"));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("{id} = {{ remove_trait = {{ trait = probe_trait }} }}")), ger);
    assert_eq!(has(&w, "probe_trait"), Some(false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn an_advisor_trait_changes_the_modifiers_of_the_advisor_the_country_holds() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    // An advisor character with an advisor role.
    let cd = w.people.character_data.clone();
    let (ch, token, slot) = cd
        .characters
        .iter()
        .enumerate()
        .find_map(|(i, c)| {
            let a = c.advisors.first()?;
            w.people.characters[ger as usize].contains(&c.id).then(|| (i as u32, a.token.clone(), a.slot.clone()))
        })
        .expect("a recruited German advisor");
    let id = cd.characters[ch as usize].id.clone();
    w.politics.ideas[ger as usize].retain(|i| *i != token);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, ger);
    let base = w.countries.country_mods[ger as usize].stability;
    // Not held: the change is kept, the country is unchanged.
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ add_trait = {{ trait = popular_figurehead slot = {slot} }} }}")),
        ger,
    );
    assert_eq!(w.countries.country_mods[ger as usize].stability, base);
    // Held: the added trait's modifier (+15% stability) applies.
    w.politics.ideas[ger as usize].push(token.clone());
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, ger);
    let held = w.countries.country_mods[ger as usize].stability;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ remove_trait = {{ trait = popular_figurehead slot = {slot} }} }}")),
        ger,
    );
    assert!((held - w.countries.country_mods[ger as usize].stability - 0.15).abs() < 1e-6, "removing it takes the 15% away again");
    // An unknown role is refused and changes nothing.
    let before = (w.people.traits_added.clone(), w.people.traits_removed.clone());
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ add_trait = {{ trait = popular_figurehead slot = no_such_slot }} }}")),
        ger,
    );
    assert_eq!((w.people.traits_added.clone(), w.people.traits_removed.clone()), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_country_leader_trait_by_ideology_goes_on_that_leaders_entry() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let leader = w.people.country_leaders[ger as usize].clone().expect("Germany has a leader");
    let id = leader.character.clone();
    assert!(w.people.character_data.by_id.contains_key(&id));
    let group = leader_group(&w, ger).to_owned();
    let before = w.countries.country_mods[ger as usize].stability;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ add_trait = {{ trait = popular_figurehead ideology = {group} }} }}")),
        ger,
    );
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), ger), Some(true));
    assert!((w.countries.country_mods[ger as usize].stability - before - 0.15).abs() < 1e-6);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ remove_trait = {{ trait = popular_figurehead ideology = {group} }} }}")),
        ger,
    );
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_leader_with_trait = popular_figurehead"), ger), Some(false));
}
