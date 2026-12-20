use super::Country;
use crate::pdx::Block;
use std::collections::HashSet;

/// Select a history value only in active DLC/date branches of the current country.
pub fn initial_history_value(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32), wanted: &str) -> Option<String> {
    fn date(key: &str) -> Option<(u32, u32, u32)> {
        let mut n = key.split('.').map(str::parse::<u32>);
        let result = (n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?);
        (n.next().is_none() && (1..=12).contains(&result.1) && (1..=31).contains(&result.2)).then_some(result)
    }
    fn apply(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32), wanted: &str, tag: &mut Option<String>) {
        let mut chain: Option<Option<bool>> = None;
        let mut dated = Vec::new();
        for item in &root.items {
            let Some(key) = item.key else {
                continue;
            };
            if let Some(day) = date(key) {
                if day <= start
                    && let Some(block) = item.value.as_block()
                {
                    dated.push((day, block));
                }
                chain = None;
                continue;
            }
            if key.eq_ignore_ascii_case("if") || key.eq_ignore_ascii_case("else_if") || key.eq_ignore_ascii_case("else") {
                let Some(block) = item.value.as_block() else {
                    chain = None;
                    continue;
                };
                let previous = if key.eq_ignore_ascii_case("if") { Some(false) } else { chain.flatten() };
                if previous == Some(false) {
                    let gate = if key.eq_ignore_ascii_case("else") {
                        Some(true)
                    } else {
                        block.get_block("limit").and_then(|limit| crate::characters::instance_dlc_allowed(limit, dlcs))
                    };
                    if gate == Some(true) {
                        apply(block, dlcs, start, wanted, tag);
                    } else if gate == Some(false)
                        && let Some(other) = block.get_block("else")
                    {
                        apply(other, dlcs, start, wanted, tag);
                    }
                    chain = Some(gate);
                } else {
                    chain = Some(previous);
                }
                continue;
            }
            chain = None;
            match key {
                key if key == wanted => {
                    if let Some(value) = item.value.as_str().filter(|value| {
                        !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    }) {
                        *tag = Some(value.to_owned());
                    }
                }
                "drop_cosmetic_tag" if wanted == "set_cosmetic_tag" => *tag = None,
                _ => {}
            }
        }
        dated.sort_by_key(|(day, _)| *day);
        for (_, block) in dated {
            apply(block, dlcs, start, wanted, tag);
        }
    }
    let mut tag = None;
    apply(root, dlcs, start, wanted, &mut tag);
    tag
}

/// Collect only active light chassis variants, respecting installed DLC and date.
pub fn initial_light_recon_designs(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> Vec<crate::pdx::Script> {
    fn date(key: &str) -> Option<(u32, u32, u32)> {
        let mut n = key.split('.').map(str::parse::<u32>);
        let result = (n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?);
        (n.next().is_none() && (1..=12).contains(&result.1) && (1..=31).contains(&result.2)).then_some(result)
    }
    fn apply(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32), out: &mut Vec<crate::pdx::Script>) {
        let mut chain: Option<Option<bool>> = None;
        let mut dated = Vec::new();
        for item in &root.items {
            let Some(key) = item.key else {
                continue;
            };
            if let Some(day) = date(key) {
                if day <= start
                    && let Some(block) = item.value.as_block()
                {
                    dated.push((day, block));
                }
                chain = None;
                continue;
            }
            if key.eq_ignore_ascii_case("if") || key.eq_ignore_ascii_case("else_if") || key.eq_ignore_ascii_case("else") {
                let Some(block) = item.value.as_block() else {
                    chain = None;
                    continue;
                };
                let previous = if key.eq_ignore_ascii_case("if") { Some(false) } else { chain.flatten() };
                if previous == Some(false) {
                    let gate = if key.eq_ignore_ascii_case("else") {
                        Some(true)
                    } else {
                        block.get_block("limit").and_then(|limit| crate::characters::instance_dlc_allowed(limit, dlcs))
                    };
                    if gate == Some(true) {
                        apply(block, dlcs, start, out);
                    } else if gate == Some(false)
                        && let Some(other) = block.get_block("else")
                    {
                        apply(other, dlcs, start, out);
                    }
                    chain = Some(gate);
                } else {
                    chain = Some(previous);
                }
                continue;
            }
            chain = None;
            if key == "create_equipment_variant"
                && let Some(block) = item.value.as_block()
                && block.get_str("type").is_some_and(|n| n.starts_with("light_tank_chassis_"))
            {
                let wrapper = Block { items: vec![item.clone()] };
                out.push(crate::pdx::Script::from_block(&wrapper, &Default::default()));
            }
        }
        dated.sort_by_key(|(day, _)| *day);
        for (_, block) in dated {
            apply(block, dlcs, start, out);
        }
    }
    let mut out = Vec::new();
    apply(root, dlcs, start, &mut out);
    out
}

/// Exact variant candidates share the initial-history date/DLC visitor; consumers classify from catalogs.
pub fn initial_equipment_variants(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> Vec<crate::pdx::Script> {
    let mut out = Vec::new();
    for_each_initial_history_item(root, dlcs, start, &mut |key, item| {
        if key == "create_equipment_variant" && item.value.as_block().and_then(|b| b.get_str("type")).is_some() {
            out.push(crate::pdx::Script::from_block(&Block { items: vec![item.clone()] }, &Default::default()));
        }
    });
    out
}

/// Collect only `complete_special_project` effects active at the selected history date. The
/// visitor owns the established undated/date ordering and DLC tri-state behavior; retain each
/// original effect as a script wrapper so world initialization can execute its payload later.
pub fn initial_special_projects(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> Vec<crate::pdx::Script> {
    let mut out = Vec::new();
    for_each_initial_history_item(root, dlcs, start, &mut |key, item| {
        if key.eq_ignore_ascii_case("complete_special_project") {
            let wrapper = Block { items: vec![item.clone()] };
            out.push(crate::pdx::Script::from_block(&wrapper, &Default::default()));
        }
    });
    out
}

/// Select persistent array initializers using the same date/DLC admission as other
/// start history. Preserve literal state/country/relative scopes rather than lifting
/// their payload into the country root (which would change THIS/PREV semantics).
pub fn initial_array_effects(
    root: &Block<'_>,
    countries: &[Country],
    dlcs: &HashSet<String>,
    start: (u32, u32, u32),
) -> (Vec<crate::pdx::Script>, Vec<String>) {
    fn array_key(key: &str) -> bool {
        ["add_to_array", "remove_from_array", "clear_array"].iter().any(|k| key.eq_ignore_ascii_case(k))
    }
    fn temp_key(key: &str) -> bool {
        [
            "set_temp_variable",
            "add_to_temp_variable",
            "subtract_from_temp_variable",
            "multiply_temp_variable",
            "divide_temp_variable",
            "round_temp_variable",
            "clamp_temp_variable",
            "clear_temp_variable",
        ]
        .iter()
        .any(|k| key.eq_ignore_ascii_case(k))
    }
    fn contains_array(block: &Block<'_>) -> bool {
        block.items.iter().any(|i| i.key.is_some_and(array_key) || i.value.as_block().is_some_and(contains_array))
    }
    fn history_date(key: &str) -> Option<(u32, u32, u32)> {
        let mut n = key.split('.').map(str::parse::<u32>);
        let day = (n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?);
        (n.next().is_none() && (1..=12).contains(&day.1) && (1..=31).contains(&day.2)).then_some(day)
    }
    fn array_at_start(block: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> bool {
        let (items, pending) = admitted(block, dlcs, start);
        !pending.is_empty()
            || items
                .iter()
                .any(|i| i.key.is_some_and(array_key) || i.value.as_block().is_some_and(|child| array_at_start(child, dlcs, start)))
    }
    // Array-specific admission keeps the shared history visitor unchanged, while
    // unknown active branches remain visible instead of looking like an empty array.
    fn admitted<'r, 'a>(
        block: &'r Block<'a>,
        dlcs: &HashSet<String>,
        start: (u32, u32, u32),
    ) -> (Vec<&'r crate::pdx::Item<'a>>, Vec<String>) {
        let mut items = Vec::new();
        let mut pending = Vec::new();
        let mut dated = Vec::new();
        let mut chain: Option<Option<bool>> = None;
        for item in &block.items {
            let Some(key) = item.key else {
                continue;
            };
            if let Some(day) = history_date(key) {
                if day <= start
                    && let Some(child) = item.value.as_block()
                {
                    dated.push((day, child));
                }
                chain = None;
                continue;
            }
            if key.eq_ignore_ascii_case("if") || key.eq_ignore_ascii_case("else_if") || key.eq_ignore_ascii_case("else") {
                let Some(child) = item.value.as_block() else {
                    chain = None;
                    continue;
                };
                let previous = if key.eq_ignore_ascii_case("if") { Some(false) } else { chain.flatten() };
                if previous == Some(false) {
                    let gate = if key.eq_ignore_ascii_case("else") {
                        Some(true)
                    } else {
                        child.get_block("limit").and_then(|limit| crate::characters::instance_dlc_allowed(limit, dlcs))
                    };
                    if gate == Some(true) {
                        let (mut selected, mut notes) = admitted(child, dlcs, start);
                        items.append(&mut selected);
                        pending.append(&mut notes);
                    } else if gate == Some(false) {
                        if let Some(other) = child.get_block("else") {
                            let (mut selected, mut notes) = admitted(other, dlcs, start);
                            items.append(&mut selected);
                            pending.append(&mut notes);
                        }
                    } else if array_at_start(child, dlcs, start) {
                        pending.push(format!("{key}: unknown history condition contains active array producer"));
                    }
                    chain = Some(gate);
                } else {
                    if previous.is_none() && chain.is_some() && array_at_start(child, dlcs, start) {
                        pending.push(format!("{key}: unresolved prior history branch contains active array producer"));
                    }
                    chain = Some(previous);
                }
                continue;
            }
            chain = None;
            items.push(item);
        }
        dated.sort_by_key(|(day, _)| *day);
        for (_, child) in dated {
            let (mut selected, mut notes) = admitted(child, dlcs, start);
            items.append(&mut selected);
            pending.append(&mut notes);
        }
        (items, pending)
    }
    fn select<'a>(
        block: &Block<'a>,
        countries: &[Country],
        dlcs: &HashSet<String>,
        start: (u32, u32, u32),
        pending: &mut Vec<String>,
    ) -> Block<'a> {
        let mut selected = Block::default();
        let (items, mut notes) = admitted(block, dlcs, start);
        pending.append(&mut notes);
        for item in items {
            let Some(key) = item.key else {
                continue;
            };
            if array_key(key) || temp_key(key) {
                selected.items.push(item.clone());
                continue;
            }
            let Some(child) = item.value.as_block() else {
                continue;
            };
            if !array_at_start(child, dlcs, start) {
                continue;
            }
            if key.eq_ignore_ascii_case("while_loop_effect") {
                // Native SOV's seed + temporary counter + twelve appends must share
                // one effect frame. Admit only pure array/temp bodies; never replay
                // unrelated World writes or rewrite their control dependency.
                let pure =
                    child.items.iter().all(|i| i.key.is_some_and(|k| array_key(k) || temp_key(k) || k.eq_ignore_ascii_case("limit")));
                let known_limit = child.get_block("limit").is_some_and(|limit| {
                    !limit.items.is_empty() && limit.items.iter().all(|i| i.key.is_some_and(|k| k.eq_ignore_ascii_case("check_variable")))
                });
                if pure && known_limit {
                    selected.items.push(item.clone());
                } else {
                    pending.push(format!("{key}: array producer requires unsupported World/control dependencies"));
                }
                continue;
            }
            let loop_scope = ["every_owned_state", "every_core_state", "every_controlled_state", "every_state"]
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name));
            let relative = ["ROOT", "THIS", "FROM", "PREV"].iter().any(|name| key.eq_ignore_ascii_case(name));
            if !(loop_scope || relative || key.parse::<u32>().is_ok() || countries.iter().any(|c| c.tag == key)) {
                pending.push(format!("{key}: array scope wrapper is not admitted"));
                continue;
            }
            let mut body = select(child, countries, dlcs, start, pending);
            if !contains_array(&body) {
                continue;
            }
            if loop_scope {
                // Preserve the ORIGINAL trigger/control AST, never execute it as effects.
                let mut metadata = child
                    .items
                    .iter()
                    .filter(|i| i.key.is_some_and(|k| k.eq_ignore_ascii_case("limit") || k.eq_ignore_ascii_case("random_select_amount")))
                    .cloned()
                    .collect::<Vec<_>>();
                metadata.append(&mut body.items);
                body.items = metadata;
            }
            selected.items.push(crate::pdx::Item { key: item.key, op: item.op, value: crate::pdx::Value::Block(body) });
        }
        selected
    }
    let mut pending = Vec::new();
    let selected = select(root, countries, dlcs, start, &mut pending);
    let effects =
        if !contains_array(&selected) { Vec::new() } else { vec![crate::pdx::Script::from_block(&selected, &Default::default())] };
    (effects, pending)
}

pub fn initial_cosmetic_tag(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> Option<String> {
    initial_history_value(root, dlcs, start, "set_cosmetic_tag")
}

/// Visits the history effects in force at `start`, in execution order: undated items first, then
/// dated blocks up to `start` by date; `if`/`else_if`/`else` chains follow their `has_dlc` limits
/// (as `initial_history_value`), and a branch whose limit is unknown is skipped.
pub fn for_each_initial_history_item<'a>(
    root: &Block<'a>,
    dlcs: &HashSet<String>,
    start: (u32, u32, u32),
    visit: &mut dyn FnMut(&str, &crate::pdx::Item<'a>),
) {
    fn date(key: &str) -> Option<(u32, u32, u32)> {
        let mut n = key.split('.').map(str::parse::<u32>);
        let result = (n.next()?.ok()?, n.next()?.ok()?, n.next()?.ok()?);
        (n.next().is_none() && (1..=12).contains(&result.1) && (1..=31).contains(&result.2)).then_some(result)
    }
    let mut chain: Option<Option<bool>> = None;
    let mut dated = Vec::new();
    for item in &root.items {
        let Some(key) = item.key else {
            continue;
        };
        if let Some(day) = date(key) {
            if day <= start
                && let Some(block) = item.value.as_block()
            {
                dated.push((day, block));
            }
            chain = None;
            continue;
        }
        if key.eq_ignore_ascii_case("if") || key.eq_ignore_ascii_case("else_if") || key.eq_ignore_ascii_case("else") {
            let Some(block) = item.value.as_block() else {
                chain = None;
                continue;
            };
            let previous = if key.eq_ignore_ascii_case("if") { Some(false) } else { chain.flatten() };
            if previous == Some(false) {
                let gate = if key.eq_ignore_ascii_case("else") {
                    Some(true)
                } else {
                    block.get_block("limit").and_then(|limit| crate::characters::instance_dlc_allowed(limit, dlcs))
                };
                if gate == Some(true) {
                    for_each_initial_history_item(block, dlcs, start, visit);
                } else if gate == Some(false)
                    && let Some(other) = block.get_block("else")
                {
                    for_each_initial_history_item(other, dlcs, start, visit);
                }
                chain = Some(gate);
            } else {
                chain = Some(previous);
            }
            continue;
        }
        chain = None;
        visit(key, item);
    }
    dated.sort_by_key(|(day, _)| *day);
    for (_, block) in dated {
        for_each_initial_history_item(block, dlcs, start, visit);
    }
}

/// Technology sharing groups the country belongs to at `start`: `add_to_tech_sharing_group` and
/// `remove_from_tech_sharing_group` applied in history order. Sorted, without duplicates.
pub fn initial_tech_sharing_groups(root: &Block<'_>, dlcs: &HashSet<String>, start: (u32, u32, u32)) -> Vec<String> {
    let mut groups = std::collections::BTreeSet::new();
    for_each_initial_history_item(root, dlcs, start, &mut |key, item| {
        let Some(id) = item.value.as_str() else { return };
        if key.eq_ignore_ascii_case("add_to_tech_sharing_group") {
            groups.insert(id.to_owned());
        } else if key.eq_ignore_ascii_case("remove_from_tech_sharing_group") {
            groups.remove(id);
        }
    });
    groups.into_iter().collect()
}
