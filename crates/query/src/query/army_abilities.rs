//! Bind the standalone ability queries to the same host and errors as the dispatcher.
use crate::model::army_abilities::{self, Rules};
use crate::view::army_abilities::ArmyAbilitiesPanel;
use aoww_commands::Command;
use aoww_commands::CommandError;
use aoww_world::World;
use aoww_world::state::army_abilities::ArmyAbilityScope;
fn rules(bindings: &crate::Bindings) -> Rules {
    Rules { host: bindings.land, reason: |e| CommandError::from(e).to_string() }
}
pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> ArmyAbilitiesPanel {
    army_abilities::panel(rules(bindings), w, owner)
}
pub fn activate_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    scope: ArmyAbilityScope,
    ability: &str,
) -> Result<Command, String> {
    army_abilities::activate_command(rules(bindings), w, owner, scope, ability)
}
pub fn hq_deploy_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    scope: ArmyAbilityScope,
    template: u8,
    province: u32,
) -> Result<Command, String> {
    army_abilities::hq_deploy_command(rules(bindings), w, owner, scope, template, province)
}
pub fn hq_redeploy_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    scope: ArmyAbilityScope,
    division: u32,
) -> Result<Command, String> {
    army_abilities::hq_redeploy_command(rules(bindings), w, owner, scope, division)
}
pub use army_abilities::hq_proximity_command;
pub use army_abilities::hq_root_command;
pub use army_abilities::hq_withdraw_command;
pub fn validate_command(bindings: &crate::Bindings, w: &World, command: &Command) -> Result<(), String> {
    army_abilities::validate_command(rules(bindings), w, command)
}
