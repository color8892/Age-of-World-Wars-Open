//! Borrowed views of the World for the politics rules (World split plan, step 7).
//!
//! A politics rule takes the state it changes as a `*Mut` and the state it reads as a `*Read`, so
//! the compiler holds it to those fields. The `split_*` functions here are the only places in
//! these rules that borrow another domain's `World` fields mutably, and the architecture check
//! counts each such borrow.
//!
//! The naming follows the other domains (see `aoww_sim_personnel::world_view`):
//! - `<Domain>Mut` and `<Domain>Read` hold the borrowed fields; `split` makes both at once.
//! - A rule that only needs the views is `<rule>_in(&mut <Domain>Mut, &<Domain>Read, ..)`.
//! - `<rule>(w: &mut World, ..)` stays as a short adapter for callers that hold the whole World.
//!
//! The fields are not moved: `World`, its saves and the order of every write stay as they were.
use aoww_country::experience::ExperienceState;
use aoww_data::modifiers::CountryMods;
use aoww_types::CountryId;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::state::player_journal::PlayerCommandJournal;
use aoww_world::types::Division;
use aoww_world::{
    AirState, ArmyCommandState, CountryRuntime, EventQueueState, NavalState, PeopleState, SpecialProjectState, Static, TransitState, World,
};

/// Special projects: breakthrough points, scientists, facilities and project progress. They sit in
/// `strategic.special_projects`, but only the politics rules change them.
pub struct SpecialProjectsMut<'a> {
    pub sp: &'a mut SpecialProjectState,
}

/// What the special-project rules read.
#[derive(Clone, Copy)]
pub struct SpecialProjectsRead<'a> {
    pub st: &'a Static,
    pub controller: &'a [CountryId],
    /// `people`: the characters behind the scientists (politics' own).
    pub people: &'a PeopleState,
}

/// Borrow the special-project views out of the World. The two never overlap.
pub fn split_special_projects(w: &mut World) -> (SpecialProjectsMut<'_>, SpecialProjectsRead<'_>) {
    (
        SpecialProjectsMut { sp: &mut w.strategic.special_projects },
        SpecialProjectsRead { st: &w.st, controller: &w.controller, people: &w.people },
    )
}

/// The national army, navy and air experience pools and their fractional carry.
pub struct BranchExperienceMut<'a> {
    /// `experience`: army and navy pools and the carry (politics' own).
    pub experience: &'a mut ExperienceState,
    /// `air.experience`: the national air pool, kept with the air state.
    pub air: &'a mut Vec<i32>,
}

/// What the experience rules read.
#[derive(Clone, Copy)]
pub struct BranchExperienceRead<'a> {
    pub st: &'a Static,
    pub alive: &'a [bool],
    pub country_mods: &'a [CountryMods],
}

/// Borrow the experience views out of the World. The two never overlap.
pub fn split_branch_experience(w: &mut World) -> (BranchExperienceMut<'_>, BranchExperienceRead<'_>) {
    (
        BranchExperienceMut { experience: &mut w.experience, air: &mut w.air.experience },
        BranchExperienceRead { st: &w.st, alive: &w.alive, country_mods: &w.countries.country_mods },
    )
}

/// The forces that change hands when a country splits in a civil war, falls, goes into exile or
/// makes peace, and the commands its leaders hold. None of them is politics' own.
pub struct ForcesMut<'a> {
    /// `divisions` (land).
    pub divisions: &'a mut Vec<Division>,
    /// `army_command`: armies, army groups and the front line (land).
    pub army_command: &'a mut ArmyCommandState,
    /// `air`: air wings and the national fuel carry (naval-air).
    pub air: &'a mut AirState,
    /// `naval`: fleets, leader role timers and sea shipments (naval-air).
    pub naval: &'a mut NavalState,
    /// `logistics.transit`: divisions crossing the sea (naval-air).
    pub transit: &'a mut TransitState,
    /// `training_state.templates`: each country's division templates (personnel).
    pub templates: &'a mut Vec<Vec<DivisionTemplate>>,
}

/// What the force transfers read beside the forces themselves.
#[derive(Clone, Copy)]
pub struct ForcesRead<'a> {
    pub st: &'a Static,
    pub controller: &'a [CountryId],
    pub country_mods: &'a [CountryMods],
}

/// Borrow the force views out of the World. The two never overlap.
pub fn split_forces(w: &mut World) -> (ForcesMut<'_>, ForcesRead<'_>) {
    (
        ForcesMut {
            divisions: &mut w.divisions,
            army_command: &mut w.army_command,
            air: &mut w.air,
            naval: &mut w.naval,
            transit: &mut w.logistics.transit,
            templates: &mut w.training_state.templates,
        },
        ForcesRead { st: &w.st, controller: &w.controller, country_mods: &w.countries.country_mods },
    )
}

/// Core's per-country books that a civil war, an exile or a peace changes: who is alive, the
/// capitals, and the runtime tables (dynamic tags and their reservations).
pub struct CountryBooksMut<'a> {
    /// `alive` (Core).
    pub alive: &'a mut Vec<bool>,
    /// `capital` (Core).
    pub capital: &'a mut Vec<aoww_types::ProvinceId>,
    /// `countries` (Core).
    pub countries: &'a mut CountryRuntime,
}

/// What the country book rules read.
#[derive(Clone, Copy)]
pub struct CountryBooksRead<'a> {
    pub st: &'a Static,
    pub controller: &'a [CountryId],
    pub state_owner: &'a [CountryId],
}

/// Borrow the country book views out of the World. The two never overlap.
pub fn split_country_books(w: &mut World) -> (CountryBooksMut<'_>, CountryBooksRead<'_>) {
    (
        CountryBooksMut { alive: &mut w.alive, capital: &mut w.capital, countries: &mut w.countries },
        CountryBooksRead { st: &w.st, controller: &w.controller, state_owner: &w.state_owner },
    )
}

/// The lend-lease each country remembers receiving (`commerce.equipment_market.leased_ic`, the
/// economy's), which relations add to, fade and clear.
pub struct LeasedIcMut<'a> {
    /// (receiver, sender, thousandths of IC), sorted by receiver and sender.
    pub leased_ic: &'a mut Vec<(u16, u16, i64)>,
}

/// Borrow the remembered lend-lease out of the World, with the static data its rules read.
pub fn split_leased_ic(w: &mut World) -> (LeasedIcMut<'_>, &Static) {
    (LeasedIcMut { leased_ic: &mut w.commerce.equipment_market.leased_ic }, &w.st)
}

/// The player command journal (`session.player_command_journal`, Core's).
pub struct PlayerJournalMut<'a> {
    pub journal: &'a mut PlayerCommandJournal,
}

/// Borrow the player command journal out of the World, with the static data its rules read.
pub fn split_player_journal(w: &mut World) -> (PlayerJournalMut<'_>, &Static) {
    (PlayerJournalMut { journal: &mut w.session.player_command_journal }, &w.st)
}

/// The event queue (`event_queue`, Core's): the country and state `FROM` names while a block of
/// effects runs, and the notifications the front end drains. The politics rules set `FROM` before
/// they hand the World to an effect or trigger and put it back right after, at the same points as
/// before, so nothing is deferred.
pub struct EventQueueMut<'a> {
    pub event_queue: &'a mut EventQueueState,
}

/// Borrow the event queue out of the World, with the static data its rules read.
pub fn split_event_queue(w: &mut World) -> (EventQueueMut<'_>, &Static) {
    (EventQueueMut { event_queue: &mut w.event_queue }, &w.st)
}

/// The static modifiers placed on provinces (`state_grid.province_modifiers`, Core's), sorted by
/// province and modifier id.
pub struct ProvinceModifiersMut<'a> {
    pub modifiers: &'a mut Vec<(aoww_types::ProvinceId, String)>,
}

/// What the province modifier rules read.
#[derive(Clone, Copy)]
pub struct ProvinceModifiersRead<'a> {
    pub st: &'a Static,
    pub controller: &'a [CountryId],
}

/// Borrow the province modifier views out of the World. The two never overlap.
pub fn split_province_modifiers(w: &mut World) -> (ProvinceModifiersMut<'_>, ProvinceModifiersRead<'_>) {
    (
        ProvinceModifiersMut { modifiers: &mut w.state_grid.province_modifiers },
        ProvinceModifiersRead { st: &w.st, controller: &w.controller },
    )
}

/// Who controls each province (`controller`, Core's), which occupation hands back to the owner
/// when a war between the two ends.
pub struct ControlMut<'a> {
    pub controller: &'a mut Vec<CountryId>,
}

/// Borrow the province controllers out of the World, with the static data their rules read.
pub fn split_control(w: &mut World) -> (ControlMut<'_>, &Static) {
    (ControlMut { controller: &mut w.controller }, &w.st)
}
