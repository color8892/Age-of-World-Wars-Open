//! MIO projections and live command admission: ownership, visibility, dependencies and exact quotes.
use crate::query::economy_ui::{mio_organizations, mio_panel, mio_policies, mio_policy_command, mio_trait_command, mio_traits};

#[test]
fn mio_management_readonly_visibility_dependencies_and_foreign_ownership() {
    let mut w = aoww_core::testkit::mio_management_world();
    let before = aoww_core::testkit::world_bytes(&w);
    let panel = mio_panel(&aoww::query::RULES, &w, 0, None);
    assert_eq!(panel.organizations.len(), 1);
    assert_eq!(panel.selected.as_deref(), Some("player_mio"));
    assert_eq!(panel.traits.iter().map(|r| r.token.as_str()).collect::<Vec<_>>(), ["root", "child", "alternative", "gated"]);
    assert_eq!(panel.traits[0].equipment_bonus, [("soft_attack".into(), 0.2)]);
    assert!(panel.traits[0].available);
    assert_eq!(panel.traits[1].blocked.as_deref(), Some("ENGINE_MIO_PARENTS"));
    assert!(mio_traits(&aoww::query::RULES, &w, 0, "foreign_mio").is_err());
    assert!(mio_trait_command(&aoww::query::RULES, &w, 0, "player_mio", "hidden").is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    for token in ["root", "child"] {
        let command = mio_trait_command(&aoww::query::RULES, &w, 0, "player_mio", token).unwrap();
        let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    }
    let rows = mio_traits(&aoww::query::RULES, &w, 0, "player_mio").unwrap();
    assert_eq!(rows[2].blocked.as_deref(), Some("ENGINE_MIO_EXCLUSIVE"));
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(0), "player_mio").unwrap();
    w.production.mio.mios[m as usize].points = 0;
    assert_eq!(mio_traits(&aoww::query::RULES, &w, 0, "player_mio").unwrap()[3].blocked.as_deref(), Some("ENGINE_MIO_POINTS"));
    w.alive[0] = false;
    assert!(mio_trait_command(&aoww::query::RULES, &w, 0, "player_mio", "gated").is_err());
}

#[test]
fn mio_management_policy_quotes_and_live_revalidation_are_atomic() {
    let mut w = aoww_core::testkit::mio_management_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(0), "player_mio").unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let choices = mio_policies(&aoww::query::RULES, &w, 0, "player_mio").unwrap();
    assert_eq!(choices.iter().map(|r| r.token.as_deref()).collect::<Vec<_>>(), [None, Some("first"), Some("second"), Some("blocked")]);
    assert_eq!(choices[1].cost_hundredths, Some(1000));
    assert!(choices[1].available && !choices[3].available);
    for p in ["hidden", "forbidden", "missing", "blocked"] {
        assert!(mio_policy_command(&aoww::query::RULES, &w, 0, "player_mio", Some(p)).is_err());
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let command = mio_policy_command(&aoww::query::RULES, &w, 0, "player_mio", Some("first")).unwrap();
    w.politics.political_power[0] = 999;
    let before = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "queued command rechecks actual PP");
    w.politics.political_power[0] = 5000;
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.politics.political_power[0], 4000);
    assert_eq!(aoww_core::sim::mio::mio_policy_terms(&w, m, None), Some((0, 3)));
    assert_eq!(
        aoww_core::sim::mio::mio_policy_terms(&w, m, w.production.mio.mios[m as usize].policy),
        Some((0, 3)),
        "current policy still publishes its real cooldown"
    );
    assert!(mio_policy_command(&aoww::query::RULES, &w, 0, "player_mio", None).is_err());
    let choices = mio_policies(&aoww::query::RULES, &w, 0, "player_mio").unwrap();
    assert!(choices[1].selected);
    assert_eq!(choices[2].cooldown_remaining_days, Some(3));
    w.day = 3;
    let command = mio_policy_command(&aoww::query::RULES, &w, 0, "player_mio", None).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(w.production.mio.mios[m as usize].policy.is_none());
    assert_eq!(w.politics.political_power[0], 4000);
    // Removing clears the old policy's cooldown exactly as the existing backend did.
    assert!(mio_policy_command(&aoww::query::RULES, &w, 0, "player_mio", Some("second")).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_management_native_policy_source_quote_and_actual_attach() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    assert_eq!(w.st.defines.mio_policy_attach_cost, 25.0);
    assert_eq!(w.st.defines.mio_policy_cooldown, 180);
    let organization = mio_organizations(&aoww::query::RULES, &w, owner).into_iter().find(|r| r.summary.enabled).unwrap().summary.token;
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(owner), &organization).unwrap();
    w.production.mio.mios[m as usize].size = 6;
    w.politics.political_power[owner as usize] = 100_000;
    let p = mio_policies(&aoww::query::RULES, &w, owner, &organization)
        .unwrap()
        .into_iter()
        .find(|p| p.available && p.token.is_some())
        .unwrap();
    let id = w.st.mio.policy_by_token[p.token.as_deref().unwrap()];
    assert_eq!(p.equipment_bonus, w.st.mio.policies[id as usize].equipment_bonus);
    let command = aoww_core::testkit::assert_world_unchanged!(
        w,
        mio_policy_command(&aoww::query::RULES, &w, owner, &organization, p.token.as_deref()).unwrap()
    );
    let pp = w.politics.political_power[owner as usize];
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert_eq!(w.production.mio.mios[m as usize].policy, Some(id));
    assert_eq!(w.politics.political_power[owner as usize], pp - p.cost_hundredths.unwrap());
    let remove = mio_policies(&aoww::query::RULES, &w, owner, &organization).unwrap().remove(0);
    assert_eq!(remove.cooldown_remaining_days, Some(w.st.mio.policies[id as usize].cooldown.unwrap_or(180)));
}
