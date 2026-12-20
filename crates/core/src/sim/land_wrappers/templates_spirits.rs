pub mod division_template {
    #[allow(unused_imports)]
    pub use aoww_sim_land::division_template::{
        DEFAULT_TEMPLATES, DivProfile, DivisionTemplate, LAND_TERRAINS, SpecialTerrain, TemplateCombat, country_training_days,
        equipment_slot, equipment_slot_of, experience_multiplier, production_shares, production_shares_for, tank_equipment_archetype,
        template_combat, template_combat_with_mods, template_from_oob, template_from_oob_with_units,
    };
}

pub(crate) mod support_companies {
    pub use aoww_sim_land::support_companies::{settle_casualties, support_of, support_with_ability, trickleback_valid};
}

pub(crate) mod template_locks {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{CountryId, World};
    pub use aoww_sim_land::template_locks::{set_country_template_lock, set_template_lock, state_template_locks, template_locked};

    pub(crate) fn delete_template_and_units(w: &mut World, owner: CountryId, index: u8, disband: bool) -> bool {
        aoww_sim_land::template_locks::delete_template_and_units(w, &CORE_LAND_HOST, owner, index, disband)
    }
}

pub(crate) mod military_spirit_cost {}

pub mod military_spirits {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_land::military_spirits::{MILITARY_SPIRIT_SLOTS, MilitarySpiritOption};

    pub fn military_spirit_check(w: &World, owner: CountryId, id: &str) -> Result<i32, CommandError> {
        aoww_sim_land::military_spirits::military_spirit_check(w, &CORE_LAND_HOST, owner, id).map_err(CommandError::from)
    }

    pub fn military_spirit_options(w: &World, owner: CountryId) -> Vec<MilitarySpiritOption> {
        aoww_sim_land::military_spirits::military_spirit_options(w, &CORE_LAND_HOST, owner)
    }

    pub(crate) fn set_military_spirit(w: &mut World, owner: CountryId, id: &str) -> Result<(), CommandError> {
        aoww_sim_land::military_spirits::set_military_spirit(w, &CORE_LAND_HOST, owner, id).map_err(CommandError::from)
    }
}

pub mod unit_medals {
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{CommandError, CountryId, World};
    pub use aoww_sim_land::unit_medals::{MEDALS_PER_DIVISION, tick_unit_medals, unit_medal_available, unit_medal_cost};

    pub(crate) fn award_unit_medal(w: &mut World, owner: CountryId, division: u32, medal: usize) -> Result<(), CommandError> {
        aoww_sim_land::unit_medals::award_unit_medal(w, &CORE_LAND_HOST, owner, division, medal).map_err(CommandError::from)
    }
}

pub(crate) mod theatres {
    pub use aoww_sim_land::theatres::border_distance;
}

pub(crate) mod zones {
    pub use aoww_sim_land::zones::{AirZoneMapping, Zones};

    pub(crate) fn build(map: &crate::map::MapData, data: &crate::game_data::GameData, states: &[crate::sim::State]) -> Zones {
        aoww_sim_land::zones::build(map, &data.regions, &data.defines, states)
    }
}

pub(crate) mod train_inventory {
    use crate::sim::equipment_inventory::EquipmentLots;
    use crate::sim::land_host::CORE_LAND_HOST;
    use crate::sim::{Bin, CountryId, World};

    pub(crate) fn train_inventory_valid(w: &World) -> bool {
        aoww_sim_land::train_inventory::train_inventory_valid(w, &CORE_LAND_HOST)
    }

    pub(crate) fn add_train_stock(w: &mut World, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String> {
        aoww_sim_land::train_inventory::add_train_stock(w, &CORE_LAND_HOST, owner, model, amount)
    }

    pub(crate) fn take_train_stock(w: &mut World, owner: CountryId, want: i64) -> Result<(i64, EquipmentLots), String> {
        aoww_sim_land::train_inventory::take_train_stock(w, &CORE_LAND_HOST, owner, want)
    }

    pub(crate) fn put_train_stock(w: &mut World, owner: CountryId, amount: i64, lots: EquipmentLots) -> Result<(), String> {
        aoww_sim_land::train_inventory::put_train_stock(w, &CORE_LAND_HOST, owner, amount, lots)
    }

    pub(crate) fn transfer_train_stock(w: &mut World, from: u16, to: u16, want: i64) -> Result<i64, String> {
        aoww_sim_land::train_inventory::transfer_train_stock(w, &CORE_LAND_HOST, from, to, want)
    }

    pub(crate) fn take_train_model_stock(w: &mut World, owner: CountryId, model: u32, want: i64) -> Result<(i64, EquipmentLots), String> {
        aoww_sim_land::train_inventory::take_train_model_stock(w, &CORE_LAND_HOST, owner, model, want)
    }

    pub(crate) fn state_train_inventory(w: &mut World, b: &mut Bin) {
        aoww_sim_land::train_inventory::state_train_inventory(w, &CORE_LAND_HOST, b);
    }
}
