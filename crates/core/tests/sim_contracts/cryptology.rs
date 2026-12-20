use aoww_core::ideas_data::IdeaDef;
use aoww_core::intelligence::{IntelData, UpgradeDef};
use aoww_core::sim::cryptology::tick_ciphers;
use aoww_core::sim::{Agency, CountryId, WarMode};
use aoww_core::sim::{CipherAction, CipherProgress, World};
use aoww_core::testkit::{grid_data, grid_map};
use std::sync::Arc;

fn crypto_world() -> World {
    let mut data = grid_data(12, 6, &["GER", "FRA"], 2, 2);
    let mut intel = IntelData::default();
    // Upgrade 0: enables crypto department + grants decryption_power across 2 levels.
    intel.upgrades.push(UpgradeDef {
        level_modifiers: vec![
            [("crypto_department_enabled".into(), 1.0), ("decryption_power".into(), 5.0)].into(),
            [("decryption_power".into(), 10.0), ("decryption_factor".into(), 0.2)].into(),
        ],
        ..Default::default()
    });
    // Upgrade 1: encryption_defense / crypto_strength for target.
    intel.upgrades.push(UpgradeDef {
        level_modifiers: vec![[("crypto_strength".into(), 2.0)].into(), [("crypto_strength".into(), 1.0)].into()],
        ..Default::default()
    });
    data.intel_data = Arc::new(intel);
    data.idea_data.ideas.insert(
        "crypto_idea".into(),
        IdeaDef { modifiers: [("decryption_power_factor".into(), 0.3), ("crypto_strength".into(), 1.0)].into(), ..Default::default() },
    );
    let mut w = aoww_core::sim::new_world(Arc::new(grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.crypto_base_strength = 10;
    defines.crypto_strength_per_level = 5;
    defines.crypto_active_days = 3;
    w.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    w.people.agency[1] = Some(Agency { created: true, upgrades: vec![(1, 2)], ..Default::default() });
    w
}

#[test]
fn cipher_action_as_str_matches_expected_command_tokens() {
    assert_eq!(CipherAction::Start.as_str(), "start");
    assert_eq!(CipherAction::Stop.as_str(), "stop");
    assert_eq!(CipherAction::Activate.as_str(), "activate");
}

#[test]
fn agency_modifier_and_cipher_strength_combine_ideas_upgrades_and_encryption_factor() {
    let mut w = crypto_world();
    // GER (0) has upgrade 0 at level 1 -> decryption_power = 5.0, crypto_department_enabled = 1.0.
    assert!((aoww_core::sim::cryptology::agency_modifier(&w, CountryId(0), "decryption_power") - 5.0).abs() < 1e-6);
    assert!((aoww_core::sim::cryptology::agency_modifier(&w, CountryId(0), "crypto_department_enabled") - 1.0).abs() < 1e-6);

    // Uncreated agency does not contribute upgrade modifiers, only ideas.
    w.politics.ideas[0].push("crypto_idea".into());
    assert!((aoww_core::sim::cryptology::agency_modifier(&w, CountryId(0), "decryption_power_factor") - 0.3).abs() < 1e-6);
    w.people.agency[0].as_mut().unwrap().created = false;
    assert_eq!(aoww_core::sim::cryptology::agency_modifier(&w, CountryId(0), "decryption_power"), 0.0);
    assert!((aoww_core::sim::cryptology::agency_modifier(&w, CountryId(0), "crypto_strength") - 1.0).abs() < 1e-6);

    // FRA (1) has upgrade 1 at level 2 -> crypto_strength = 2 + 1 = 3 levels -> 10 + 3 * 5 = 25.
    assert_eq!(aoww_core::sim::cryptology::cipher_strength(&w, 1), 25);

    // encryption_factor scales cipher_strength and clamps negative (1 + factor) at 0.
    w.countries.country_mods[1].encryption_factor = 0.2;
    assert_eq!(aoww_core::sim::cryptology::cipher_strength(&w, 1), 30);
    w.countries.country_mods[1].encryption_factor = -1.5;
    assert_eq!(aoww_core::sim::cryptology::cipher_strength(&w, 1), 0);
}

#[test]
fn add_cipher_points_stores_half_points_caps_at_twice_strength_and_ignores_invalid() {
    let mut w = crypto_world();
    // Target strength = 25 -> threshold = 50 half-points.
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, 3.5);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 7);

    // Self, non-finite, non-positive, and dead targets are ignored.
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 0, 10.0);
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, f64::NAN);
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, 0.0);
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, -5.0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers.len(), 1);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 7);

    w.alive[1] = false;
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, 10.0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 7);
    w.alive[1] = true;

    // Clamps at 2 * cipher_strength(1) = 50.
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, 100.0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 50);
}

#[test]
fn cipher_command_enforces_gates_and_transitions_start_stop_activate() {
    let mut w = crypto_world();

    // Missing department upgrade blocks commands.
    w.people.agency[0].as_mut().unwrap().upgrades.clear();
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 1, "start").is_err());

    // Restore upgrade; invalid targets and unknown actions fail.
    w.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 0, "start").is_err());
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 1, "bogus").is_err());
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 1, "stop").is_err(), "cannot stop before starting");
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 1, "activate").is_err(), "cannot activate before breaking");

    // Start -> working = true; Stop -> working = false.
    assert_eq!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "start"), Ok(()));
    assert!(w.people.agency[0].as_ref().unwrap().ciphers[0].working);
    assert_eq!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "stop"), Ok(()));
    assert!(!w.people.agency[0].as_ref().unwrap().ciphers[0].working);

    // Reach threshold (50) and activate -> sets active_days = crypto_active_days (3) and stops working.
    aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "start").unwrap();
    aoww_core::sim::cryptology::add_cipher_points(&mut w, CountryId(0), 1, 25.0);
    assert_eq!(aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "activate"), Ok(()));
    let p = &w.people.agency[0].as_ref().unwrap().ciphers[0];
    assert_eq!(p.active_days, 3);
    assert!(!p.working);

    // Cannot re-activate while already active.
    assert!(aoww_core::sim::cryptology::can_cipher_command(&w, CountryId(0), 1, "activate").is_err());
}

#[test]
fn tick_ciphers_advances_peace_vs_war_handles_active_expiry_legacy_capture_and_dead_targets() {
    let mut w = crypto_world();
    // Upgrade 0 at level 2 -> decryption_power = 15, decryption_factor = 0.2 -> 15 * 1.2 = 18 per day at peace.
    w.people.agency[0].as_mut().unwrap().upgrades = vec![(0, 2)];
    aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "start").unwrap();

    // Peace tick: +18 points, ratio = 18 * 1000 / 50 = 360.
    tick_ciphers(&mut w);
    {
        let a = w.people.agency[0].as_ref().unwrap();
        assert_eq!(a.ciphers[0].points, 18);
        assert_eq!(a.ciphers[0].last_ratio, 360);
        assert_eq!(a.decryption, vec![(1, 360)]);
    }

    // War tick: 2x multiplier -> +36 points, capped at threshold 50, ratio = 1000.
    w.wars.declare(0, 1);
    tick_ciphers(&mut w);
    {
        let a = w.people.agency[0].as_ref().unwrap();
        assert_eq!(a.ciphers[0].points, 50);
        assert_eq!(a.ciphers[0].last_ratio, 1000);
        assert_eq!(a.decryption, vec![(1, 1000)]);
    }

    // Activate (active_days = 3) and tick down to 0: resets points to threshold / 2 (25) and legacy ratio to 500.
    aoww_core::sim::cryptology::cipher_command(&mut w, CountryId(0), 1, "activate").unwrap();
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].active_days, 2);
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].active_days, 1);
    tick_ciphers(&mut w);
    {
        let a = w.people.agency[0].as_ref().unwrap();
        assert_eq!(a.ciphers[0].active_days, 0);
        assert_eq!(a.ciphers[0].points, 25);
        assert_eq!(a.ciphers[0].last_ratio, 500);
        assert_eq!(a.decryption, vec![(1, 500)]);
    }

    // Legacy ratio jump (e.g. from cipher capture operation: 500 -> 700) adds delta * threshold / 1000 (+10 -> 35).
    w.people.agency[0].as_mut().unwrap().decryption[0].1 = 700;
    tick_ciphers(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().ciphers[0].points, 35);

    // Dead target clears working and active_days.
    w.people.agency[0].as_mut().unwrap().ciphers[0] =
        CipherProgress { target: 1, points: 35, working: true, active_days: 2, last_ratio: 700 };
    w.alive[1] = false;
    tick_ciphers(&mut w);
    let p = &w.people.agency[0].as_ref().unwrap().ciphers[0];
    assert!(!p.working);
    assert_eq!(p.active_days, 0);
}
