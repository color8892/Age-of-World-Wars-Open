pub mod aircraft_designs {
    use crate::aircraft_catalog::AircraftCatalog;
    use crate::aircraft_design_draft::AircraftDraft;
    use crate::aircraft_design_validation::{GateContext, SubmissionPreview, XpRules, prepare_commit, submit_preview};
    use crate::equipment::DesignPlan;
    use crate::pdx::Script;
    #[cfg(any(test, feature = "test-support"))]
    use crate::sim::AirWingType;

    use crate::sim::design_template_bonuses::{consume_design_template_bonus, design_template_bonus_preview};
    use crate::sim::equipment_bonuses::equipment_reward_snapshot;
    use crate::sim::equipment_designs::{EquipmentDesign, country_equipment_design_xp};
    use crate::sim::licenses::license_versions::{
        has_licensed_design_origin, licensed_foreign_equipment_snapshot, licensed_mio_change_xp, licensed_upgrade_xp_factor,
        record_licensed_derivative_with_mio,
    };
    use crate::sim::mio::{assigned_variant_mio, mio_design_change_xp, mio_design_equipment_bonus};
    use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
    use crate::sim::{AirMission, AirWing, Bin, CommandError, CountryId, EquipmentType, World, res};
    pub use aoww_sim_naval_air::aircraft_designs::{AircraftBatchReach, AircraftDesignProfile};
    use std::collections::BTreeMap;

    pub fn aircraft_model_stat(w: &World, id: u32, mission: AirMission, key: &str) -> Option<f64> {
        aoww_sim_naval_air::aircraft_designs::aircraft_model_stat(w, &CORE_NAVAL_AIR_HOST, id, mission, key)
    }

    pub fn aircraft_wing_mission_supported(w: &World, wing: &AirWing) -> Option<bool> {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_mission_supported(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub fn aircraft_catalog(w: &World) -> Option<&AircraftCatalog> {
        aoww_sim_naval_air::aircraft_designs::aircraft_catalog(w)
    }

    pub fn aircraft_kind(w: &World, airframe: &str, modules: &BTreeMap<String, String>) -> Option<EquipmentType> {
        aoww_sim_naval_air::aircraft_designs::aircraft_kind(w, airframe, modules)
    }

    pub(crate) fn aircraft_design_profile(w: &World, id: u32) -> Option<&AircraftDesignProfile> {
        aoww_sim_naval_air::aircraft_designs::aircraft_design_profile(w, id)
    }

    pub(crate) fn aircraft_design_profiles_valid(world: &World) -> bool {
        aoww_sim_naval_air::aircraft_designs::aircraft_design_profiles_valid(world, &CORE_NAVAL_AIR_HOST)
    }

    pub(crate) fn state_aircraft_design_profiles(w: &mut World, b: &mut Bin) {
        aoww_sim_naval_air::aircraft_designs::state_aircraft_design_profiles(w, &CORE_NAVAL_AIR_HOST, b);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn anonymous_aircraft_stat(w: &World, owner: CountryId, kind: AirWingType, key: &str, raw: f64) -> f64 {
        aoww_sim_naval_air::aircraft_designs::anonymous_aircraft_stat(w, &CORE_NAVAL_AIR_HOST, owner, kind, key, raw)
    }

    pub(crate) fn aircraft_wing_batches(w: &World, wing: &AirWing) -> Vec<(Option<u32>, u32)> {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_batches(w, wing)
    }

    pub(crate) fn aircraft_wing_crew_batches(world: &World, wing_id: u32) -> Result<Vec<(Option<u32>, u32, u32)>, CommandError> {
        aoww_sim_naval_air::aircraft_designs::aircraft_wing_crew_batches(world, &CORE_NAVAL_AIR_HOST, wing_id)
            .map_err(CommandError::Invalid)
    }

    pub(crate) fn aircraft_batch_property(w: &World, wing: &AirWing, model: Option<u32>, key: &str) -> Option<f64> {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_property(w, &CORE_NAVAL_AIR_HOST, wing, model, key)
    }

    pub(crate) fn aircraft_batch_mission_supported(w: &World, wing: &AirWing, id: Option<u32>) -> bool {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_mission_supported(w, &CORE_NAVAL_AIR_HOST, wing, id)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn aircraft_coverage_fraction(w: &World, wing: &AirWing, province: usize) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_coverage_fraction(w, &CORE_NAVAL_AIR_HOST, wing, province)
    }

    pub(crate) fn aircraft_batch_reaches(w: &World, wing: &AirWing, id: Option<u32>, province: usize) -> bool {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_reaches(w, &CORE_NAVAL_AIR_HOST, wing, id, province)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn aircraft_batch_reach_input(w: &World, wing: &AirWing, id: Option<u32>) -> AircraftBatchReach {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_reach_input(w, &CORE_NAVAL_AIR_HOST, wing, id)
    }

    pub(crate) fn aircraft_batch_sortie_planes(w: &World, wing: &AirWing, count: u32) -> u32 {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_sortie_planes(w, &CORE_NAVAL_AIR_HOST, wing, count)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_sorties_at(w: &World, wing: &AirWing, province: usize) -> u32 {
        aoww_sim_naval_air::aircraft_designs::aircraft_sorties_at(w, &CORE_NAVAL_AIR_HOST, wing, province)
    }

    pub(crate) fn aircraft_sortie_stat_factor(w: &World, wing: &AirWing) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_sortie_stat_factor(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn aircraft_batch_payload(w: &World, wing: &AirWing, id: Option<u32>, key: &str) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_batch_payload(w, &CORE_NAVAL_AIR_HOST, wing, id, key)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_completed_strike_stat_at(w: &World, wing: &AirWing, province: usize, key: &str) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_completed_strike_stat_at(w, &CORE_NAVAL_AIR_HOST, wing, province, key)
    }

    pub(crate) fn aircraft_cas_night_effect(w: &World, wing: &AirWing) -> f64 {
        aoww_sim_naval_air::aircraft_designs::aircraft_cas_night_effect(w, &CORE_NAVAL_AIR_HOST, wing)
    }

    pub(crate) fn aircraft_type_kind(types: &[String]) -> Option<EquipmentType> {
        aoww_sim_naval_air::aircraft_designs::aircraft_type_kind(types)
    }

    pub(crate) fn catalog_design_valid(w: &World, owner: CountryId, d: &EquipmentDesign) -> bool {
        aoww_sim_naval_air::aircraft_designs::catalog_design_valid(w, &CORE_NAVAL_AIR_HOST, owner, d)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn aircraft_strike_stat_at(w: &World, wing: &AirWing, province: usize, key: &str) -> f64 {
        let total = aircraft_wing_batches(w, wing)
            .into_iter()
            .filter(|&(id, n)| n > 0 && aircraft_batch_reaches(w, wing, id, province))
            .map(|(id, n)| n as f64 * aircraft_batch_payload(w, wing, id, key))
            .sum::<f64>();
        total * aircraft_sortie_stat_factor(w, wing)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_completed_sorties_at(w: &World, wing: &AirWing, province: usize) -> f64 {
        let mut physical = 0u64;
        let mut completed = 0.0;
        for (id, n) in aircraft_wing_batches(w, wing).into_iter().filter(|&(id, n)| n > 0 && aircraft_batch_reaches(w, wing, id, province))
        {
            physical += n as u64;
            completed += n as f64 * crate::sim::air_hour_runtime::air_batch_mission_completion(w, wing.id, id);
        }
        if physical == 0 { 0.0 } else { aircraft_sorties_at(w, wing, province) as f64 * (completed / physical as f64) }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_ground_support_at(w: &World, owner: CountryId, province: usize, hour: u32) -> (f32, f32) {
        if !crate::sim::air_operations::is_night(&w.st.map, province, hour) {
            return aircraft_ground_support_daylight(w, owner, province);
        }
        aircraft_ground_support_night(w, owner, province)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_ground_support_night(world: &World, owner: CountryId, province: usize) -> (f32, f32) {
        let Some(&zone) = world.st.prov_air_zone.get(province) else {
            return (0.0, 0.0);
        };
        let mut planes = 0.0;
        let mut attack = 0.0;
        for wing in world.air.wings.iter().filter(|w| {
            w.owner == owner
                && w.target_zone == Some(zone)
                && w.mission == AirMission::CloseAirSupport
                && crate::sim::air_hour_runtime::air_hour_wing_combat_allowed(world, w.id)
                && crate::sim::air_hour_runtime::air_cas_attack_allowed(world, w.id)
                && (w.wing_type == AirWingType::CAS || aircraft_wing_mission_supported(world, w) == Some(true))
        }) {
            let night = aircraft_cas_night_effect(world, wing);
            planes += aircraft_completed_sorties_at(world, wing, province) * night;
            attack += aircraft_completed_strike_stat_at(world, wing, province, "air_ground_attack") * night;
        }
        (planes as f32, attack as f32)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn aircraft_ground_support_daylight(world: &World, owner: CountryId, province: usize) -> (f32, f32) {
        let Some(&zone) = world.st.prov_air_zone.get(province) else { return (0.0, 0.0) };
        let mut planes = 0.0;
        let mut attack = 0.0;
        for wing in world.air.wings.iter().filter(|w| {
            w.owner == owner
                && w.target_zone == Some(zone)
                && w.mission == AirMission::CloseAirSupport
                && crate::sim::air_hour_runtime::air_hour_wing_combat_allowed(world, w.id)
                && crate::sim::air_hour_runtime::air_cas_attack_allowed(world, w.id)
                && (w.wing_type == AirWingType::CAS || aircraft_wing_mission_supported(world, w) == Some(true))
        }) {
            planes += aircraft_completed_sorties_at(world, wing, province);
            attack += aircraft_completed_strike_stat_at(world, wing, province, "air_ground_attack");
        }
        (planes as f32, attack as f32)
    }

    struct AircraftGates<'w> {
        w: &'w World,
        owner: u16,
        reserved_xp: i32,
        parent: Option<&'w BTreeMap<String, String>>,
        licensed_parent: Option<u32>,
        xp_factor: f64,
        priced_xp: Option<i32>,
    }

    impl GateContext for AircraftGates<'_> {
        fn parent_modules(&self) -> Option<&BTreeMap<String, String>> {
            self.parent
        }
        fn aircraft_semantics_rules(&self) -> Option<(f64, bool)> {
            Some((self.w.st.defines.aircraft_thrust_weight_agility_factor, self.w.st.defines.aircraft_single_naval_armament_category))
        }
        fn has_dlc(&self, name: &str) -> Option<bool> {
            Some(self.w.st.installed_dlcs.contains(name))
        }
        fn airframe_tech_unlocked(&self, airframe_id: &str) -> Option<bool> {
            Some(
                self.licensed_parent.is_some()
                    || crate::sim::equipment_designs::design_type_unlocked(self.w, aoww_types::CountryId(self.owner), airframe_id),
            )
        }
        fn module_tech_unlocked(&self, module_id: &str) -> Option<bool> {
            let researched = self.w.research.researched.get(self.owner as usize)?;
            Some(
                self.licensed_parent.is_some() && self.parent.is_some_and(|p| p.values().any(|m| m == module_id))
                    || self.w.st.tech.module_unlocked(researched, module_id),
            )
        }
        fn evaluate_trigger(&self, script: &Script) -> Option<bool> {
            crate::script::conditions::trigger(self.w, script, self.owner)
        }
        fn air_experience_hundredths(&self) -> Option<i64> {
            self.w.air.experience.get(self.owner as usize).map(|&xp| {
                let available = xp as i64 - self.reserved_xp as i64;
                if let Some(fee) = self.priced_xp {
                    return if available >= fee as i64 { i64::MAX } else { -1 };
                }
                if self.xp_factor == 0.0 && available >= 0 {
                    i64::MAX
                } else {
                    aoww_types::cast::f64_to_i64((available as f64 / self.xp_factor).floor())
                }
            })
        }
        fn xp_rules(&self) -> Option<XpRules> {
            let d = &self.w.st.defines;
            Some(XpRules {
                add: d.module_add_xp as i64,
                replace: d.module_replace_xp as i64,
                convert: d.module_convert_xp as i64,
                remove: d.module_remove_xp as i64,
            })
        }
        fn design_name_taken(&self, name: &str) -> Option<bool> {
            Some(self.w.equipment.equipment_designs.get(self.owner as usize)?.iter().any(|d| !d.retired && d.name == name))
        }
    }

    pub fn aircraft_preview_with_mio(
        w: &World,
        owner: CountryId,
        airframe: &str,
        modules: &BTreeMap<String, String>,
        mio: Option<u32>,
    ) -> Result<SubmissionPreview, CommandError> {
        let draft = aircraft_draft(w, airframe, modules)?;
        let catalog = aircraft_catalog(w).ok_or(CommandError::Invalid("this game has no aircraft catalog"))?;
        if owner.index() >= w.st.n_countries {
            return Err(CommandError::Invalid("invalid design owner"));
        }
        let kind = aircraft_kind(w, airframe, modules);
        if mio.is_some_and(|m| {
            kind.is_none_or(|kind| !crate::sim::mio::mio_can_design_equipment(w, aoww_types::CountryId(owner.raw()), airframe, kind, m))
        }) {
            return Err(CommandError::Forbidden("MIO cannot design this aircraft"));
        }
        let extra = mio.map_or(0, |m| mio_design_change_xp(w, m));
        let categories = catalog
            .semantics(
                airframe,
                modules,
                w.st.defines.aircraft_thrust_weight_agility_factor,
                w.st.defines.aircraft_single_naval_armament_category,
            )
            .map(|s| s.types)
            .unwrap_or_default();
        let mut gates = AircraftGates {
            w,
            owner: owner.raw(),
            reserved_xp: extra,
            parent: None,
            licensed_parent: None,
            xp_factor: 0.0,
            priced_xp: None,
        };
        let probe = submit_preview(catalog, &draft, &gates);
        let price = probe.xp_cost_hundredths.map(|raw| aircraft_design_priced_xp(w, owner, airframe, &categories, raw, 1.0)).transpose()?;
        gates.priced_xp = price.map(|p| p.0);
        let mut preview = submit_preview(catalog, &draft, &gates);
        preview.xp_cost_hundredths = price.and_then(|p| p.0.checked_add(extra)).map(|n| n as i64);
        let rewards = equipment_reward_snapshot(w, owner, airframe, &categories, None, false);
        let mio_bonus = mio.zip(kind).map(|(m, kind)| mio_design_equipment_bonus(w, m, airframe, kind)).unwrap_or_default();
        apply_aircraft_preview_bonus(&mut preview, &rewards.combined(&mio_bonus))?;
        Ok(preview)
    }

    pub fn create_aircraft_design(
        w: &mut World,
        owner: CountryId,
        airframe: &str,
        name: &str,
        modules: &BTreeMap<String, String>,
    ) -> Result<(u32, i32), CommandError> {
        create_aircraft_design_with_mio(w, owner, airframe, name, modules, None)
    }

    pub fn create_aircraft_design_with_mio(
        w: &mut World,
        owner: CountryId,
        airframe: &str,
        name: &str,
        modules: &BTreeMap<String, String>,
        mio: Option<u32>,
    ) -> Result<(u32, i32), CommandError> {
        commit_aircraft_design(w, owner, airframe, name, modules, None, mio)
    }

    pub fn preview_derived_aircraft_design(
        w: &World,
        owner: CountryId,
        parent: u32,
        modules: &BTreeMap<String, String>,
        mio: Option<u32>,
    ) -> Result<SubmissionPreview, CommandError> {
        let (airframe, config, selected) = aircraft_parent_setup(w, owner, parent, modules, mio)?;
        let kind = aircraft_kind(w, &airframe, &config).ok_or(CommandError::Forbidden("unsupported aircraft loadout"))?;
        if selected.is_some_and(|m| !crate::sim::mio::mio_can_design_equipment(w, aoww_types::CountryId(owner.raw()), &airframe, kind, m)) {
            return Err(CommandError::Forbidden("MIO cannot design this aircraft"));
        }
        let previous = crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), parent)
            .ok_or(CommandError::Forbidden("unknown parent aircraft design"))?;
        let extra = licensed_mio_change_xp(w, owner, parent, false, selected);
        let draft = aircraft_draft(w, &airframe, &config)?;
        let licensed_parent = has_licensed_design_origin(w, owner, parent).then_some(parent);
        let licensed = licensed_upgrade_xp_factor(w, owner, parent, false);
        let catalog = aircraft_catalog(w).ok_or(CommandError::Forbidden("aircraft catalog missing"))?;
        let categories = catalog
            .semantics(
                &airframe,
                &config,
                w.st.defines.aircraft_thrust_weight_agility_factor,
                w.st.defines.aircraft_single_naval_armament_category,
            )
            .map(|s| s.types)
            .unwrap_or_default();
        let mut gates = AircraftGates {
            w,
            owner: owner.raw(),
            reserved_xp: extra,
            parent: Some(&previous.plan.modules),
            licensed_parent,
            xp_factor: 0.0,
            priced_xp: None,
        };
        let probe = submit_preview(catalog, &draft, &gates);
        let price =
            probe.xp_cost_hundredths.map(|raw| aircraft_design_priced_xp(w, owner, &airframe, &categories, raw, licensed)).transpose()?;
        gates.priced_xp = price.map(|p| p.0);
        let mut p = submit_preview(catalog, &draft, &gates);
        p.xp_cost_hundredths = price.and_then(|p| p.0.checked_add(extra)).map(|n| n as i64);
        let mio_bonus = selected
            .map(|m| mio_design_equipment_bonus(w, m, &airframe, kind))
            .or_else(|| licensed_foreign_equipment_snapshot(w, owner, parent).map(|d| d.mio_equipment_bonus.clone()))
            .unwrap_or_default();
        let rewards = equipment_reward_snapshot(w, owner, &airframe, &categories, Some(&previous.equipment_rewards), false);
        apply_aircraft_preview_bonus(&mut p, &rewards.combined(&mio_bonus))?;
        Ok(p)
    }

    pub fn create_derived_aircraft_design(
        w: &mut World,
        owner: CountryId,
        parent: u32,
        name: &str,
        modules: &BTreeMap<String, String>,
        mio: Option<u32>,
    ) -> Result<(u32, i32), CommandError> {
        let (airframe, config, selected) = aircraft_parent_setup(w, owner, parent, modules, mio)?;
        commit_aircraft_design(w, owner, &airframe, name, &config, Some(parent), selected)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn aircraft_preview(
        w: &World,
        owner: CountryId,
        airframe: &str,
        modules: &BTreeMap<String, String>,
    ) -> Result<SubmissionPreview, CommandError> {
        aircraft_preview_with_mio(w, owner, airframe, modules, None)
    }

    fn aircraft_draft(w: &World, airframe: &str, modules: &BTreeMap<String, String>) -> Result<AircraftDraft, CommandError> {
        let catalog = aircraft_catalog(w).ok_or(CommandError::Invalid("this game has no aircraft catalog"))?;
        let mut draft = AircraftDraft::new(catalog, airframe).map_err(|e| CommandError::invalid(e.to_string()))?;
        for (slot, module) in modules {
            if module == crate::aircraft_catalog::EMPTY_MODULE {
                draft.set_empty(catalog, slot).map_err(|e| CommandError::invalid(e.to_string()))?;
            } else {
                draft.set_module(catalog, slot, module).map_err(|e| CommandError::invalid(e.to_string()))?;
            }
        }
        Ok(draft)
    }

    fn aircraft_parent_setup(
        w: &World,
        owner: CountryId,
        parent: u32,
        changes: &BTreeMap<String, String>,
        mio: Option<u32>,
    ) -> Result<(String, BTreeMap<String, String>, Option<u32>), CommandError> {
        let d = crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), parent)
            .filter(|d| {
                !d.retired
                    && d.kind.is_some_and(|k| {
                        matches!(
                            k,
                            EquipmentType::Fighter
                                | EquipmentType::Cas
                                | EquipmentType::Bomber
                                | EquipmentType::Scout
                                | EquipmentType::Transport
                        )
                    })
            })
            .ok_or(CommandError::Invalid("parent aircraft is not owned by country"))?;
        if aircraft_catalog(w).is_none_or(|c| !c.airframes.contains_key(&d.plan.equipment)) {
            return Err(CommandError::Forbidden("parent aircraft is not modular"));
        }
        let mut config = d.plan.modules.clone();
        config.extend(changes.iter().map(|(s, m)| (s.clone(), m.clone())));
        let inherited = if licensed_foreign_equipment_snapshot(w, owner, parent).is_some() {
            None
        } else {
            d.design_team
                .map(|org| {
                    w.production
                        .mio
                        .mios
                        .binary_search_by_key(&(owner, org), |m| (CountryId(m.country), m.org))
                        .map(|i| aoww_types::cast::to_u32(i))
                        .map_err(|_| CommandError::Forbidden("parent aircraft MIO is unavailable"))
                })
                .transpose()?
        };
        Ok((d.plan.equipment.clone(), config, mio.or(inherited)))
    }

    fn apply_aircraft_preview_bonus(preview: &mut SubmissionPreview, bonus: &BTreeMap<String, f64>) -> Result<(), CommandError> {
        if bonus.values().any(|v| !v.is_finite()) {
            return Err(CommandError::Invalid("invalid MIO equipment bonus"));
        }
        if let Some(stats) = preview.stat_preview.as_mut() {
            for (key, value) in &mut stats.totals {
                *value *= (1.0 + bonus.get(key).copied().unwrap_or(0.0)).max(0.0);
            }
        }
        preview.production_cost_ic_hundredths = preview.production_cost_ic_hundredths.map(|n| {
            aoww_types::cast::f64_to_i64((n as f64 * (1.0 + bonus.get("build_cost_ic").copied().unwrap_or(0.0)).max(0.0)).round().max(1.0))
        });
        Ok(())
    }

    fn commit_aircraft_design(
        world: &mut World,
        owner: CountryId,
        airframe: &str,
        name: &str,
        modules: &BTreeMap<String, String>,
        parent: Option<u32>,
        mio: Option<u32>,
    ) -> Result<(u32, i32), CommandError> {
        let draft = aircraft_draft(world, airframe, modules)?;
        let catalog = aircraft_catalog(world).ok_or(CommandError::Invalid("this game has no aircraft catalog"))?;
        if owner.index() >= world.st.n_countries || !world.alive.get(owner.index()).copied().unwrap_or(false) {
            return Err(CommandError::Invalid("invalid design owner"));
        }
        let kind = aircraft_kind(world, airframe, modules).ok_or(CommandError::Forbidden("unsupported aircraft role"))?;
        if mio.is_some_and(|m| !crate::sim::mio::mio_can_design_equipment(world, aoww_types::CountryId(owner.raw()), airframe, kind, m)) {
            return Err(CommandError::Forbidden("MIO cannot design this aircraft"));
        }
        let previous = parent
            .map(|id| {
                crate::sim::equipment_designs::equipment_design(world, aoww_types::CountryId(owner.raw()), id)
                    .ok_or(CommandError::Invalid("parent aircraft not owned"))
            })
            .transpose()?;
        let foreign =
            if mio.is_none() { parent.and_then(|id| licensed_foreign_equipment_snapshot(world, owner, id)).cloned() } else { None };
        let licensed_parent = parent.filter(|&id| has_licensed_design_origin(world, owner, id));
        let licensed = licensed_upgrade_xp_factor(world, owner, parent.unwrap_or(0), false);
        let extra = licensed_mio_change_xp(world, owner, parent.unwrap_or(0), false, mio);
        let categories = catalog
            .semantics(
                airframe,
                modules,
                world.st.defines.aircraft_thrust_weight_agility_factor,
                world.st.defines.aircraft_single_naval_armament_category,
            )
            .map(|s| s.types)
            .unwrap_or_default();
        let mut gates = AircraftGates {
            w: world,
            owner: owner.raw(),
            reserved_xp: extra,
            parent: previous.map(|d| &d.plan.modules),
            licensed_parent,
            xp_factor: 0.0,
            priced_xp: None,
        };
        let probe = submit_preview(catalog, &draft, &gates);
        let price = probe
            .xp_cost_hundredths
            .map(|raw| aircraft_design_priced_xp(world, owner, airframe, &categories, raw, licensed))
            .transpose()?;
        gates.priced_xp = price.map(|p| p.0);
        let plan = prepare_commit(catalog, &draft, &gates, name).map_err(|e| CommandError::invalid(e.to_string()))?;
        let semantics = catalog
            .semantics(
                airframe,
                &plan.config,
                world.st.defines.aircraft_thrust_weight_agility_factor,
                world.st.defines.aircraft_single_naval_armament_category,
            )
            .map_err(CommandError::invalid)?;
        let kind = aircraft_kind(world, airframe, &plan.config)
            .ok_or(CommandError::Forbidden("this airframe is not produced as a fighter, CAS, bomber or transport"))?;
        let mut resources = [0i32; res::N];
        for (name, &amount) in &plan.resources {
            let i = res::NAMES.iter().position(|n| n == name).ok_or_else(|| CommandError::invalid(format!("unknown resource {name}")))?;
            let val = i32::try_from(amount).map_err(|_| CommandError::Invalid("resource cost out of range"))?;
            if let Some(slot) = resources.get_mut(i) {
                *slot = val;
            }
        }
        let (base_xp, discount) = aircraft_design_priced_xp(world, owner, airframe, &semantics.types, plan.xp_cost_hundredths, licensed)?;
        let xp = base_xp.checked_add(extra).ok_or(CommandError::Invalid("experience cost out of range"))?;
        if world.air.experience.get(owner.index()).copied().unwrap_or(0) < xp {
            return Err(CommandError::Forbidden("insufficient air experience for licensed design"));
        }
        let ic_cost = plan.ic_cost_hundredths;
        let designs = world.equipment.equipment_designs.get(owner.index()).map(Vec::as_slice).unwrap_or(&[]);
        let version = designs
            .iter()
            .filter(|d| !d.retired && d.plan.equipment == airframe)
            .map(|d| d.version)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(CommandError::Invalid("design version overflow"))?;
        let id = world.equipment.next_design_id;
        let next = id.checked_add(1).ok_or(CommandError::Invalid("design id overflow"))?;
        let mut design = EquipmentDesign {
            id,
            version,
            name: plan.name.clone(),
            kind: Some(kind),
            ready: licensed_parent.is_some()
                || crate::sim::equipment_designs::design_type_unlocked(world, aoww_types::CountryId(owner.raw()), airframe),
            allow_without_tech: licensed_parent.is_some(),
            plan: DesignPlan {
                equipment: airframe.to_owned(),
                modules: plan.config.clone(),
                upgrades: BTreeMap::new(),
                stats: plan.stat_preview.totals.clone(),
                resources,
                ic_cost,
                complete: true,
            },
            ..Default::default()
        };
        if let Some(m) = mio {
            design.design_team = Some(world.production.mio.mios.get(m as usize).ok_or(CommandError::Invalid("unknown MIO"))?.org);
            design.mio_equipment_bonus = mio_design_equipment_bonus(world, m, airframe, kind);
            if design.mio_equipment_bonus.values().any(|v| !v.is_finite()) {
                return Err(CommandError::Invalid("invalid MIO equipment bonus"));
            }
        }
        if let Some(source) = foreign {
            design.design_team = source.design_team;
            design.mio_equipment_bonus = source.mio_equipment_bonus;
        }
        design.equipment_rewards =
            equipment_reward_snapshot(world, owner, airframe, &semantics.types, previous.map(|d| &d.equipment_rewards), false);
        let org = mio.and_then(|m| world.production.mio.mios.get(m as usize)).map(|m| m.org);
        let profile = AircraftDesignProfile {
            design: id,
            parent: parent.unwrap_or(0),
            xp_paid: xp,
            thrust_factor: world.st.defines.aircraft_thrust_weight_agility_factor,
            single_naval: world.st.defines.aircraft_single_naval_armament_category,
            allowed_missions: semantics.allowed_missions,
            types: semantics.types,
            missions: semantics.missions,
        };
        if let Some(slot) = world.air.experience.get_mut(owner.index()) {
            *slot -= xp;
        }
        if let Some(slot) = world.equipment.equipment_designs.get_mut(owner.index()) {
            slot.push(design);
        }
        world.air.air_service.aircraft_design_profiles.push(profile);
        world.equipment.next_design_id = next;
        if let Some(parent) = parent {
            record_licensed_derivative_with_mio(world, owner, id, parent, false, mio.is_some())?;
        }
        if let Some(org) = org {
            assigned_variant_mio(world, owner, org);
        }
        consume_design_template_bonus(world, owner, discount)?;
        Ok((id, xp))
    }

    fn aircraft_design_priced_xp(
        w: &World,
        owner: CountryId,
        equipment: &str,
        categories: &[String],
        raw: i64,
        licensed: f64,
    ) -> Result<(i32, Option<u64>), CommandError> {
        let base = country_equipment_design_xp(w, owner, raw as f64 * licensed, 1)?;
        design_template_bonus_preview(w, owner, equipment, categories, base)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn aircraft_test_world() -> World {
        crate::testkit::aircraft::fixture()
    }
}
