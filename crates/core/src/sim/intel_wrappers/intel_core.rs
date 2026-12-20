pub mod cryptology {
    use crate::sim::CommandError;
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_sim_intel::cryptology::{
        CipherAction, CipherProgress, add_cipher_points, agency_modifier, agency_starting_compliance_raw, cipher_fully_decrypted,
        cipher_strength, tick_ciphers,
    };

    pub fn can_cipher_command(w: &World, owner: CountryId, target: u16, action: &str) -> Result<(), CommandError> {
        aoww_sim_intel::cryptology::can_cipher_command(w, owner, target, action).map_err(CommandError::from)
    }

    pub fn cipher_command(w: &mut World, owner: CountryId, target: u16, action: &str) -> Result<(), CommandError> {
        aoww_sim_intel::cryptology::cipher_command(w, owner, target, action).map_err(CommandError::from)
    }
}

pub mod intelligence_coordination {
    use crate::sim::CommandError;
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_sim_intel::intelligence_coordination::{
        IntelligenceCoordination, IntelligenceCountrySettings, SpymasterAppointment, agency_emblem, agency_emblems, allied_plans_visible,
        can_observe_shared_plan, clear_intelligence_coordination_country, faction_spymaster, forget_intelligence_coordination_country,
        intelligence_coordination_valid, migrate_intelligence_coordination, plans_shared, reconcile_intelligence_coordination,
        revoke_intelligence_faction_departure, spymaster_cooldown_left, spymaster_cost, spymaster_extra_slots,
        state_intelligence_coordination, tick_ai_plan_sharing,
    };

    pub fn can_set_spymaster(w: &World, owner: CountryId, country: CountryId) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::can_set_spymaster(w, owner, country).map_err(CommandError::from)
    }

    pub fn set_spymaster(w: &mut World, owner: CountryId, country: CountryId) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::set_spymaster(w, owner, country).map_err(CommandError::from)
    }

    pub fn can_set_agency_emblem(w: &World, owner: CountryId, picture: &str) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::can_set_agency_emblem(w, owner, picture).map_err(CommandError::from)
    }

    pub(crate) fn set_agency_emblem(w: &mut World, owner: CountryId, picture: &str) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::set_agency_emblem(w, owner, picture).map_err(CommandError::from)
    }

    pub fn can_set_plan_sharing(w: &World, owner: CountryId, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::can_set_plan_sharing(w, owner, enabled).map_err(CommandError::from)
    }

    pub fn set_plan_sharing(w: &mut World, owner: CountryId, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::set_plan_sharing(w, owner, enabled).map_err(CommandError::from)
    }

    pub fn can_set_allied_plans_visible(w: &World, owner: CountryId, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::can_set_allied_plans_visible(w, owner, enabled).map_err(CommandError::from)
    }

    pub fn set_allied_plans_visible(w: &mut World, owner: CountryId, enabled: bool) -> Result<(), CommandError> {
        aoww_sim_intel::intelligence_coordination::set_allied_plans_visible(w, owner, enabled).map_err(CommandError::from)
    }

    /// Complete synthetic country/agency identities shared with App draft tests.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn coordination_test_world() -> World {
        use crate::sim::{Agency, Command, DivisionKind, FULL, LineKind};
        use std::sync::Arc;
        let (mut w, _, _, _) = crate::testkit::army_ability_world();
        let loc = (0..w.controller.len()).find(|&i| w.controller[i] == 1 && w.st.land[i]).expect("second country controlled land") as u32;
        let mut division = crate::sim::world_recruitment::new_division(&mut w, CountryId(1), loc, DivisionKind::Infantry, 0);
        division.strength = FULL;
        division.org = FULL;
        w.divisions.push(division);
        crate::sim::world_country::refresh_template_combat_of(&mut w, 1);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).spymaster = Some(crate::defines::SpymasterRules {
            min_upgrades: 3,
            cooldown_days: 180,
            pp_cost: 5000,
            initiative_cost: 1.0,
            member_slots: vec![(0.0, 0), (0.25, 10), (0.5, 50)],
        });
        {
            let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
            intel.agencies = vec![
                crate::intelligence::AgencyDef {
                    picture: "GFX_engine_test_agency_A".into(),
                    names: vec!["Test Agency A".into()],
                    ..Default::default()
                },
                crate::intelligence::AgencyDef {
                    picture: "GFX_engine_test_agency_B".into(),
                    names: vec!["Test Agency B".into()],
                    ..Default::default()
                },
            ];
            intel.upgrades.push(crate::intelligence::UpgradeDef {
                id: "coordination_test".into(),
                new_operative_slots: vec![0; 3],
                level_modifiers: vec![Default::default(); 3],
                level_native_modifiers: vec![Default::default(); 3],
                ..Default::default()
            });
        }
        let upgrade = (w.st.intel_data.upgrades.len() - 1) as u16;
        for owner in 0..2 {
            w.diplomacy.factions.leader[owner] = Some(0);
            w.people.agency[owner] = Some(Agency { created: true, upgrades: vec![(upgrade, 3)], ..Default::default() });
            w.politics.political_power[owner] = 20_000;
            w.focus.manual[owner] = true;
        }
        w.diplomacy.factions.initiative[0] = 10.0;
        w.session.human_country = Some(0);
        for owner in 0..2u16 {
            if let Some(d) = w.divisions.iter().find(|d| d.owner == owner) {
                let (id, province) = (d.id, d.loc);
                let _ = crate::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
                        owner: CountryId(owner),
                        kind: LineKind::AreaDefense,
                        points: vec![province],
                        divisions: vec![id],
                        parent: None,
                    })],
                );
            }
        }
        assert!(w.army_command.battle_plans.iter().any(|p| p.owner == 0) && w.army_command.battle_plans.iter().any(|p| p.owner == 1));
        w
    }
}

pub mod intelligence_coup {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_types::CountryId;
    use aoww_world::World;
    use aoww_world::types::RunningOperation;

    pub(crate) fn execute_intelligence_coup(w: &mut World, owner: CountryId, op: &RunningOperation) -> Option<u16> {
        aoww_sim_intel::intelligence_coup::execute_intelligence_coup(&CORE_INTEL_HOST, w, owner, op)
    }
}

pub mod intel_networks {
    use crate::sim::CommandError;
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_sim_intel::intel_networks::{
        GeographicNetwork, IntelNetworkState, MICRO, NetworkAgent, NetworkNode, add_operation_token, clear_intel_network_country,
        complete_operation_tokens, forget_network_operative, has_operation_token, intel_network_coverage, intel_network_quiet,
        intel_network_state_modifier_value, intel_network_strength_in, network_anchor_eligible, network_operation_strength,
        network_operation_strength_exact, network_operative_posted, operation_token_intel_levels, operation_token_targeted_bonus,
        operation_tokens_targeted_combat, recall_intel_network, remove_operation_token, state_intel_networks, strength,
    };

    pub fn can_quiet_intel_network(w: &World, owner: CountryId, target: u16) -> Result<(), CommandError> {
        aoww_sim_intel::intel_networks::can_quiet_intel_network(w, owner, target).map_err(CommandError::from)
    }

    pub fn can_assign_network_at(w: &World, owner: CountryId, target: u16, state: u16, slots: &[u8]) -> Result<(), CommandError> {
        aoww_sim_intel::intel_networks::can_assign_network_at(w, owner, target, state, slots).map_err(CommandError::from)
    }

    pub(crate) fn set_intel_network_quiet(w: &mut World, owner: CountryId, target: u16, quiet: bool) -> Result<(), CommandError> {
        aoww_sim_intel::intel_networks::set_intel_network_quiet(w, owner, target, quiet).map_err(CommandError::from)
    }

    pub(crate) fn assign_network_at(w: &mut World, owner: CountryId, target: u16, state: u16, slots: &[u8]) -> Result<(), CommandError> {
        aoww_sim_intel::intel_networks::assign_network_at(w, owner, target, state, slots).map_err(CommandError::from)
    }

    pub(crate) fn tick_intel_networks(w: &mut World) {
        aoww_sim_intel::intel_networks::tick_intel_networks(&CORE_INTEL_HOST, w);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_intel::intel_networks::completed_network_fixture;
}

pub mod intel_operation_effects {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use crate::sim::{AirMission, Command, CommandError, IntelligenceCommand};
    use aoww_intel::data::OperationDef;
    use aoww_types::CountryId;
    use aoww_world::World;
    use aoww_world::types::RunningOperation;

    pub use aoww_sim_intel::intel_operation_effects::{
        CipherCompletion, CovertAttack, CovertSourcePhase, CovertStrike, DirectIntelReward, IntelEffects, accept_coordinated_selection,
        cancel_coordinated_selection, clear_intel_operation_effects_country, coordinated_strike_choices, coordinated_strike_results,
        covert_daily_fuel_request, direct_intel_rewards, grant_cipher_intel, intel_effect_completion, operation_reward_intel,
        reconcile_coordinated_selections, state_intel_operation_effects,
    };

    pub(crate) fn cipher_extra(def: &OperationDef, day: u32, owner: CountryId, target: u16) -> Option<(f32, [f64; 4])> {
        aoww_sim_intel::intel_operation_effects::cipher_extra(def, day, owner, target)
    }

    pub fn can_prepare_coordinated_strike(
        w: &World,
        owner: CountryId,
        operation: usize,
        target: u16,
        slots: &[u8],
        region: u16,
        wing: u32,
        order: AirMission,
    ) -> Result<(), CommandError> {
        aoww_sim_intel::intel_operation_effects::can_prepare_coordinated_strike(
            &CORE_INTEL_HOST,
            w,
            owner,
            operation,
            target,
            slots,
            region,
            wing,
            order,
        )
        .map_err(CommandError::from)
    }

    pub(crate) fn launch_coordinated_strike(w: &mut World, owner: CountryId, op: &RunningOperation) {
        aoww_sim_intel::intel_operation_effects::launch_coordinated_strike(&CORE_INTEL_HOST, w, owner, op);
    }

    pub(crate) fn coordinated_strikes_hour(world: &mut World, hour: u64) {
        aoww_sim_intel::intel_operation_effects::coordinated_strikes_hour(&CORE_INTEL_HOST, world, hour);
    }

    pub(crate) fn ai_coordinated_strike_command(world: &World, owner: CountryId) -> Option<Command> {
        aoww_sim_intel::intel_operation_effects::ai_coordinated_strike_command(&CORE_INTEL_HOST, world, owner).map(|prep| {
            Command::Intelligence(IntelligenceCommand::PrepareCoordinatedStrike {
                owner: prep.owner,
                operation: prep.operation,
                target: prep.target,
                operatives: prep.operatives,
                strategic_region: prep.strategic_region,
                wing: prep.wing,
                mission: prep.mission,
            })
        })
    }
}

pub mod intel_preparation {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_logistics::lots::EquipmentLots;
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_sim_intel::intel_preparation::{
        IntelPreparationPreview, IntelPreparationState, OperationCompletionCount, OperationPreparation, intel_operation_is_prepared,
    };

    pub fn intel_preparation_preview(
        w: &World,
        owner: CountryId,
        def: u16,
        target: u16,
        operatives: &[u8],
    ) -> Result<IntelPreparationPreview, String> {
        aoww_sim_intel::intel_preparation::intel_preparation_preview(&CORE_INTEL_HOST, w, owner, def, target, operatives)
    }

    pub(crate) fn intel_cost_equipment_lots_valid(w: &World, id: &str, lots: &EquipmentLots, amount: u32) -> bool {
        aoww_sim_intel::intel_preparation::intel_cost_equipment_lots_valid(&CORE_INTEL_HOST, w, id, lots, amount)
    }

    pub fn intel_cost_available(w: &World, owner: CountryId, id: &str) -> Result<u32, String> {
        aoww_sim_intel::intel_preparation::intel_cost_available(w, owner, id)
    }

    pub fn plan_intel_preparation(
        world: &World,
        owner: CountryId,
        def: u16,
        target: u16,
        operatives: &[u8],
    ) -> Result<OperationPreparation, String> {
        aoww_sim_intel::intel_preparation::plan_intel_preparation(&CORE_INTEL_HOST, world, owner, def, target, operatives)
    }

    pub fn begin_intel_preparation(w: &mut World, bill: OperationPreparation) {
        aoww_sim_intel::intel_preparation::begin_intel_preparation(&CORE_INTEL_HOST, w, bill);
    }

    pub(crate) fn intel_preparation_factory_use(w: &World, owner: CountryId) -> i64 {
        aoww_sim_intel::intel_preparation::intel_preparation_factory_use(&CORE_INTEL_HOST, w, owner)
    }

    pub(crate) fn tick_intel_preparation(w: &mut World, owner: CountryId) {
        aoww_sim_intel::intel_preparation::tick_intel_preparation(&CORE_INTEL_HOST, w, owner);
    }

    pub(crate) fn finish_intel_preparation(w: &mut World, owner: CountryId, def: u16, target: u16, executed: bool) {
        aoww_sim_intel::intel_preparation::finish_intel_preparation(&CORE_INTEL_HOST, w, owner, def, target, executed);
    }

    pub(crate) fn clear_intel_preparation_country(w: &mut World, country: CountryId) {
        aoww_sim_intel::intel_preparation::clear_intel_preparation_country(&CORE_INTEL_HOST, w, country);
    }

    pub fn retire_country_intelligence(w: &mut World, country: CountryId) {
        aoww_sim_intel::intel_preparation::retire_country_intelligence(&CORE_INTEL_HOST, w, country);
    }

    pub(crate) fn state_intel_preparation(w: &mut World, b: &mut aoww_save::Bin) {
        aoww_sim_intel::intel_preparation::state_intel_preparation(&CORE_INTEL_HOST, w, b);
    }
}

pub(crate) mod intel_sources {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_world::World;

    pub use aoww_sim_intel::intel_sources::{clear_intel_source_country, state_intel_sources};

    pub(crate) fn record_land_combat_intel(
        w: &mut World,
        observer: u16,
        target: u16,
        committed: u32,
        reserve: u32,
        retreating: u32,
        planes: u32,
        recon: f64,
    ) {
        aoww_sim_intel::intel_sources::record_land_combat_intel(
            &CORE_INTEL_HOST,
            w,
            observer,
            target,
            committed,
            reserve,
            retreating,
            planes,
            recon,
        );
    }

    pub(crate) fn settle_land_retreat_intel(w: &mut World, receipts: Vec<(u32, u32, u16, u16, u16, u32)>) {
        aoww_sim_intel::intel_sources::settle_land_retreat_intel(&CORE_INTEL_HOST, w, receipts);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_naval_combat_intel(
        w: &mut World,
        observer: u16,
        target: u16,
        submarines: u32,
        screens: u32,
        capitals: u32,
        internal_planes: u32,
        external_planes: u32,
        trade_convoys: u32,
        transfer_convoys: u32,
    ) {
        aoww_sim_intel::intel_sources::record_naval_combat_intel(
            &CORE_INTEL_HOST,
            w,
            observer,
            target,
            submarines,
            screens,
            capitals,
            internal_planes,
            external_planes,
            trade_convoys,
            transfer_convoys,
        );
    }

    pub(crate) fn record_air_combat_intel(w: &mut World, observer: u16, target: u16, planes: u32) {
        aoww_sim_intel::intel_sources::record_air_combat_intel(&CORE_INTEL_HOST, w, observer, target, planes);
    }

    pub(crate) fn record_naval_air_intel(w: &mut World, observer: u16, target: u16, internal: u32, external: u32) {
        aoww_sim_intel::intel_sources::record_naval_air_intel(&CORE_INTEL_HOST, w, observer, target, internal, external);
    }

    pub(crate) fn tick_intel_source_pools(w: &mut World) {
        aoww_sim_intel::intel_sources::tick_intel_source_pools(&CORE_INTEL_HOST, w);
    }
}

pub mod intel_visibility {
    use crate::intel_visibility::{CountryIntel, IntelCapabilities, IntelCount, IntelCountKind};
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_types::CountryId;
    use aoww_world::World;

    #[derive(Default)]
    pub(crate) struct NavalIntelMemo(aoww_sim_intel::intel_visibility::NavalIntelMemo);

    impl NavalIntelMemo {
        pub(crate) fn prepare_search(&mut self, w: &World, pairs: &[(u16, u16)]) {
            if crate::script::independent_modifier_reads() {
                self.0.prepare_search(&CORE_INTEL_HOST, w, pairs);
            }
        }

        pub(crate) fn navy_level(&mut self, w: &World, observer: CountryId, target: CountryId) -> (f64, bool) {
            self.0.navy_level(&CORE_INTEL_HOST, w, observer, target)
        }
    }

    pub fn country_intel(w: &World, observer: u16, target: u16) -> CountryIntel {
        aoww_sim_intel::intel_visibility::country_intel(&CORE_INTEL_HOST, w, observer, target)
    }

    pub fn state_intel(w: &World, observer: u16, state: usize) -> Option<CountryIntel> {
        aoww_sim_intel::intel_visibility::state_intel(&CORE_INTEL_HOST, w, observer, state)
    }

    pub fn state_intel_count(w: &World, observer: u16, target: u16, state: usize, kind: IntelCountKind, actual: u64) -> IntelCount {
        aoww_sim_intel::intel_visibility::state_intel_count(&CORE_INTEL_HOST, w, observer, target, state, kind, actual)
    }

    pub fn state_intel_capabilities(w: &World, observer: u16, state: usize) -> IntelCapabilities {
        aoww_sim_intel::intel_visibility::state_intel_capabilities(&CORE_INTEL_HOST, w, observer, state)
    }

    pub fn country_intel_count(w: &World, observer: u16, target: u16, kind: IntelCountKind, actual: u64) -> IntelCount {
        aoww_sim_intel::intel_visibility::country_intel_count(&CORE_INTEL_HOST, w, observer, target, kind, actual)
    }

    pub fn country_intel_capabilities(w: &World, observer: u16, target: u16) -> IntelCapabilities {
        aoww_sim_intel::intel_visibility::country_intel_capabilities(&CORE_INTEL_HOST, w, observer, target)
    }

    pub(crate) fn country_intel_levels(w: &World, observer: u16, target: u16) -> [f64; 4] {
        country_intel(w, observer, target).levels
    }

    pub(crate) fn country_intel_modifier(w: &World, owner: CountryId, key: &str) -> Option<f64> {
        aoww_sim_intel::intel_visibility::country_intel_modifier(&CORE_INTEL_HOST, w, owner, key)
    }

    pub(crate) fn national_mobilization_rates(w: &World, reuse_scripted: bool) -> impl Fn(u16) -> Option<f64> + '_ {
        let read = aoww_sim_intel::intel_visibility::country_modifier_reader(&CORE_INTEL_HOST, w, "mobilization_speed", reuse_scripted);
        move |holder| read(CountryId(holder))
    }

    pub(crate) fn expire_local_intel_state_modifiers(w: &mut World) {
        aoww_sim_intel::intel_visibility::expire_local_intel_state_modifiers(&CORE_INTEL_HOST, w);
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn cas_damage_reduction_for_division(w: &World, division: &crate::sim::Division) -> Option<f64> {
        cas_damage_reduction_for_division_at(w, division, crate::sim::army_abilities::army_ability_hour(w))
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn land_cas_protection_snapshot(w: &mut World, hour: u64) -> Vec<(u32, Option<f64>)> {
        use crate::script::note_reward_failure;
        use crate::sim::BTreeSet;
        let mut unknown_owners = BTreeSet::new();
        let mut rows = w
            .divisions
            .iter()
            .map(|division| {
                let reduction = cas_damage_reduction_for_division_at(w, division, hour);
                if reduction.is_none() && w.alive.get(division.owner.index()) == Some(&true) {
                    unknown_owners.insert(division.owner);
                }
                (division.id, reduction)
            })
            .collect::<Vec<_>>();
        rows.sort_unstable_by_key(|row| row.0);
        for owner in unknown_owners {
            note_reward_failure(w, owner, "cas_damage_reduction");
        }
        rows
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn cas_damage_reduction_for_division_at(w: &World, division: &crate::sim::Division, hour: u64) -> Option<f64> {
        use crate::sim::{BTreeSet, NONE, army_hq::add_deployed_hq_modifiers};
        let mut value = country_intel_modifier(w, division.owner, "cas_damage_reduction")?;
        let traits = |commander: u32| -> Option<f64> {
            if crate::sim::captured_army_leaders::captured_army_leader(w, commander).is_some()
                || crate::script::character_country(w, commander) != division.owner
            {
                return Some(0.0);
            }
            let ch = w.people.character_data.characters.get(commander as usize)?;
            let names = ch
                .leader
                .as_ref()
                .into_iter()
                .flat_map(|r| r.traits.iter())
                .chain(w.people.traits_added.get(&ch.id).into_iter().flatten())
                .filter(|name| crate::sim::character_traits::unit_leader_has_trait(w, commander, name))
                .collect::<BTreeSet<_>>();
            let amount = names
                .into_iter()
                .filter_map(|name| w.st.border_war_traits.traits.get(name))
                .filter_map(|t| t.modifiers.get("cas_damage_reduction"))
                .sum::<f64>();
            amount.is_finite().then_some(amount)
        };
        if division.army != NONE
            && let Some(army) = w
                .army_command
                .armies
                .iter()
                .find(|a| a.owner == division.owner && a.id == division.army as u32 && a.divisions.contains(&division.id))
        {
            if let Some(commander) = army.general {
                value += traits(commander)?;
            }
            if let Some(group) = w.army_command.army_groups.iter().find(|g| g.owner == division.owner && g.armies.contains(&army.id))
                && let Some(marshal) = group.marshal
            {
                value += traits(marshal)? * w.st.defines.field_marshal_army_bonus_ratio as f64;
            }
        }
        let mut hq = crate::modifiers::CountryMods::default();
        add_deployed_hq_modifiers(w, &mut hq, division, &["cas_damage_reduction"], hour);
        value += hq.cas_damage_reduction as f64;
        value.is_finite().then_some(value)
    }
}
