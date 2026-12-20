use crate::sim::politics_host::CORE_POLITICS_HOST;
use crate::sim::{Command, CommandError, PeaceCommand, World};
pub use aoww_sim_politics::peace::{
    PEACE_DAYS, PeaceAction, PeaceBid, PeaceCombatCredit, PeaceCostModifier, PeaceError, PeaceParticipant, PeacePending, PeaceRules,
    WarCoalition, WarCoalitions, WarContribution, WarContributionKind, add_truce, truce_between, war_coalitions,
};

fn to_politics_peace_cmd(cmd: &PeaceCommand) -> aoww_sim_politics::peace::PeaceCommand {
    match cmd {
        PeaceCommand::PeaceTake { owner, defeated, states } => {
            aoww_sim_politics::peace::PeaceCommand::PeaceTake { owner: *owner, defeated: *defeated, states: states.clone() }
        }
        PeaceCommand::PeaceDone { owner, defeated } => {
            aoww_sim_politics::peace::PeaceCommand::PeaceDone { owner: *owner, defeated: *defeated }
        }
        PeaceCommand::PeaceDemand { owner, defeated, state, recipient, action } => aoww_sim_politics::peace::PeaceCommand::PeaceDemand {
            owner: *owner,
            defeated: *defeated,
            state: *state,
            recipient: *recipient,
            action: *action,
        },
        PeaceCommand::PeaceSubmit { owner, defeated } => {
            aoww_sim_politics::peace::PeaceCommand::PeaceSubmit { owner: *owner, defeated: *defeated }
        }
        PeaceCommand::PeaceWithdraw { owner, defeated, state } => {
            aoww_sim_politics::peace::PeaceCommand::PeaceWithdraw { owner: *owner, defeated: *defeated, state: *state }
        }
    }
}

fn to_command_error(err: PeaceError) -> CommandError {
    match err {
        PeaceError::NotFound(m) => CommandError::NotFound(m),
        PeaceError::Forbidden(m) => CommandError::Forbidden(m),
        PeaceError::Conflict(m) => CommandError::Conflict(m),
        PeaceError::Invalid(m) => CommandError::Invalid(m),
        PeaceError::Insufficient(m) => CommandError::insufficient(m),
    }
}

pub mod lifecycle {
    use crate::sim::politics_host::CORE_POLITICS_HOST;
    use crate::sim::{CommandError, World};
    pub use aoww_sim_politics::peace::lifecycle::{add_truce, truce_between};

    pub(crate) fn white_peace_deadline(w: &World) -> Result<u32, CommandError> {
        aoww_sim_politics::peace::lifecycle::white_peace_deadline(w).map_err(|e| match e {
            aoww_sim_politics::CommandError::Invalid(_) => CommandError::Invalid("negative native base truce duration"),
            _ => CommandError::Invalid("white-peace truce date exhausted"),
        })
    }

    pub(crate) fn make_white_peace(w: &mut World, a: u16, b: u16) -> Result<bool, String> {
        aoww_sim_politics::peace::lifecycle::make_white_peace(w, &CORE_POLITICS_HOST, a, b)
    }

    pub(crate) fn set_script_truce(w: &mut World, a: u16, b: u16, days: f64) -> Result<(), String> {
        aoww_sim_politics::peace::lifecycle::set_script_truce(w, a, b, days)
    }

    pub(crate) fn has_truce(w: &World, a: u16, b: u16) -> bool {
        aoww_sim_politics::peace::lifecycle::has_truce(w, a, b)
    }

    pub(crate) fn truce_break_cost(w: &World, joiner: u16, enemy: u16) -> Option<i32> {
        aoww_sim_politics::peace::lifecycle::truce_break_cost(w, joiner, enemy)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fire_peace_conference_action(w: &mut World, name: &str, winners: &[u16], losers: &[u16]) {
        aoww_sim_politics::peace::lifecycle::fire_peace_conference_action(w, &CORE_POLITICS_HOST, name, winners, losers);
    }

    pub(crate) fn settle_war_join(w: &mut World, joiner: u16, enemy: u16) -> bool {
        aoww_sim_politics::peace::lifecycle::settle_war_join(w, &CORE_POLITICS_HOST, joiner, enemy)
    }
}

pub(crate) mod limited {
    use crate::sim::World;
    use crate::sim::politics_host::CORE_POLITICS_HOST;

    pub(crate) fn start_script_peace_conference(
        w: &mut World,
        winner: u16,
        loser: u16,
        factor: f64,
        winner_scope: &str,
        loser_scope: &str,
    ) -> Result<bool, String> {
        aoww_sim_politics::peace::limited::start_script_peace_conference(
            w,
            &CORE_POLITICS_HOST,
            winner,
            loser,
            factor,
            winner_scope,
            loser_scope,
        )
    }

    #[allow(dead_code)]
    pub(crate) fn peace_references_country(w: &World, c: u16) -> bool {
        aoww_sim_politics::peace::limited::peace_references_country(w, c)
    }
}

pub(crate) fn hold_peace_conference(w: &mut World, c: u16) -> bool {
    aoww_sim_politics::peace::hold_peace_conference(w, &CORE_POLITICS_HOST, c)
}

pub fn peace_takeable(w: &World, defeated: u16) -> Vec<usize> {
    aoww_sim_politics::peace::peace_takeable(w, defeated)
}

pub fn peace_cost(w: &World, defeated: u16, bidder: u16, state: u32, recipient: u16, action: PeaceAction) -> Option<f64> {
    aoww_sim_politics::peace::peace_cost(w, &CORE_POLITICS_HOST, defeated, bidder, state, recipient, action)
}

pub fn peace_demand(
    w: &mut World,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    action: PeaceAction,
) -> Result<(), CommandError> {
    aoww_sim_politics::peace::peace_demand(w, &CORE_POLITICS_HOST, defeated, bidder, state, recipient, action).map_err(to_command_error)
}

pub fn peace_withdraw(w: &mut World, defeated: u16, bidder: u16, state: u32) {
    aoww_sim_politics::peace::peace_withdraw(w, defeated, bidder, state);
}

pub fn peace_submit(w: &mut World, defeated: u16, bidder: u16) {
    aoww_sim_politics::peace::peace_submit(w, defeated, bidder);
}

pub(crate) fn tick_peace_conferences(w: &mut World) {
    aoww_sim_politics::peace::tick_peace_conferences(w, &CORE_POLITICS_HOST);
}

pub fn peace_validate_command(w: &World, cmd: &Command) -> Result<(), CommandError> {
    let Command::Peace(peace_cmd) = cmd else {
        return Err(CommandError::WrongDomain("peace"));
    };
    let converted = to_politics_peace_cmd(peace_cmd);
    aoww_sim_politics::peace::peace_validate_command(w, &CORE_POLITICS_HOST, &converted).map_err(to_command_error)
}

pub(crate) fn record_war_contribution(w: &mut World, actor: u16, enemy: u16, kind: WarContributionKind, amount: f64) -> f64 {
    aoww_sim_politics::peace::record_war_contribution(w, actor, enemy, kind, amount)
}

pub(crate) fn record_peace_capture(w: &mut World, actor: u16, enemy: u16, province: u32) {
    aoww_sim_politics::peace::record_peace_capture(w, actor, enemy, province);
}

#[cfg(feature = "test-support")]
pub(crate) fn finish_peace_conference(w: &mut World, c: u16) {
    aoww_sim_politics::peace::finish_peace_conference(w, &CORE_POLITICS_HOST, c);
}

pub(crate) fn apply_peace(w: &mut World, cmd: &PeaceCommand) -> Result<(), CommandError> {
    let converted = to_politics_peace_cmd(cmd);
    aoww_sim_politics::peace::apply_peace(w, &CORE_POLITICS_HOST, &converted).map_err(to_command_error)
}
