use crate::recruitment::resolve_best_deploy_province_in;
use crate::world_view::{self, PersonnelMut, PersonnelRead};
use aoww_types::CountryId;
use aoww_world::{
    NONE, Static, World,
    types::{Division, DivisionKind, FULL, NO_HOP, NO_SLOT, TacticalDirective},
};
/// A new division at full strength and half organisation (as deployed
/// in the game), taking the next id.
pub fn new_division(w: &mut World, owner: CountryId, loc: u32, kind: DivisionKind, template_id: u8, exile_cap: Option<u16>) -> Division {
    let (mut m, r) = world_view::split(w);
    new_division_in(&mut m, &r, owner, loc, kind, template_id, exile_cap)
}

pub fn new_division_in(
    m: &mut PersonnelMut,
    r: &PersonnelRead,
    owner: CountryId,
    loc: u32,
    kind: DivisionKind,
    template_id: u8,
    exile_cap: Option<u16>,
) -> Division {
    *m.next_div_id += 1;
    // `minimum_training_level` of the country is added to the define, within 0..=1.
    let extra = r.country_mods.get(owner.index()).map_or(0.0, |m| m.minimum_training_level);
    let level = (r.st.defines.min_division_deployment_training + extra).clamp(0.0, 1.0);
    let mut deployment_exp = aoww_types::cast::f32_to_u16((level * 10_000.0).round());
    if let Some(cap) = exile_cap {
        deployment_exp = deployment_exp.min(cap);
    }
    let mut division = starting_division(*m.next_div_id - 1, owner, loc, FULL, kind, template_id);
    division.org = FULL / 2;
    division.exp = deployment_exp;
    division
}

/// Starting divisions have full organization and no deployment experience.
pub(crate) fn starting_division(id: u32, owner: CountryId, loc: u32, strength: i32, kind: DivisionKind, template_id: u8) -> Division {
    Division {
        id,
        owner,
        loc,
        strength,
        org: FULL,
        kind,
        directive: TacticalDirective::None,
        directive_until_day: 0,
        progress_m: 0,
        next: NO_HOP,
        manual: false,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        leader_attack: 0,
        leader_defense: 0,
        entrenchment: 0,
        template_id,
        supply_lack: 0,
        supply_grace_left: 72,
        supply_attrition_carry: 0,
        acclimatization: [0.0; 2],
        planning: 0,
        exp: 0,
        rail_ready_hour: 0,
    }
}

pub struct Deployment {
    pub owner: CountryId,
    pub template_id: u8,
    pub manpower: i64,
    pub veteran: bool,
    pub capital: u32,
}

/// Reserve local supply and charge the same manpower pool used to qualify the recruit.
pub fn reserve_deployment(
    w: &mut World,
    st: &Static,
    request: Deployment,
    spare: &mut [i32],
    best_deploy: &mut [Option<Option<u32>>],
) -> Option<u32> {
    let (mut m, r) = world_view::split(w);
    reserve_deployment_in(&mut m, &r, st, request, spare, best_deploy)
}

pub fn reserve_deployment_in(
    m: &mut PersonnelMut,
    r: &PersonnelRead,
    st: &Static,
    request: Deployment,
    spare: &mut [i32],
    best_deploy: &mut [Option<Option<u32>>],
) -> Option<u32> {
    let Deployment { owner, template_id, manpower: req_mp, veteran, capital: cap } = request;
    let c = owner.index();
    let can_afford_mp = m.manpower.available(c, veteran) >= req_mp;
    if can_afford_mp {
        let deploy_at = resolve_best_deploy_province_in(r.controller, st, spare, best_deploy, c).unwrap_or(cap);
        reserve_supply(r, owner, template_id, deploy_at, spare, best_deploy);
        m.manpower.take(c, veteran, req_mp);
        Some(deploy_at)
    } else {
        None
    }
}

/// Queued and automatic deployments share a supply snapshot and its cached maxima.
pub(crate) fn reserve_supply(
    r: &PersonnelRead,
    owner: CountryId,
    template_id: u8,
    deploy_at: u32,
    spare: &mut [i32],
    best_deploy: &mut [Option<Option<u32>>],
) {
    let c = owner.index();
    let need = r
        .template_combat
        .get(c)
        .and_then(|tc| tc.get(template_id as usize))
        .copied()
        .flatten()
        .map_or(100, |t| aoww_types::cast::f32_to_i32((t.profile.supply * 100.0).round()));
    if let Some(slot) = spare.get_mut(deploy_at as usize) {
        *slot -= need;
    }
    // Exile recruitment may reserve a province controlled by the host.
    let c = r.controller.get(deploy_at as usize).map_or(c, |owner| owner.index());
    if need != 0
        && (need < 0 || best_deploy.get(c).copied().flatten() == Some(Some(deploy_at)))
        && let Some(slot) = best_deploy.get_mut(c)
    {
        *slot = None;
    }
}
