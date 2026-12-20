#[cfg(test)]
mod tests {
    use crate::sim::Command;
    use crate::sim::CountryId;
    use crate::sim::PeaceAction;
    use crate::sim::WarMode;
    use aoww_core::testkit::diplomacy::declare_war_with_type;
    use aoww_core::testkit::scenarios::record_peace_capture;

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
    fn peace_real_data_conference_and_save_roundtrip() {
        let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("installed game data required");
        let (ger, pol, eng) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("ENG").unwrap());
        w.war.peace_conference = true;
        w.session.human_country = Some(ger);
        w.diplomacy.factions.leader[pol as usize] = None;
        // A raw symmetric war edge has no declaration provenance. Use real
        // explicit declarations so native independence cost conditions can
        // distinguish a known non-independence war from an old/unknown source.
        declare_war_with_type(&mut w, CountryId(pol), CountryId(ger), Some("annex_everything"));
        declare_war_with_type(&mut w, CountryId(pol), CountryId(eng), Some("annex_everything"));
        assert_eq!(
            aoww_core::testkit::steps::has_war_with_wargoal_origin(&w, CountryId(pol), ger, Some("independence_wargoal")),
            Some(false)
        );
        for p in 0..w.controller.len() {
            if w.controller[p] == pol {
                let victor = if p % 3 == 0 { eng } else { ger };
                w.controller[p] = aoww_types::CountryId(victor);
                record_peace_capture(&mut w, victor, pol, p as u32);
            }
        }
        assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, pol));
        assert_eq!(w.war.peace_pending.len(), 1);
        let p = &w.war.peace_pending[0];
        assert!(p.participants.iter().all(|x| x.contribution >= 0.0 && x.granted <= x.allocation));
        // Formal declarations may call allies with no capture yet. Their
        // actual contribution is zero, not invented positive war score.
        for country in [ger, eng] {
            assert!(p.participants.iter().find(|x| x.country == country).unwrap().contribution > 0.0);
        }
        assert!(
            p.participants
                .iter()
                .filter(|x| x.country != ger && x.country != eng)
                .all(|x| x.contribution == 0.0 && x.allocation == 0.0 && x.granted == 0.0)
        );
        let state = p
            .states
            .iter()
            .copied()
            .find(|&s| {
                aoww_core::sim::peace::peace_validate_command(
                    &w,
                    &Command::Peace(crate::sim::PeaceCommand::PeaceDemand {
                        owner: CountryId(ger),
                        defeated: pol,
                        state: s,
                        recipient: ger,
                        action: PeaceAction::Take,
                    }),
                )
                .is_ok()
            })
            .expect("a first-round affordable Polish state");
        let peers: Vec<_> = w.war.peace_pending[0].participants.iter().filter(|x| x.country != ger).map(|x| x.country).collect();
        for country in peers {
            aoww_core::sim::peace::peace_submit(&mut w, pol, country);
        }
        // This fixture is also used by the limited GUI click/withdraw/submit/save smoke.
        if let Some(path) = std::env::var_os("AOWW_PEACE_FIXTURE") {
            crate::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
        }
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Peace(crate::sim::PeaceCommand::PeaceDemand {
                owner: CountryId(ger),
                defeated: pol,
                state,
                recipient: ger,
                action: PeaceAction::Take,
            })],
        );
        assert_eq!(w.state_owner[state as usize], pol);
        let spent = w.war.peace_pending[0].participants.iter().find(|x| x.country == ger).unwrap().spent;
        assert!(spent > 0.0);
        let path = crate::testkit::TempSave::new("peace");
        crate::sim::save_state::save_to(&w, &path).unwrap();
        let mut loaded = w.clone();
        loaded.war.peace_pending.clear();
        loaded.war.war_contribution.clear();
        loaded.war.peace_capitulated.fill(false);
        crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
        let _ = crate::sim::world_commands::apply_commands(
            &mut loaded,
            &[Command::Peace(crate::sim::PeaceCommand::PeaceSubmit { owner: CountryId(ger), defeated: pol })],
        );
        assert_eq!(loaded.war.peace_pending[0].participants.iter().find(|x| x.country == ger).unwrap().spent, spent);
        assert!(loaded.war.peace_pending[0].bids.iter().any(|b| b.state == state && b.settled));
        let _ = crate::sim::world_commands::apply_commands(
            &mut loaded,
            &[Command::Peace(crate::sim::PeaceCommand::PeaceDone { owner: CountryId(ger), defeated: pol })],
        );
        loaded.war.peace_pending[0].participants.iter_mut().for_each(|x| x.done = true);
        aoww_core::testkit::steps::tick_peace_conferences(&mut loaded);
        assert!(loaded.war.peace_pending.is_empty());
        assert_eq!(loaded.state_owner[state as usize], ger);
        assert!(!loaded.wars.at_war(ger, pol));
    }
}
