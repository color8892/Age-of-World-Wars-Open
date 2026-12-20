pub mod supportive_scientists {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_land::supportive_scientists::{SupportScientist, scientist_support};

    pub fn supportive_binding_active(w: &World, s: &SupportScientist) -> bool {
        aoww_sim_land::supportive_scientists::supportive_binding_active(w, &CORE_LAND_HOST, s)
    }

    pub fn supportive_scientists_for_project(w: &World, facility: u32, project: u16) -> Vec<&SupportScientist> {
        aoww_sim_land::supportive_scientists::supportive_scientists_for_project(w, &CORE_LAND_HOST, facility, project)
    }

    pub fn supportive_project_speed(w: &World, facility: u32, project: u16) -> f64 {
        aoww_sim_land::supportive_scientists::supportive_project_speed(w, &CORE_LAND_HOST, facility, project)
    }

    pub(crate) fn reconcile_supportive_scientists(w: &mut World) {
        aoww_sim_land::supportive_scientists::reconcile_supportive_scientists(w, &CORE_LAND_HOST);
    }

    pub(crate) fn can_support_faction_specialization(w: &World, country: CountryId, specialization: u8) -> bool {
        aoww_sim_land::supportive_scientists::can_support_faction_specialization(w, &CORE_LAND_HOST, country, specialization)
    }

    pub(crate) fn support_scientist(w: &mut World, country: CountryId, scientist: u32, facility: Option<u32>) -> Result<(), CommandError> {
        aoww_sim_land::supportive_scientists::support_scientist(w, &CORE_LAND_HOST, country, scientist, facility)
            .map_err(CommandError::from)
    }

    pub(in crate::sim) fn supportive_completion_xp(w: &World, facility: u32, project: u16) -> Vec<(usize, f64)> {
        aoww_sim_land::supportive_scientists::supportive_completion_xp(w, &CORE_LAND_HOST, facility, project)
    }

    pub(in crate::sim) fn share_supportive_iteration(w: &mut World, facility: u32, project: u16, gain: i64) {
        aoww_sim_land::supportive_scientists::share_supportive_iteration(w, &CORE_LAND_HOST, facility, project, gain);
    }

    pub(in crate::sim) fn supportive_tech_sharing(w: &World, country: CountryId, tech: u16) -> f64 {
        aoww_sim_land::supportive_scientists::supportive_tech_sharing(w, &CORE_LAND_HOST, country, tech)
    }

    pub(in crate::sim) fn supportive_scientists_valid(w: &World) -> bool {
        aoww_sim_land::supportive_scientists::supportive_scientists_valid(w, &CORE_LAND_HOST)
    }
}

pub(crate) mod armor_allocation {
    use crate::sim::KINDS;
    #[cfg(feature = "test-support")]
    pub(crate) use crate::sim::World;
    use crate::sim::equipment_inventory::EquipmentLots;
    use crate::sim::land_host::CORE_LAND_HOST;
    #[cfg(feature = "test-support")]
    pub use aoww_sim_land::armor_allocation::family_count;
    pub use aoww_sim_land::armor_allocation::{armor_models, family_ratio, mixed_armor_ready};
    use std::collections::BTreeMap;

    #[cfg(feature = "test-support")]
    pub fn draw_training_armor(w: &mut World, owner: usize, template: u8, held: &EquipmentLots) -> (i64, EquipmentLots) {
        let t = &w.training_state.templates[owner][template as usize];
        let allowed = crate::sim::equipment_refit::policy_allowed(w, crate::sim::CountryId(owner as u16), template, 3);
        let p = crate::sim::equipment_refit::preferred_equipment(w, crate::sim::CountryId(owner as u16), template, 3);
        let order = p.map(crate::sim::equipment_refit::EquipmentPolicy::order).unwrap_or_default();
        let strict = p.is_some_and(|p| p.strict);
        let models = armor_models(w).into_iter().filter(|(id, _)| allowed.contains(id) && (!strict || order.contains(id))).collect();
        let mut needs = t.armor_needs(&w.st.unit_data, crate::sim::FULL);
        for (a, n) in &mut needs {
            *n = (*n - family_count(held, &models, a)).max(0);
        }
        draw_families_in_order(
            &mut w.equipment.stockpiles[owner],
            &mut w.equipment.captured[owner],
            &mut w.equipment.named_inventory.stock[owner],
            &mut w.equipment.named_inventory.captured[owner],
            &models,
            &needs,
            t.foreign_equipment,
            &order,
        )
    }

    pub(in crate::sim) fn draw_families_in_order(
        stock: &mut [i64; KINDS],
        captured: &mut [i64; KINDS],
        named: &mut EquipmentLots,
        foreign: &mut EquipmentLots,
        models: &BTreeMap<u32, String>,
        needs: &BTreeMap<String, i64>,
        foreign_ok: bool,
        order: &[u32],
    ) -> (i64, EquipmentLots) {
        aoww_sim_land::armor_allocation::draw_families_in_order(
            &CORE_LAND_HOST,
            stock,
            captured,
            named,
            foreign,
            models,
            needs,
            foreign_ok,
            order,
        )
    }
}

pub(crate) mod exercise_attrition {
    use crate::sim::equipment_designs::EquipmentDesign;
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{Division, DivisionTemplate, KINDS, World, mio};
    pub use aoww_sim_land::exercise_attrition::{PlannedLoss, expected_attrition_loss};
    use std::collections::{BTreeMap, HashSet};

    pub(in crate::sim) fn anonymous_reliability_for(
        w: &World,
        owner: Option<u16>,
        t: &DivisionTemplate,
        enabled: &HashSet<&str>,
    ) -> [f64; KINDS] {
        aoww_sim_land::exercise_attrition::anonymous_reliability_for(w, &CORE_LAND_HOST, owner, t, enabled)
    }

    pub(in crate::sim) fn division_reliability_for(
        world: &World,
        owner: Option<u16>,
        t: &DivisionTemplate,
        enabled: &HashSet<&str>,
        upkeep: f32,
        mio: &[mio::MioEquipmentBonus; KINDS],
    ) -> f32 {
        aoww_sim_land::exercise_attrition::division_reliability_for(world, &CORE_LAND_HOST, owner, t, enabled, upkeep, mio)
    }

    pub(in crate::sim) fn division_physical_reliability(w: &World, d: &Division, upkeep: f32) -> f32 {
        aoww_sim_land::exercise_attrition::division_physical_reliability(w, &CORE_LAND_HOST, d, upkeep)
    }

    pub(in crate::sim) fn division_physical_reliability_from<'w>(
        w: &'w World,
        d: &Division,
        upkeep: f32,
        enabled: &HashSet<&str>,
        kinds: &BTreeMap<u32, usize>,
        held_and_anon: (&[i64; KINDS], &[f64; KINDS]),
        design_of: impl Fn(u32) -> Option<&'w EquipmentDesign>,
    ) -> f32 {
        aoww_sim_land::exercise_attrition::division_physical_reliability_from(
            w,
            &CORE_LAND_HOST,
            d,
            upkeep,
            enabled,
            kinds,
            held_and_anon,
            design_of,
        )
    }

    pub(in crate::sim) fn apply_exercise_attrition(w: &mut World, eligible: Vec<u32>) {
        aoww_sim_land::exercise_attrition::apply_exercise_attrition(w, &CORE_LAND_HOST, eligible);
    }
}

pub(crate) mod land_anti_air {
    use crate::sim::land_host::CORE_LAND_HOST;

    use crate::sim::{Bin, World};
    pub use aoww_sim_land::land_anti_air::CasAaExposure;

    pub(crate) fn settle_land_aa_losses(world: &mut World, rows: &[CasAaExposure]) -> bool {
        aoww_sim_land::land_anti_air::settle_land_aa_losses(world, &CORE_LAND_HOST, rows)
    }

    pub(crate) fn land_aa_receipts_valid(w: &World) -> bool {
        aoww_sim_land::land_anti_air::land_aa_receipts_valid(w, &CORE_LAND_HOST)
    }

    pub(crate) fn state_land_aa_receipts(w: &mut World, b: &mut Bin) {
        aoww_sim_land::land_anti_air::state_land_aa_receipts(w, &CORE_LAND_HOST, b);
    }
}

pub(crate) mod unit_doctrine_mastery {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub use aoww_sim_land::unit_doctrine_mastery::{
        CONTRIBUTION_SCALE, clear_theater_mastery_carry_country, state_theater_mastery_carry, theater_mastery_carry_valid,
    };
    use std::collections::BTreeMap;

    pub(crate) fn unit_mastery_rule<'a>(w: &'a World, owner: CountryId, track: &str) -> Option<&'a crate::doctrines::MasteryRule> {
        aoww_sim_land::unit_doctrine_mastery::unit_mastery_rule(w, &CORE_LAND_HOST, owner, track)
    }

    pub(crate) fn gain_land_unit_mastery(w: &mut World, exposure: &[(u32, u32)], training: bool) {
        aoww_sim_land::unit_doctrine_mastery::gain_land_unit_mastery(w, &CORE_LAND_HOST, exposure, training);
    }

    pub(crate) fn gain_unit_mastery_contributions_with_theater_recipients(
        w: &mut World,
        contribution: BTreeMap<(u16, String), u64>,
        shares: BTreeMap<(u16, String), Vec<(u16, f64)>>,
    ) {
        aoww_sim_land::unit_doctrine_mastery::gain_unit_mastery_contributions_with_theater_recipients(
            w,
            &CORE_LAND_HOST,
            contribution,
            shares,
        );
    }

    pub(crate) fn state_unit_mastery(w: &mut World, b: &mut Bin) {
        aoww_sim_land::unit_doctrine_mastery::state_unit_mastery(w, &CORE_LAND_HOST, b);
    }
}

pub mod volunteers {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_land::volunteers::{
        VolunteerDeployment, active_volunteer_count, has_due_volunteer, has_volunteers, next_volunteer_deadline, state_volunteers,
        volunteer_belligerent, volunteer_limit, volunteer_opinion_milli, volunteer_rows, volunteers_valid,
    };

    pub fn can_send_volunteers(w: &World, sender: CountryId, receiver: CountryId, ids: &[u32]) -> Result<(), CommandError> {
        aoww_sim_land::volunteers::can_send_volunteers(w, &CORE_LAND_HOST, sender, receiver, ids).map_err(CommandError::from)
    }

    pub(crate) fn send_volunteers(w: &mut World, sender: CountryId, receiver: CountryId, ids: &[u32]) -> Result<(), CommandError> {
        aoww_sim_land::volunteers::send_volunteers(w, &CORE_LAND_HOST, sender, receiver, ids).map_err(CommandError::from)
    }

    pub(crate) fn recall_volunteers(w: &mut World, sender: CountryId, receiver: CountryId) -> Result<(), CommandError> {
        aoww_sim_land::volunteers::recall_volunteers(w, &CORE_LAND_HOST, sender, receiver).map_err(CommandError::from)
    }

    pub(crate) fn clear_volunteers_country(w: &mut World, c: u16) {
        aoww_sim_land::volunteers::clear_volunteers_country(w, &CORE_LAND_HOST, c);
    }

    pub(crate) fn tick_volunteers(w: &mut World, hour: u64) {
        aoww_sim_land::volunteers::tick_volunteers(w, &CORE_LAND_HOST, hour);
    }
}
