//! Invocation-local native peace cost scopes and conference predicates.
//! Unsettled national awards and unsupported conference operations stay Unknown.
use super::{Op, Scope, Script, ScriptValue, World, cmp};
use crate::script::isolated_country_frame;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;
use crate::sim::{PeaceAction, PeacePending};

#[derive(Clone, Copy)]
pub struct Context {
    pub world: usize,
    pub conference: usize,
    pub bidder: u16,
    pub recipient: u16,
    pub giver: u16,
    pub state: usize,
}
thread_local! {
    static PEACE: std::cell::Cell<Option<Context>> = const { std::cell::Cell::new(None) };
}
pub struct Invocation {
    previous: Option<Context>,
    _trail: aoww_script_ops::scope::SavedTrail,
}
impl Invocation {
    pub fn enter(context: Context) -> Self {
        Self { previous: PEACE.with(|p| p.replace(Some(context))), _trail: aoww_script_ops::scope::SavedTrail::empty() }
    }
}
impl Drop for Invocation {
    fn drop(&mut self) {
        PEACE.with(|p| p.set(self.previous));
    }
}

pub(super) fn peace_context(w: &World) -> Option<Context> {
    if isolated_country_frame(w).is_some() {
        return None;
    }
    PEACE.with(|p| p.get()).filter(|c| c.world == w as *const World as usize)
}

/// Native ROOT is the negotiator; its FROM chain is taker, giver, state.
/// Chains are fixed across nested country/state scopes, unlike PREV/THIS.
/// The outer Option means this token belongs to the active peace context.
pub(super) fn resolve_peace_scope(w: &World, token: &str, scope: Scope) -> Option<Option<Scope>> {
    let c = peace_context(w)?;
    let token = token.to_ascii_lowercase();
    if token == "this" {
        return Some(Some(scope));
    }
    let parts: Vec<_> = token.split('.').collect();
    if !matches!(parts.first(), Some(&"root") | Some(&"from") | Some(&"fromfrom")) {
        return None;
    }
    let steps = match parts.first().copied() {
        Some("root") => parts.len().saturating_sub(1),
        Some("fromfrom") if parts.len() == 1 => 2,
        _ => parts.len(),
    };
    // ROOT.value is an ordinary scoped variable, not a malformed FROM
    // chain. Leave other namespaces to their existing resolvers.
    if parts.iter().skip(1).any(|p| *p != "from") {
        return None;
    }
    Some(match steps {
        0 => Some(Scope::Country(c.bidder)),
        1 => Some(Scope::Country(c.recipient)),
        2 => Some(Scope::Country(c.giver)),
        3 => Some(Scope::State(c.state)),
        _ => None,
    })
}

pub(crate) fn peace_cost_modifier_answer(
    w: &World,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    _action: PeaceAction,
    enable: &Script,
) -> Option<bool> {
    let conference = w.war.peace_pending.iter().position(|p| p.defeated == defeated)?;
    let p = w.war.peace_pending.get(conference)?;
    let state_idx = state as usize;
    let giver = *w.state_owner.get(state_idx)?;
    if !p.states.contains(&state)
        || bidder as usize >= w.st.n_countries
        || recipient as usize >= w.st.n_countries
        || giver.index() >= w.st.n_countries
    {
        return None;
    }
    let _invocation = Invocation::enter(Context {
        world: w as *const World as usize,
        conference,
        bidder,
        recipient,
        giver: giver.raw(),
        state: state_idx,
    });
    crate::script::conditions::all(w, enable, bidder, Scope::Country(bidder))
}

pub(super) fn condition_peace_context(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    value: &ScriptValue,
    root: u16,
    scope: Scope,
) -> Option<Option<bool>> {
    if value.as_block().is_some()
        && let Some(target) = resolve_peace_scope(w, key, scope)
    {
        return Some(target.and_then(|target| crate::script::conditions::all(w, value.as_block()?, root, target)));
    }
    if !lk.starts_with("pc_") {
        return None;
    }
    Some(peace_predicate(w, lk, op, value, root, scope))
}

fn peace_predicate(w: &World, key: &str, op: Op, value: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    let context = peace_context(w)?;
    let p = w.war.peace_pending.get(context.conference)?;
    let target = || tag_index(w, value.as_str()?, root, scope);
    let boolean = |answer: Option<bool>| {
        if op != Op::Eq {
            return None;
        }
        let wanted = match value.as_str()? {
            "yes" => true,
            "no" => false,
            _ => return None,
        };
        answer.map(|answer| answer == wanted)
    };
    match (key, scope) {
        ("pc_turn", _) => script_number(w, value, root, scope).map(|n| cmp(p.turn as f64, op, n)),
        ("pc_is_winner" | "pc_is_on_winning_side", Scope::Country(c)) => boolean(Some(p.participants.iter().any(|x| x.country == c))),
        ("pc_is_loser", Scope::Country(c)) => boolean(Some(p.defeated_countries.contains(&c))),
        ("pc_is_on_same_side_as", Scope::Country(c)) => target().map(|t| same_side(p, CountryId(c), t)),
        ("pc_is_puppeted", Scope::Country(c)) => boolean(peace_puppet_status(w, p, CountryId(c), None)),
        ("pc_is_puppeted_by", Scope::Country(c)) => peace_puppet_status(w, p, CountryId(c), Some(target()?)),
        ("pc_is_liberated", Scope::Country(c)) => boolean(award_answer(p, |b| b.recipient == c && b.action == PeaceAction::Liberate)),
        ("pc_is_state_claimed", Scope::State(s)) => boolean(award_answer(p, |b| b.state as usize == s)),
        ("pc_is_state_claimed_by", Scope::State(s)) => {
            let target = target()?;
            award_answer(p, |b| b.state as usize == s && b.bidder == target)
        }
        ("pc_is_state_claimed_and_taken_by", Scope::State(s)) => {
            let target = target()?;
            award_answer(p, |b| b.state as usize == s && b.recipient == target && b.action == PeaceAction::Take)
        }
        // There is no native source proving that current/total score is
        // available/granted/allocation, or that an unsupported action is false.
        _ => None,
    }
}

fn peace_puppet_status(w: &World, p: &PeacePending, country: CountryId, master: Option<u16>) -> Option<bool> {
    let current = *w.diplomacy.subjects.overlord.get(country.index())?;
    if current.is_some_and(|c| master.is_none_or(|m| c == m)) {
        return Some(true);
    }
    award_answer(p, |b| b.recipient == country && b.action == PeaceAction::Puppet && master.is_none_or(|m| b.bidder == m))
}

/// Direct enemies cannot be on the same war side; faction membership alone
/// does not prove a shared war. A live conference supplies an explicit side.
/// Otherwise the pairwise war graph cannot disambiguate shared-war identity.
pub(super) fn script_has_war_together(w: &World, country: CountryId, target: u16) -> Option<bool> {
    if country.index() >= w.st.n_countries || target as usize >= w.st.n_countries || !w.wars.fits(w.st.n_countries) {
        return None;
    }
    if !w.wars.any(country.raw()) || !w.wars.any(target) || w.wars.at_war(country.raw(), target) {
        return Some(false);
    }
    if let Some(context) = peace_context(w) {
        let p = w.war.peace_pending.get(context.conference)?;
        let known = |c| p.defeated_countries.contains(&c) || p.participants.iter().any(|x| x.country == c);
        if known(country.raw()) && known(target) {
            return Some(same_side(p, country, target));
        }
    }
    if w.wars.enemies(country.raw()).any(|enemy| w.wars.at_war(target, enemy)) { None } else { Some(false) }
}
fn same_side(p: &PeacePending, country: CountryId, target: u16) -> bool {
    p.defeated_countries.contains(&country.raw()) && p.defeated_countries.contains(&target)
        || p.participants.iter().any(|x| x.country == country) && p.participants.iter().any(|x| x.country == target)
}
fn award_answer(p: &PeacePending, matches: impl Fn(&crate::sim::PeaceBid) -> bool) -> Option<bool> {
    if p.bids.iter().any(|b| b.cost > 0.0 && b.settled && matches(b)) {
        return Some(true);
    }
    if p.bids.iter().any(|b| b.cost > 0.0 && !b.settled && matches(b)) {
        return None;
    }
    Some(false)
}
