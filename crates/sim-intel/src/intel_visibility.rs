//! Pure country intelligence from diplomatic, cipher, radar, battle and captive sources.
//! Only anchored networks and target-bound operation tokens grant visibility.
use crate::IntelHost;
use crate::cryptology::cipher_strength;
use crate::intel_networks::{network_intel_levels, operation_token_intel_levels};
use crate::intel_operation_effects::operation_reward_intel;
use crate::intel_sources::{radar_intel_levels, source_intel_levels};
use aoww_country::politics::Ideology;
use aoww_intel::visibility_rules::{CountryIntel, IntelCapabilities, IntelCategory, IntelCount, IntelCountKind};
use aoww_types::CountryId;
use aoww_world::{Static, World, is_ally, same_faction, state_holder};

/// The native alliance define specifies max-minus-own, multiplied by the
/// factor. Compute each member's direct source once; shared values cannot
/// recursively amplify one another, and individual observation IDs stay private.
pub fn country_intel(host: &dyn IntelHost, w: &World, observer: u16, target: u16) -> CountryIntel {
    let mut result = direct_country_intel(host, w, observer, target);
    if observer == target || w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return result;
    }
    let mut maximum = result.direct;
    for peer in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if peer == observer
            || w.alive.get(peer as usize) != Some(&true)
            || !same_faction(w, observer, peer)
            || w.wars.at_war(observer, peer)
        {
            continue;
        }
        let known = direct_country_intel(host, w, peer, target).direct;
        for ((valid, max_val), &known_val) in result.modifier_valid.iter().zip(maximum.iter_mut()).zip(known.iter()) {
            if *valid {
                *max_val = max_val.max(known_val);
            }
        }
    }
    let rules = &w.st.intel_data.visibility;
    for (((alliance, level), &direct), (&max, &cap)) in result
        .alliance
        .iter_mut()
        .zip(result.levels.iter_mut())
        .zip(result.direct.iter())
        .zip(maximum.iter().zip(rules.country_maximums.iter()))
    {
        *alliance = (max - direct).max(0.0) * rules.alliance_factor;
        *level = (direct + *alliance).clamp(0.0, cap);
    }
    result
}

/// Engine rule: fraction-valued state disclosure grants percentage points
/// only to enemies of the current capital holder, within this state. It never
/// becomes a national source or propagates through alliance sharing.
pub fn state_intel(host: &dyn IntelHost, w: &World, observer: u16, state: usize) -> Option<CountryIntel> {
    let definition = w.st.states.get(state)?;
    let holder = *w.controller.get(definition.capital as usize)?;
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(holder.index()) != Some(&true) {
        return None;
    }
    let mut result = country_intel(host, w, observer, holder.raw());
    if observer == holder || !w.wars.at_war(observer, holder.raw()) || is_ally(w, observer, holder.raw()) {
        return Some(result);
    }
    let Some(local) = host.state_local_intel_modifier(w, holder, state) else {
        result.modifier_valid.fill(false);
        result.levels.fill(0.0);
        return Some(result);
    };
    // No-source and cancelling sources preserve the original bits.
    if local == 0.0 {
        return Some(result);
    }
    for ((valid, level), &cap) in
        result.modifier_valid.iter_mut().zip(result.levels.iter_mut()).zip(w.st.intel_data.visibility.country_maximums.iter())
    {
        if *valid {
            let value = *level + local * 100.0;
            *valid = value.is_finite();
            *level = if value.is_finite() { value.clamp(0.0, cap) } else { 0.0 };
        }
    }
    Some(result)
}

/// Target identity stays explicit: visiting allied/foreign units do not
/// inherit the state's holder disclosure modifier.
pub fn state_intel_count(
    host: &dyn IntelHost,
    w: &World,
    observer: u16,
    target: u16,
    state: usize,
    kind: IntelCountKind,
    actual: u64,
) -> IntelCount {
    let Some(definition) = w.st.states.get(state) else {
        return IntelCount::Unknown;
    };
    let Some(&holder) = w.controller.get(definition.capital as usize) else {
        return IntelCount::Unknown;
    };
    if target != holder {
        return country_intel_count(host, w, observer, target, kind, actual);
    }
    if observer == target {
        return country_intel_count(host, w, observer, target, kind, actual);
    }
    let Some(intel) = state_intel(host, w, observer, state) else {
        return IntelCount::Unknown;
    };
    if !intel.modifier_valid.get(kind.category().index()).copied().unwrap_or(false) {
        return IntelCount::Unknown;
    }
    w.st.intel_data.visibility.count(kind, intel.levels, actual)
}

pub fn state_intel_capabilities(host: &dyn IntelHost, w: &World, observer: u16, state: usize) -> IntelCapabilities {
    let Some(intel) = state_intel(host, w, observer, state) else {
        return Default::default();
    };
    w.st.intel_data.visibility.capabilities(std::array::from_fn(|i| {
        if intel.modifier_valid.get(i).copied().unwrap_or(false) { intel.levels.get(i).copied().unwrap_or(0.0) } else { f64::NAN }
    }))
}

pub fn country_intel_count(host: &dyn IntelHost, w: &World, observer: u16, target: u16, kind: IntelCountKind, actual: u64) -> IntelCount {
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return IntelCount::Unknown;
    }
    if observer == target {
        return IntelCount::Exact(actual);
    }
    let intel = country_intel(host, w, observer, target);
    if !intel.modifier_valid.get(kind.category().index()).copied().unwrap_or(false) {
        return IntelCount::Unknown;
    }
    w.st.intel_data.visibility.count(kind, intel.levels, actual)
}
pub fn country_intel_capabilities(host: &dyn IntelHost, w: &World, observer: u16, target: u16) -> IntelCapabilities {
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Default::default();
    }
    let intel = country_intel(host, w, observer, target);
    w.st.intel_data.visibility.capabilities(std::array::from_fn(|i| {
        if intel.modifier_valid.get(i).copied().unwrap_or(false) { intel.levels.get(i).copied().unwrap_or(0.0) } else { f64::NAN }
    }))
}

/// Read raw country modifiers because CountryMods intentionally stores a
/// limited key set. Unknown expressions fail closed rather than disclosing
/// information through an omitted negative modifier.
/// Country script sources and the actual assigned commanders of this unit.
pub fn country_intel_modifier(host: &dyn IntelHost, w: &World, owner: CountryId, key: &str) -> Option<f64> {
    let base = fixed_country_sources(host, w, owner, key)?;
    apply_scripted_sources(host, w, owner, key, base)
}

/// Read the same modifier for many states without holding a cache across
/// world mutations. Only the fixed prefix may be shared when enable triggers
/// or number expressions can write temporary variables or emit audit events.
pub fn country_modifier_reader<'a>(
    host: &'a dyn IntelHost,
    w: &'a World,
    key: &'a str,
    reuse_scripted: bool,
) -> impl Fn(CountryId) -> Option<f64> + 'a {
    let cache = vec![std::cell::OnceCell::new(); w.st.n_countries];
    move |owner| {
        let Some(cell) = cache.get(owner.index()) else {
            return country_intel_modifier(host, w, owner, key);
        };
        if reuse_scripted {
            *cell.get_or_init(|| country_intel_modifier(host, w, owner, key))
        } else {
            let base = (*cell.get_or_init(|| fixed_country_sources(host, w, owner, key)))?;
            apply_scripted_sources(host, w, owner, key, base)
        }
    }
}

// Keep all script calls in apply_scripted_sources. This prefix reads only
// the catalog, equipped roles and active records of the borrowed world.
fn fixed_country_sources(host: &dyn IntelHost, w: &World, owner: CountryId, key: &str) -> Option<f64> {
    let [total] = fixed_modifiers(host, w, owner, [key]);
    total
}

// Each slot retains the source order (including rounding) of a single read.
// A bad value invalidates only the matching key. Country-level lists from
// the host can be expensive to materialize, so read each once per row.
fn fixed_modifiers<const N: usize>(host: &dyn IntelHost, w: &World, owner: CountryId, keys: [&str; N]) -> [Option<f64>; N] {
    let c = owner.index();
    let (Some(true), Some(ideas), Some(researched)) = (w.alive.get(c), w.politics.ideas.get(c), w.research.researched.get(c)) else {
        return [None; N];
    };
    let mut totals = [Some(0.0); N];
    let mut add = |lookup: &dyn Fn(&str) -> Option<f64>| {
        for (key, total) in keys.iter().zip(&mut totals) {
            if let Some(value) = lookup(key) {
                *total = total.and_then(|t| value.is_finite().then_some(t + value));
            }
        }
    };
    for id in ideas {
        if let Some(idea) = w.st.idea_data.ideas.get(id) {
            add(&|key| idea.modifiers.get(key).copied().map(f64::from));
        }
    }
    if let Some(agency) = w.people.agency.get(c).and_then(Option::as_ref).filter(|a| a.created) {
        for &(id, levels) in &agency.upgrades {
            if let Some(upgrade) = w.st.intel_data.upgrades.get(id as usize) {
                for level in upgrade.level_modifiers.iter().take(levels as usize) {
                    add(&|key| level.get(key).copied().map(f64::from));
                }
            }
        }
    }
    // The index retains technology order, including legacy typed grants.
    for key in keys {
        for &(index, value) in tech_key_hits(host, &w.st, key).iter() {
            if researched.get(index as usize).copied().unwrap_or(false) {
                add(&|k| (key == k).then_some(value));
            }
        }
    }
    for id in w.research.doctrines.grand_doctrines.get(c).into_iter().flatten() {
        if let Some(node) = w.st.doctrine_data.nodes.get(id) {
            add(&|key| node.modifiers.get(key).copied().map(f64::from));
        }
    }
    for progress in w.research.doctrines.doctrine_progress.get(c).into_iter().flatten() {
        if let Some(node) = w.st.doctrine_data.nodes.get(&progress.sub) {
            add(&|key| node.modifiers.get(key).copied().map(f64::from));
        }
    }
    for reward in aoww_world::shared_reads::active_doctrine_rewards(w, owner) {
        add(&|key| reward.modifiers.get(key).copied().map(f64::from));
    }
    for (name, value) in aoww_world::shared_reads::advisor_trait_modifiers(w, c).into_iter().map(|(k, v)| (k, f64::from(v))) {
        add(&|key| (name == key).then_some(value));
    }
    if let Some(leader) = w.people.country_leaders.get(c).and_then(Option::as_ref) {
        for id in &leader.traits {
            for (name, value) in w.st.leader_traits.get(id).into_iter().flatten() {
                add(&|key| (name == key).then_some(f64::from(*value)));
            }
        }
    }
    for (name, value) in aoww_world::shared_reads::attache_modifiers(w, c).into_iter().map(|(k, v)| (k, f64::from(v))) {
        add(&|key| (name == key).then_some(value));
    }
    for (name, value) in aoww_world::shared_reads::power_balance_country_modifiers(w, c) {
        add(&|key| (name == key).then_some(value));
    }
    totals
}

fn apply_scripted_sources(host: &dyn IntelHost, w: &World, owner: CountryId, key: &str, mut total: f64) -> Option<f64> {
    let c = owner.index();
    // Continue adding to the original accumulator in source order. Summing
    // a separate subtotal would change rounding at the script boundary.
    let mut add = |value: f64| -> Option<()> {
        if !value.is_finite() {
            return None;
        }
        total += value;
        Some(())
    };
    for id in w.countries.country_dynamic_mods.get(c).into_iter().flatten() {
        let Some(block) = w.st.intel_data.visibility.dynamic_modifiers.get(id) else {
            continue;
        };
        let mut selected = block.items.iter().filter(|i| i.key.as_deref() == Some(key)).peekable();
        if selected.peek().is_none() {
            continue;
        }
        if let Some(enable) = block.get("enable").and_then(|v| v.as_block()) {
            match host.script_trigger(w, enable, owner) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        for item in selected {
            add(host.country_script_number(w, &item.value, owner)?)?;
        }
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c).into_iter().flatten() {
        if end <= w.day {
            continue;
        }
        if let Some(block) = w.st.decision_data.decisions.get(id as usize).and_then(|d| d.modifier.as_ref()) {
            for item in &block.items {
                if item.key.as_deref() == Some(key) {
                    add(host.country_script_number(w, &item.value, owner)?)?;
                }
            }
        }
    }
    let selected: Vec<(String, String)> = aoww_world::shared_reads::selected_targeted_instances(w, owner)
        .map(|iter| iter.map(|i| (i.category_id.clone(), i.decision_id.clone())).collect())
        .unwrap_or_default();
    for (cat_id, dec_id) in selected {
        if let Some(block) =
            w.st.targeted_decisions.find_record(&cat_id, &dec_id).and_then(|d| d.raw_body.get("modifier")).and_then(|v| v.as_block())
        {
            for item in &block.items {
                if item.key.as_deref() == Some(key) {
                    add(host.country_script_number(w, &item.value, owner)?)?;
                }
            }
        }
    }
    total.is_finite().then_some(total)
}

fn direct_country_intel(host: &dyn IntelHost, w: &World, observer: u16, target: u16) -> CountryIntel {
    let mut modifier = |country: CountryId, key: &str| country_intel_modifier(host, w, country, key);
    direct_country_intel_in(host, w, CountryId(observer), CountryId(target), &IntelCategory::ALL, &mut modifier)
}

/// `direct_country_intel` for `categories` only, reading every country modifier through
/// `modifier`, which must return exactly what `country_intel_modifier` returns for `w`.
/// No category reads another, so each listed category runs the same operations in the
/// same order as in the full result; unlisted categories keep their defaults.
fn direct_country_intel_in(
    host: &dyn IntelHost,
    w: &World,
    observer: CountryId,
    target: CountryId,
    categories: &[IntelCategory],
    modifier: &mut impl FnMut(CountryId, &str) -> Option<f64>,
) -> CountryIntel {
    let (observer, target) = (observer.raw(), target.raw());
    if w.alive.get(observer as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return CountryIntel::default();
    }
    if observer == target {
        return CountryIntel {
            levels: [100.0; 4],
            direct: [100.0; 4],
            modifier_valid: [true; 4],
            network_coverage_known: true,
            operation_token_targets_known: true,
            ..Default::default()
        };
    }
    let rules = &w.st.intel_data.visibility;
    let ideology = match w.politics.ideology.get(target as usize) {
        Some(Ideology::Democratic) => 0,
        Some(Ideology::Fascism) => 1,
        Some(Ideology::Communism) => 2,
        Some(Ideology::Neutrality) => 3,
        None => return CountryIntel::default(),
    };
    let progress = w
        .people
        .agency
        .get(observer as usize)
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .and_then(|a| a.ciphers.iter().find(|c| c.target == target));
    let broken = progress.is_some_and(|c| c.points >= cipher_strength(w, target).saturating_mul(2));
    let active = progress.is_some_and(|c| c.active_days > 0);
    let decryption = modifier(CountryId(observer), "decryption");
    let encryption = modifier(CountryId(target), "encryption");
    let mut result = CountryIntel {
        air_recon: aoww_world::shared_reads::air_recon_intel_levels(w, observer, target),
        // A navy-only query cannot see coverage when its coefficient is
        // zero. Keep the full path for custom rules and for public intel.
        radar: if matches!(categories, [IntelCategory::Navy])
            && rules.sources.radar_country_coverage[NAVY].to_bits() == 0
            && rules.sources.radar_maximums[NAVY] > 0.0
            && rules.sources.radar_level_factor >= 0.0
            && rules.sources.radar_stacking >= 0.0
        {
            [0.0; 4]
        } else {
            radar_intel_levels(host, w, observer, target)
        },
        combat: std::array::from_fn(|i| {
            if categories.iter().any(|c| c.index() == i) {
                (0..3).map(|source| source_intel_levels(w, observer, target, source).get(i).copied().unwrap_or(0.0)).sum::<f64>()
            } else {
                0.0
            }
        }),
        captured_operative: source_intel_levels(w, observer, target, 3),
        operation_rewards: operation_reward_intel(w, CountryId(observer), target),
        network: network_intel_levels(w, CountryId(observer), target),
        operation_tokens: operation_token_intel_levels(w, CountryId(observer), target),
        operation_token_targets_known: w.people.agency.get(observer as usize).and_then(Option::as_ref).is_none_or(|a| a.tokens.is_empty()),
        network_coverage_known: w.people.agency.get(observer as usize).and_then(Option::as_ref).is_none_or(|a| {
            !a.networks.iter().any(|&(country, strength)| country == target && strength > 0)
                || w.intel.network_state.networks.iter().any(|n| n.owner == observer && n.target == target)
        }),
        ..Default::default()
    };
    for &category in categories {
        let i = category.index();
        let (open_key, factor_key);
        let (open, own) = if matches!(category, IntelCategory::Navy) {
            ("navy_intel_to_others", "navy_intel_factor")
        } else {
            let prefix = category.modifier_prefix();
            open_key = format!("{prefix}_intel_to_others");
            factor_key = format!("{prefix}_intel_factor");
            (open_key.as_str(), factor_key.as_str())
        };
        let Some(openness) = modifier(CountryId(target), open) else { continue };
        let Some(factor) = modifier(CountryId(observer), own) else { continue };
        if let Some(slot) = result.diplomatic.get_mut(i) {
            *slot = (rules.ideology_to_others.get(ideology).and_then(|row| row.get(i)).copied().unwrap_or(0.0) + openness).max(0.0);
        }
        if let Some(slot) = result.cipher.get_mut(i) {
            *slot = (if broken || active { rules.passive_cipher.get(i).copied().unwrap_or(0.0) } else { 0.0 }
                + if active { rules.active_cipher.get(i).copied().unwrap_or(0.0) } else { 0.0 })
            .clamp(0.0, rules.cipher_maximums.get(i).copied().unwrap_or(0.0));
        }
        // NIntel explicitly documents the legacy crypto ratio and zero exception.
        let (Some(decryption), Some(encryption)) = (decryption, encryption) else {
            continue;
        };
        if decryption > 0.0
            && encryption > -1.0
            && let Some(slot) = result.legacy_crypto.get_mut(i)
        {
            *slot = rules.legacy_crypto_factors.get(i).copied().unwrap_or(0.0) * (1.0 + decryption) / (1.0 + encryption);
        }
        // Native source caps are exact. The order of country factor
        // multiplication and summation is an explicit engine estimate.
        let value = (result.diplomatic.get(i).copied().unwrap_or(0.0)
            + result.cipher.get(i).copied().unwrap_or(0.0)
            + result.legacy_crypto.get(i).copied().unwrap_or(0.0)
            + result.air_recon.get(i).copied().unwrap_or(0.0)
            + result.radar.get(i).copied().unwrap_or(0.0)
            + result.combat.get(i).copied().unwrap_or(0.0)
            + result.captured_operative.get(i).copied().unwrap_or(0.0)
            + result.network.get(i).copied().unwrap_or(0.0)
            + result.operation_tokens.get(i).copied().unwrap_or(0.0)
            + result.operation_rewards.get(i).copied().unwrap_or(0.0))
            * (1.0 + factor).max(0.0);
        if let Some(slot) = result.direct.get_mut(i) {
            *slot = if value.is_finite() { value.clamp(0.0, rules.country_maximums.get(i).copied().unwrap_or(0.0)) } else { 0.0 };
        }
        if let Some(slot) = result.modifier_valid.get_mut(i) {
            *slot = value.is_finite();
        }
    }
    result.levels = result.direct;
    result
}

/// The navy category, the only one naval search reads.
const NAVY: usize = IntelCategory::Navy.index();
/// The country modifiers that the navy category of a direct source reads.
const NAVY_INTEL_MODIFIERS: [&str; 4] = ["decryption", "encryption", "navy_intel_to_others", "navy_intel_factor"];

/// `country_intel` navy levels for one naval search tick. It memoizes the direct navy
/// source per (observer, target), the alliance peers per observer and the navy country
/// modifiers per country; each is a pure function of `World`, so it is built and dropped
/// inside one tick that does not mutate the world, and never outlives it.
#[derive(Default)]
pub struct NavalIntelMemo {
    peers: std::collections::HashMap<u16, Vec<u16>>,
    direct: DirectNavyIntelMemo,
}

#[derive(Default)]
struct DirectNavyIntelMemo {
    pairs: std::collections::HashMap<(u16, u16), (f64, bool)>,
    modifiers: std::collections::HashMap<(u16, usize), Option<f64>>,
}

impl DirectNavyIntelMemo {
    /// `direct_country_intel(host, w, observer, target)`: `(direct[navy], modifier_valid[navy])`.
    fn get(&mut self, host: &dyn IntelHost, w: &World, observer: CountryId, target: CountryId) -> (f64, bool) {
        if let Some(&known) = self.pairs.get(&(observer.raw(), target.raw())) {
            return known;
        }
        let modifiers = &mut self.modifiers;
        let mut modifier = |country: CountryId, key: &str| match NAVY_INTEL_MODIFIERS.iter().position(|&k| k == key) {
            Some(slot) => *modifiers.entry((country.raw(), slot)).or_insert_with(|| country_intel_modifier(host, w, country, key)),
            None => country_intel_modifier(host, w, country, key),
        };
        let intel = direct_country_intel_in(host, w, observer, target, &[IntelCategory::Navy], &mut modifier);
        let known = (intel.direct[NAVY], intel.modifier_valid[NAVY]);
        self.pairs.insert((observer.raw(), target.raw()), known);
        known
    }
}

/// The four independent country inputs for a bidirectional search.
pub struct NavyIntelRow(CountryId, [Option<f64>; NAVY_INTEL_MODIFIERS.len()]);

impl NavyIntelRow {
    pub fn read(host: &dyn IntelHost, w: &World, country: CountryId) -> Self {
        let mut values = fixed_modifiers(host, w, country, NAVY_INTEL_MODIFIERS);
        for (slot, key) in values.iter_mut().zip(NAVY_INTEL_MODIFIERS) {
            *slot = slot.and_then(|base| apply_scripted_sources(host, w, country, key, base));
        }
        Self(country, values)
    }
}

impl NavalIntelMemo {
    /// Only dispatch when the host has verified that scripted reads may run
    /// independently. Never transfer a thread-local cache bypass to workers.
    pub fn prepare_search(&mut self, host: &(dyn IntelHost + Sync), w: &World, pairs: &[(u16, u16)]) {
        use rayon::prelude::*;

        let workers = rayon::current_num_threads().min(8);
        if workers == 1 || !aoww_types::parallel::INTEL_SEARCH_PAIRS.open(pairs.len()) || host.cache_bypassed() {
            return;
        }
        let mut seen = vec![false; w.st.n_countries];
        let mut countries = Vec::new();
        for &(a, b) in pairs {
            if a == b || w.alive.get(a as usize) != Some(&true) || w.alive.get(b as usize) != Some(&true) {
                continue;
            }
            for c in [a, b] {
                if let Some(already) = seen.get_mut(c as usize)
                    && !std::mem::replace(already, true)
                {
                    countries.push(CountryId(c));
                }
            }
        }
        let rows: Vec<_> = countries
            .par_iter()
            .with_min_len(countries.len().div_ceil(workers * 3).max(2))
            .map(|&c| NavyIntelRow::read(host, w, c))
            .collect();
        self.add_rows(rows);
    }

    /// Rows are prepared on the same immutable tick as this memo. Alliance
    /// peers outside the primary pairs still use lazy per-key lookups.
    pub fn add_rows(&mut self, rows: impl IntoIterator<Item = NavyIntelRow>) {
        for NavyIntelRow(country, values) in rows {
            for (slot, value) in values.into_iter().enumerate() {
                self.direct.modifiers.insert((country.raw(), slot), value);
            }
        }
    }

    /// `country_intel(host, w, observer, target)`: `(levels[navy], modifier_valid[navy])`, with the
    /// same operations in the same order as the navy category of the full result.
    pub fn navy_level(&mut self, host: &dyn IntelHost, w: &World, observer: CountryId, target: CountryId) -> (f64, bool) {
        let (direct, valid) = self.direct.get(host, w, observer, target);
        let o = observer.raw();
        if o == target.raw() || w.alive.get(observer.index()) != Some(&true) || w.alive.get(target.index()) != Some(&true) {
            return (direct, valid);
        }
        let mut maximum = direct;
        if valid {
            let peers = self.peers.entry(o).or_insert_with(|| {
                (0..aoww_types::cast::to_u16(w.st.n_countries))
                    .filter(|&peer| {
                        peer != o && w.alive.get(peer as usize) == Some(&true) && same_faction(w, o, peer) && !w.wars.at_war(o, peer)
                    })
                    .collect()
            });
            for &peer in peers.iter() {
                maximum = maximum.max(self.direct.get(host, w, CountryId(peer), target).0);
            }
        }
        let rules = &w.st.intel_data.visibility;
        let alliance = (maximum - direct).max(0.0) * rules.alliance_factor;
        ((direct + alliance).clamp(0.0, rules.country_maximums[NAVY]), valid)
    }
}

/// Serial daily boundary, after scripts/missions and before cleanup. A true
/// native remove_trigger permanently removes the existing attachment. There
/// is no new expiry archive and unrelated dynamic definitions are untouched.
pub fn expire_local_intel_state_modifiers(host: &dyn IntelHost, w: &mut World) {
    for state in 0..w.st.states.len() {
        let holder = state_holder(w, state);
        let ids = w.state_grid.state_dynamic_mods.get(state).into_iter().flatten().cloned().collect::<Vec<_>>();
        let mut relevant = false;
        for id in ids {
            let Some(block) = w.st.intel_data.visibility.dynamic_modifiers.get(&id) else {
                continue;
            };
            if !block.items.iter().any(|i| i.key.as_deref() == Some("local_intel_to_enemies")) {
                continue;
            }
            relevant = true;
            match host.state_local_intel_remove_trigger(w, CountryId(holder), state, &id) {
                Some(true) => {
                    if let Some(mods) = w.state_grid.state_dynamic_mods.get_mut(state) {
                        mods.remove(&id);
                    }
                }
                Some(false) => {}
                None => host.note_reward_failure(w, CountryId(holder), "local_intel_to_enemies:unknown_remove_trigger"),
            }
        }
        if relevant && host.state_local_intel_modifier(w, CountryId(holder), state).is_none() {
            host.note_reward_failure(w, CountryId(holder), "local_intel_to_enemies:unknown_source");
        }
    }
}

/// `(technology index, value)` of every technology whose visibility modifiers carry `key`, in
/// technology order. Built once per key and thread for the loaded static data, which is identified
/// by its address and simulation digest (no `Weak` is held, so `Arc::get_mut` on the data still
/// works). Without a digest the index is rebuilt for every call.
fn build_tech_key_hits(st: &Static, key: &str) -> Vec<(u32, f64)> {
    let modifiers = &st.intel_data.visibility.technology_modifiers;
    st.tech
        .techs
        .iter()
        .enumerate()
        .filter_map(|(index, tech)| {
            // An explicit zero suppresses the legacy fallback. Keep non-finite
            // grants so the normal validation still rejects researched ones.
            let value = modifiers
                .get(&tech.id)
                .and_then(|m| m.get(key))
                .copied()
                .or_else(|| (key == "land_reinforce_rate").then_some(tech.country_modifiers.land_reinforce_rate as f64))?;
            (value != 0.0).then(|| (aoww_types::cast::to_u32(index), value))
        })
        .collect()
}

fn tech_key_hits(host: &dyn IntelHost, st: &std::sync::Arc<Static>, key: &str) -> std::rc::Rc<Vec<(u32, f64)>> {
    type Cache = (usize, u64, std::collections::HashMap<String, std::rc::Rc<Vec<(u32, f64)>>>);
    thread_local! {
        static HITS: std::cell::RefCell<Cache> = std::cell::RefCell::new((0, 0, std::collections::HashMap::new()));
    }
    let build = || std::rc::Rc::new(build_tech_key_hits(st, key));
    if host.cache_bypassed() {
        return build();
    }
    let digest = &st.data_fingerprint.simulation_digest;
    if digest.is_empty() {
        return build();
    }
    let mut digest_hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in digest.as_bytes() {
        digest_hash = (digest_hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    let address = std::sync::Arc::as_ptr(st) as usize;
    HITS.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.0 != address || cache.1 != digest_hash {
            cache.0 = address;
            cache.1 = digest_hash;
            cache.2.clear();
        }
        if let Some(hits) = cache.2.get(key) {
            return std::rc::Rc::clone(hits);
        }
        let hits = build();
        cache.2.insert(key.to_owned(), std::rc::Rc::clone(&hits));
        hits
    })
}
