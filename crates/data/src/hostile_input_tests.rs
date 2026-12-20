//! Deterministic mutation fuzzing of the data-file parsers that take text.
//!
//! The corpus is synthetic script text in the shapes the loaders read. Mutated text
//! (flipped bytes, cuts, junk runs, stray braces, repeated chunks) must come back as a
//! value or an `Err`, never as a panic or a stack overflow: a malformed data or pack file
//! reaches these parsers from outside the program. `AOWW_FUZZ_ROUNDS` raises the budget.

use crate::pdx;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

fn next(rng: &mut u64) -> u64 {
    *rng = rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

const JUNK: &[u8] = b"{}=<>!#\"\\ \n@-.0:";
const NUMBERS: &[&str] = &["0", "-1", "99999999999999999999", "1e309", "nan", "-0.0", "2147483648", "4294967296", "1.5.2"];

fn mutate(seed: &str, rng: &mut u64) -> String {
    let mut bytes = seed.as_bytes().to_vec();
    for _ in 0..1 + next(rng) % 5 {
        let at = (next(rng) % bytes.len().max(1) as u64) as usize;
        match next(rng) % 7 {
            0 if !bytes.is_empty() => bytes[at] ^= 1 << (next(rng) % 8),
            1 => bytes.truncate(at),
            2 if !bytes.is_empty() => bytes[at] = JUNK[(next(rng) % JUNK.len() as u64) as usize],
            3 => drop(
                bytes.splice(at..at, std::iter::repeat_n(JUNK[(next(rng) % JUNK.len() as u64) as usize], 1 + (next(rng) % 30) as usize)),
            ),
            4 if !bytes.is_empty() => {
                let end = (at + (next(rng) % 40) as usize).min(bytes.len());
                let piece = bytes[at..end].to_vec();
                drop(bytes.splice(at..at, piece));
            }
            5 => {
                // Replace the token that starts at a digit-ish place with an extreme number.
                let number = NUMBERS[(next(rng) % NUMBERS.len() as u64) as usize];
                drop(bytes.splice(at..(at + 1).min(bytes.len()), number.bytes()));
            }
            _ => bytes.insert(at, next(rng) as u8),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn rounds() -> u32 {
    std::env::var("AOWW_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500)
}

/// Runs `body` on mutations of every seed; returns the first few inputs that panicked.
fn hunt(name: &str, seeds: &[&str], body: impl Fn(&str)) {
    let mut rng = 0xDA7A_0001_u64 ^ name.len() as u64;
    let mut failures = Vec::new();
    for round in 0..rounds() {
        let text = mutate(seeds[round as usize % seeds.len()], &mut rng);
        if catch_unwind(AssertUnwindSafe(|| body(&text))).is_err() && failures.len() < 3 {
            failures.push(text);
        }
    }
    for seed in seeds {
        body(seed);
    }
    assert!(failures.is_empty(), "{name} panicked on mutated input, e.g. {failures:?}");
}

#[test]
fn pack_manifest_never_panics() {
    hunt("pack", &["name = test_pack\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = own\n"], |text| {
        let _ = crate::pack::parse_manifest(text);
    });
}

#[test]
fn technology_sharing_source_never_panics() {
    hunt(
        "sharing",
        &[
            "technology_sharing_group = { id = g research_sharing_per_country_bonus = 0.05 name = N desc = D \
             visible = { tag = GER } available = { has_war = no } }",
            "technology_sharing_group = { id = a research_sharing_per_country_bonus = 0.1 }\ntechnology_sharing_group = { id = b research_sharing_per_country_bonus = 0.2 }",
        ],
        |text| {
            let _ = crate::technology_sharing::parse_source(Path::new("f.txt"), text);
        },
    );
}

#[test]
fn modifier_and_rule_tables_never_panic() {
    hunt(
        "tables",
        &[
            "modifiers = { ace_a = { type = { fighter } chance = 0.1 modifiers = { air_attack_factor = 0.1 } } }",
            "BOP_X = { initial_value = 0.3 range = { id = r_1 min = -1 max = 0 modifier = { political_power_factor = 0.1 } } }",
            "RULE = { name = R option = { name = A } default = { name = B } } strategy = { enable = { tag = GER } }",
        ],
        |text| {
            let owned = vec![text.to_owned()];
            let _ = crate::aces::from_texts(&owned);
            let _ = crate::bop::from_texts(&owned, &owned);
            let _ = crate::game_rules::from_texts(&owned, &owned);
        },
    );
}

#[test]
fn targeted_decisions_never_panic() {
    hunt(
        "targeted",
        &[
            "category_x = { decision_a = { icon = i cost = 10 days_remove = 5 target_trigger = { tag = FRA } \
             visible = { always = yes } complete_effect = { add_political_power = 5 } } }",
            "category_x = { decision_a = { targets = { GER ITA } target_array = global.x fire_only_once = yes \
             state_target = yes target_root_trigger = { has_war = yes } } }",
        ],
        |text| {
            let _ = crate::targeted_decision_data::TargetedDecisionData::from_str("fixture/f.txt", text);
        },
    );
}

#[test]
fn block_parsers_never_panic() {
    let tags: HashMap<String, u16> = HashMap::from([("GER".to_owned(), 1), ("FRA".to_owned(), 2)]);
    hunt(
        "blocks",
        &[
            "state = { id = 64 name = STATE_64 manpower = 100 state_category = town provinces = { 1 2 3 } \
             resources = { steel = 5 } history = { owner = GER add_core_of = GER buildings = { infrastructure = 3 } \
             victory_points = { 375 5 } 1939.1.1 = { owner = FRA } } }",
            "event = { id = e.1 title = t desc = d option = { name = o ai_chance = { base = 1 } add_stability = 0.1 } }",
            "focus = { id = F x = 3 y = -1 cost = 10 prerequisite = { focus = A } mutually_exclusive = { focus = B } \
             available = { has_war = no } completion_reward = { add_stability = 0.1 } }",
            "infantry = { max_strength = 25 max_organisation = 60 hardness = 0.1 combat_width = 2 manpower = 1000 \
             need = { infantry_equipment = 100 } terrain_a = { movement = -0.1 } }",
            "color = rgb { 1 300 -2 } color = hsv { 0.2 0.3 } color = { 1 2 3 4 } 1936.1.1 = 1932.11.8 \"1932.11.8\" 0.0.0",
        ],
        |text| {
            let (root, _) = pdx::parse(text);
            let consts = HashMap::new();
            let _ = crate::world_data::parse_state(&root, &tags);
            let _ = crate::events::parse_event(&root, &consts, "country_event");
            for item in &root.items {
                let Some(block) = item.value.as_block() else { continue };
                let _ = crate::events::parse_event(block, &consts, "country_event");
                let _ = crate::focus::FocusTree::parse_single_focus(block);
                let _ = crate::units_data::SupportStats::parse(block);
                let _ = crate::units_data::BattalionStats::parse(block);
                let _ = crate::units_data::BattalionMult::parse_all(block);
                let _ = crate::units_data::parse_sub_unit_modifier(block);
                let _ = crate::resources::parse_resources(block);
                let _ = crate::resources::parse(Some(block));
                let _ = crate::characters::ScientistRole::from_block(block);
                let _ = crate::world_data::parse_color(&item.value);
                if let Some(s) = item.value.as_str() {
                    let _ = crate::world_data::parse_history_date(s);
                }
                if let Some(k) = item.key {
                    let _ = crate::world_data::parse_history_date(k);
                }
            }
        },
    );
}
