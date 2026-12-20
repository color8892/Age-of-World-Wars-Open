use super::super::{GameData, MapData, NONE, State, WarMode, Wars, start};

pub(in crate::sim) use aoww_sim_personnel::initialization::{capitals, majors};

/// The wars that are running when the game starts.
pub(in crate::sim) fn initial_wars(
    war_mode: WarMode,
    data: &GameData,
    map: &MapData,
    controller: &[aoww_types::CountryId],
    land: &[bool],
) -> Wars {
    let nc = data.countries.len();
    let mut wars = Wars::new(nc);
    match war_mode {
        // The historical and dynamic starts take their wars from the country histories once the
        // world exists (`declare_history_wars`).
        WarMode::None | WarMode::Historical => {}
        WarMode::Chaos => {
            for (p, &a) in controller.iter().enumerate() {
                if a == NONE {
                    continue;
                }
                for &q in map.neighbors(p) {
                    if let Some(&b) = controller.get(q as usize)
                        && b != NONE
                        && b != a
                        && land.get(q as usize).copied().unwrap_or(false)
                    {
                        wars.declare(a.raw(), b.raw());
                    }
                }
            }
        }
    }
    wars
}

/// Starting transport planes per country, from the air OOB file the history names
/// (none for data without OOB files, such as the synthetic test worlds).
pub(in crate::sim) fn transport_stock(data: &GameData) -> Vec<i32> {
    data.countries.iter().map(|c| data.oob.transports.get(&c.tag).copied().unwrap_or(0)).collect()
}

pub(in crate::sim) fn scout_stock(data: &GameData) -> Vec<i32> {
    data.countries.iter().map(|c| data.oob.scouts.get(&c.tag).copied().unwrap_or(0)).collect()
}

/// Starting fighters, CAS and strategic bombers per country.
pub(in crate::sim) fn aircraft_stocks(data: &GameData, major: &[bool], per_country: &[(i64, i64, i64)]) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let nc = data.countries.len();
    let mut fighters = vec![0i32; nc];
    let mut cas = vec![0i32; nc];
    let mut bombers = vec![0i32; nc];
    for (c, country) in data.countries.iter().enumerate() {
        // The air OOB file the country history names is the real start; a
        // country without one starts with no aircraft. Data with no OOB
        // files at all (the synthetic test worlds) uses the estimates.
        let (f, ca, b) = if data.oob.air.is_empty() {
            let is_maj = major.get(c).copied().unwrap_or(false);
            let mil = per_country.get(c).map_or(0, |p| p.0);
            let (f, a) = start::aircraft(&data.start_tables, &country.tag, is_maj, mil);
            (f, a, 0)
        } else {
            data.oob.air.get(&country.tag).copied().unwrap_or((0, 0, 0))
        };
        if let Some(slot) = fighters.get_mut(c) {
            *slot = f;
        }
        if let Some(slot) = cas.get_mut(c) {
            *slot = ca;
        }
        if let Some(slot) = bombers.get_mut(c) {
            *slot = b;
        }
    }
    (fighters, cas, bombers)
}

/// Starting fuel reserves and maximum stockpile capacity.
pub(in crate::sim) fn fuel_stocks(data: &GameData, major: &[bool]) -> (Vec<i64>, Vec<i64>) {
    let nc = data.countries.len();
    let mut max_fuel = vec![200_000i64; nc];
    let mut fuel = vec![100_000i64; nc];
    for (c, country) in data.countries.iter().enumerate() {
        let is_maj = major.get(c).copied().unwrap_or(false);
        let (mf, f) = start::fuel(&data.start_tables, &country.tag, is_maj);
        if let Some(slot) = max_fuel.get_mut(c) {
            *slot = mf;
        }
        if let Some(slot) = fuel.get_mut(c) {
            *slot = f;
        }
    }
    (max_fuel, fuel)
}

/// Starting surface warships, submarines and merchant convoys per country.
pub(in crate::sim) fn naval_stocks(
    data: &GameData,
    states: &[State],
    state_owner: &[u16],
    major: &[bool],
) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let nc = data.countries.len();
    let mut ships = vec![0i32; nc];
    let mut submarines = vec![0i32; nc];
    let mut convoys = vec![0i32; nc];
    for (c, country) in data.countries.iter().enumerate() {
        let docks: i32 = states
            .iter()
            .enumerate()
            .filter(|&(i, _)| state_owner.get(i).copied() == Some(aoww_types::cast::to_u16(c)))
            .map(|(_, st)| st.dockyards)
            .sum();
        let history_convoys = aoww_types::cast::to_i32(data.history.get(c).and_then(|h| h.convoys).unwrap_or(0));
        let is_maj = major.get(c).copied().unwrap_or(false);
        let estimate = start::fleet(&data.start_tables, &country.tag, is_maj, docks, history_convoys);
        // Ships come from the naval OOB file the history names; a country
        // without one has no fleet (data with no OOB files at all uses the
        // estimates). Convoys are still estimated.
        let (sh, sub) =
            if data.oob.navy.is_empty() { (estimate.0, estimate.1) } else { data.oob.navy.get(&country.tag).copied().unwrap_or((0, 0)) };
        if let Some(slot) = ships.get_mut(c) {
            *slot = sh;
        }
        if let Some(slot) = submarines.get_mut(c) {
            *slot = sub;
        }
        if let Some(slot) = convoys.get_mut(c) {
            *slot = estimate.2;
        }
    }
    (ships, submarines, convoys)
}

/// Land forts, coastal forts and naval bases per province, from the state files.
pub(in crate::sim) fn fortifications(data: &GameData, _n: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut land_forts = vec![0u8; _n];
    let mut coastal_forts = vec![0u8; _n];
    let mut naval_bases = vec![0u8; _n];
    for s in &data.states {
        for &(p, lvl) in &s.land_forts {
            if let Some(slot) = land_forts.get_mut(p as usize) {
                *slot = (*slot).max(lvl).min(10);
            }
        }
        for &(p, lvl) in &s.coastal_forts {
            if let Some(slot) = coastal_forts.get_mut(p as usize) {
                *slot = (*slot).max(lvl).min(10);
            }
        }
        for &(p, lvl) in &s.naval_bases {
            if let Some(slot) = naval_bases.get_mut(p as usize) {
                *slot = (*slot).max(lvl).min(10);
            }
        }
    }
    (land_forts, coastal_forts, naval_bases)
}

/// Who guarantees whose independence at the start, per guarantor.
pub(in crate::sim) fn guarantees(data: &GameData) -> Vec<Vec<u16>> {
    let nc = data.countries.len();
    let mut guarantees = vec![Vec::new(); nc];
    for (i, h) in data.history.iter().enumerate() {
        if let Some(row) = guarantees.get_mut(i) {
            for g in &h.guarantees {
                if let Some(&g_idx) = data.tag_index.get(g) {
                    row.push(g_idx);
                }
            }
        }
    }
    guarantees
}

/// Starting subject and faction relations, from the country histories.
pub(in crate::sim) struct Alliances {
    pub overlord: Vec<Option<u16>>,
    pub autonomy_state: Vec<String>,
    pub autonomy_freedom: Vec<u16>,
    pub autonomy_level_changed_day: Vec<u32>,
    pub autonomy_freedom_remainder: Vec<i32>,
    pub faction_leader: Vec<Option<u16>>,
}

pub(in crate::sim) fn alliances(data: &GameData) -> Alliances {
    let nc = data.countries.len();
    let mut overlord = vec![None; nc];
    let mut autonomy_state = vec!["autonomy_free".to_owned(); nc];
    let mut autonomy_freedom = vec![10_000u16; nc];
    let autonomy_level_changed_day = vec![u32::MAX; nc];
    let autonomy_freedom_remainder = vec![0; nc];
    let mut faction_leader = vec![None; nc];
    for (i, h) in data.history.iter().enumerate().take(nc) {
        for p in &h.puppets {
            if let Some(&p_idx) = data.tag_index.get(p)
                && p_idx != aoww_types::cast::to_u16(i)
            {
                if let Some(slot) = overlord.get_mut(p_idx as usize) {
                    *slot = Some(aoww_types::cast::to_u16(i));
                }
                if let Some(slot) = autonomy_state.get_mut(p_idx as usize) {
                    *slot = "autonomy_puppet".to_owned();
                }
                if let Some(slot) = autonomy_freedom.get_mut(p_idx as usize) {
                    *slot = data
                        .autonomy_states
                        .iter()
                        .find(|level| level.id == "autonomy_puppet")
                        .map(|level| aoww_types::cast::f64_to_u16((level.min_freedom_level * 10_000.0).round()))
                        .unwrap_or(4_000);
                }
            }
        }
        for (target, initial) in &h.autonomy {
            if let Some(&subject) = data.tag_index.get(target)
                && subject != aoww_types::cast::to_u16(i)
            {
                if let Some(slot) = autonomy_state.get_mut(subject as usize) {
                    *slot = initial.state.clone();
                }
                if let Some(slot) = overlord.get_mut(subject as usize) {
                    *slot = if initial.state == "autonomy_free" { None } else { Some(aoww_types::cast::to_u16(i)) };
                }
                if let Some(slot) = autonomy_freedom.get_mut(subject as usize) {
                    *slot = aoww_types::cast::f64_to_u16(
                        (initial
                            .freedom_level
                            .or_else(|| {
                                data.autonomy_states.iter().find(|level| level.id == initial.state).map(|level| level.min_freedom_level)
                            })
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0)
                            * 10_000.0)
                            .round(),
                    );
                }
            }
        }
        if h.faction.is_some() || !h.faction_members.is_empty() {
            let leader = faction_leader.get(i).copied().flatten().unwrap_or(aoww_types::cast::to_u16(i));
            if let Some(slot) = faction_leader.get_mut(i) {
                *slot = Some(leader);
            }
            for m in &h.faction_members {
                if let Some(&m_idx) = data.tag_index.get(m)
                    && let Some(slot) = faction_leader.get_mut(m_idx as usize)
                {
                    *slot = Some(leader);
                }
            }
        }
    }
    Alliances { overlord, autonomy_state, autonomy_freedom, autonomy_level_changed_day, autonomy_freedom_remainder, faction_leader }
}
