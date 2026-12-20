//! Connect production and organization panels to live simulation rules.
use crate::model::economy_ui;
use crate::view::{Snapshot, economy_ui::*};
use aoww_commands::Command;
use aoww_world::World;

pub use economy_ui::trade_offers;

pub fn production_choices(bindings: &crate::Bindings, world: &World, owner: u16, category: ProductionCategory) -> Vec<Choice> {
    economy_ui::production_choices(bindings.industry, world, owner, category)
}

pub fn production_selection_commands(
    bindings: &crate::Bindings,
    world: &World,
    owner: u16,
    category: Option<ProductionCategory>,
    target_line: Option<u32>,
    choice: Choice,
) -> Result<Vec<Command>, String> {
    economy_ui::production_selection_commands(bindings.industry, world, owner, category, target_line, choice)
}

pub use economy_ui::daily_output;

/// Base factory-day production budget in hundredths of IC, before efficiency and cost.
#[cfg(any(test, feature = "test-support"))]
pub fn factory_daily_ic_budget() -> i64 {
    aoww_sim_economy::factory_capacity::EQUIPMENT_PER_FACTORY_DAY
}

pub use economy_ui::daily_output_with_cost;

pub use economy_ui::production_summary;

pub fn production_panel(
    bindings: &crate::Bindings,
    world: &World,
    snap: &Snapshot,
    owner: u16,
    category: Option<ProductionCategory>,
    target_line: Option<u32>,
) -> ProductionPanel {
    economy_ui::production_panel(bindings.industry, world, snap, owner, category, target_line)
}

pub fn production_conversion_options(bindings: &crate::Bindings, world: &World, owner: u16, line: u32) -> Vec<ConversionOption> {
    economy_ui::production_conversion_options(bindings.industry, world, owner, line)
}

pub fn state_details(bindings: &crate::Bindings, world: &World, snap: &Snapshot, player: u16, p: u32) -> Option<StateDetails> {
    economy_ui::state_details(bindings.industry, bindings.intel, aoww_world::vp_of, world, snap, player, p)
}

pub use economy_ui::supply_shortage;

pub use economy_ui::logistics_equipment;

pub fn land_production_weekly(bindings: &crate::Bindings, world: &World) -> Vec<[f64; aoww_logistics::lots::KINDS]> {
    economy_ui::land_production_weekly(bindings.industry, world)
}

pub use economy_ui::template_training_requirements;

pub use economy_ui::research_eligibility;

pub use economy_ui::research_state;

pub use economy_ui::research_status;

pub use economy_ui::production_line_equipment;

pub fn production_factory_adjustment(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    owner: u16,
    id: u32,
    delta: i32,
) -> Option<ProductionFactoryAdjustment> {
    economy_ui::production_factory_adjustment(bindings.industry, w, snap, owner, id, delta)
}

pub fn mio_rows(bindings: &crate::Bindings, w: &World, country: u16) -> Vec<MioRowView> {
    economy_ui::mio_rows(bindings.industry, w, country)
}

pub fn mio_organizations(bindings: &crate::Bindings, w: &World, owner: u16) -> Vec<MioOrganizationView> {
    economy_ui::mio_organizations(bindings.industry, w, owner)
}

pub fn mio_traits(bindings: &crate::Bindings, w: &World, owner: u16, token: &str) -> Result<Vec<MioTraitView>, String> {
    economy_ui::mio_traits(bindings.industry, w, owner, token)
}

pub fn mio_policies(bindings: &crate::Bindings, w: &World, owner: u16, token: &str) -> Result<Vec<MioPolicyView>, String> {
    economy_ui::mio_policies(bindings.industry, w, owner, token)
}

pub fn mio_trait_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    organization: &str,
    trait_token: &str,
) -> Result<Command, String> {
    economy_ui::mio_trait_command(bindings.industry, w, owner, organization, trait_token)
}

pub fn mio_policy_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    organization: &str,
    policy: Option<&str>,
) -> Result<Command, String> {
    economy_ui::mio_policy_command(bindings.industry, w, owner, organization, policy)
}

pub fn mio_panel(bindings: &crate::Bindings, w: &World, owner: u16, requested: Option<&str>) -> MioManagementPanel {
    economy_ui::mio_panel(bindings.industry, w, owner, requested)
}

pub fn mio_line_panel(bindings: &crate::Bindings, w: &World, owner: u16, requested: Option<&str>, line: Option<u32>) -> MioManagementPanel {
    economy_ui::mio_line_panel(bindings.industry, w, owner, requested, line)
}
