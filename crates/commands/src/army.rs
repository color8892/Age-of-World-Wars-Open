use super::{ArmyPlan, CountryId, DivisionTemplate, LineKind, TacticalDirective};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ArmyCommand {
    /// Move these divisions (ids) of `owner` to `target`.
    Move {
        owner: CountryId,
        divisions: Vec<u32>,
        target: u32,
    },
    /// Hand these divisions back to the AI.
    Release {
        owner: CountryId,
        divisions: Vec<u32>,
    },
    /// Spread these divisions along `owner`'s border with `enemy` (a front line).
    Front {
        owner: CountryId,
        divisions: Vec<u32>,
        enemy: CountryId,
    },
    /// Activate tactical directive (ForceAttack or LastStand) for divisions.
    Directive {
        owner: CountryId,
        divisions: Vec<u32>,
        directive: TacticalDirective,
    },
    /// Create a custom division template for a country.
    CreateTemplate {
        owner: CountryId,
        template: DivisionTemplate,
    },
    CopyTemplate {
        owner: CountryId,
        index: u8,
        expected: DivisionTemplate,
        name: String,
    },
    /// Replace a country's existing division template while keeping its id.
    UpdateTemplate {
        owner: CountryId,
        index: u8,
        template: DivisionTemplate,
    },
    /// Apply a model preference only if the saved template still matches the UI.
    SetTemplateEquipmentPolicy {
        owner: CountryId,
        index: u8,
        expected: DivisionTemplate,
        kind: usize,
        design: u32,
        automatic: bool,
        strict: bool,
    },
    /// A template's model priority (issued first, best first) and blocked models for one category,
    /// applied only if the saved template still matches the UI.
    SetTemplateEquipmentPriority {
        owner: CountryId,
        index: u8,
        expected: DivisionTemplate,
        kind: usize,
        order: Vec<u32>,
        blocked: Vec<u32>,
        automatic: bool,
        strict: bool,
    },
    /// Delete a division template by its index; refused while any division or
    /// training entry uses it.
    DeleteTemplate {
        owner: CountryId,
        index: u8,
    },
    /// Transactional conversion uses the same stock, manpower and special-force rules as the CLI.
    ConvertDivisions {
        owner: CountryId,
        template: u8,
        divisions: Vec<u32>,
    },
    /// Assign a division template to occupation duty.
    SetGarrisonTemplate {
        owner: CountryId,
        template: u8,
    },
    /// Create an army (a named group of divisions) for `owner`.
    CreateArmy {
        owner: CountryId,
        name: String,
    },
    /// Atomically create an army and attach these existing divisions to it.
    CreateArmyWithDivisions {
        owner: CountryId,
        name: String,
        divisions: Vec<u32>,
    },
    /// Rename an army.
    RenameArmy {
        owner: CountryId,
        army_id: u32,
        name: String,
    },
    /// Disband an army; its divisions go back to the AI.
    DeleteArmy {
        owner: CountryId,
        army_id: u32,
    },
    /// Give an army a commander (a character index), or none.
    SetArmyGeneral {
        owner: CountryId,
        army_id: u32,
        general: Option<u32>,
    },
    /// Create an army group (several armies under a field marshal).
    CreateArmyGroup {
        owner: CountryId,
        name: String,
    },
    /// Rename an army group.
    RenameArmyGroup {
        owner: CountryId,
        group_id: u32,
        name: String,
    },
    /// Disband an army group; its armies continue ungrouped.
    DeleteArmyGroup {
        owner: CountryId,
        group_id: u32,
    },
    /// Give an army group a field marshal (a character index), or none.
    SetGroupMarshal {
        owner: CountryId,
        group_id: u32,
        marshal: Option<u32>,
    },
    /// Put these armies into the group (they leave any other group first).
    AddArmiesToGroup {
        owner: CountryId,
        group_id: u32,
        armies: Vec<u32>,
    },
    /// Take an army out of the group it is in, if any.
    RemoveArmyFromGroup {
        owner: CountryId,
        army_id: u32,
    },
    /// Add these divisions (ids) to an army, or move them out when `army_id`
    /// is the army they are already in (the caller uses `RemoveFromArmy`).
    AddToArmy {
        owner: CountryId,
        army_id: u32,
        divisions: Vec<u32>,
    },
    /// Take these divisions out of their army; they hold in place.
    RemoveFromArmy {
        owner: CountryId,
        divisions: Vec<u32>,
    },
    /// Give an army a plan: a front against `enemy`, or a move to `target`.
    SetArmyPlan {
        owner: CountryId,
        army_id: u32,
        plan: ArmyPlan,
    },
    /// Start or pause an army's plan.
    SetArmyPlanExecuting {
        owner: CountryId,
        army_id: u32,
        executing: bool,
    },
    /// Start or stop field exercise for an army; starting pauses its plan.
    SetArmyExercise {
        owner: CountryId,
        army_id: u32,
        exercising: bool,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum BattlePlanCommand {
    /// Draw a battle plan through the clicked `points` and assign `divisions` to it.
    /// Draws a line. Front and fallback lines take `divisions`; an offensive
    /// line or spearhead hangs off `parent` (default: the nearest front line).
    CreateBattlePlan {
        owner: CountryId,
        kind: LineKind,
        points: Vec<u32>,
        divisions: Vec<u32>,
        parent: Option<u32>,
    },
    /// The execute button: starts (or stops) every plan of `owner`.
    ExecuteBattlePlans {
        owner: CountryId,
        execute: bool,
    },
    DeleteBattlePlan {
        owner: CountryId,
        plan_id: u32,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ParadropCommand {
    /// Drop a paratrooper division from idle transport wings onto a province (C3).
    Paradrop {
        owner: CountryId,
        division: u32,
        target: u32,
    },
    /// Plan an airborne invasion of `target` with these divisions; it needs its preparation days (C4b).
    CreateAirInvasion {
        owner: CountryId,
        target: u32,
        divisions: Vec<u32>,
    },
    /// Launch a prepared airborne invasion: its divisions are paradropped.
    ExecuteAirInvasion {
        owner: CountryId,
        plan: u32,
    },
    CancelAirInvasion {
        owner: CountryId,
        plan: u32,
    },
    SetAirInvasionTransports {
        owner: CountryId,
        plan: u32,
        wings: Vec<u32>,
    },
}
