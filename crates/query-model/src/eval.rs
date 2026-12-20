//! AI evaluation benchmark: runs a scenario and prints a scorecard of the major powers at
//! checkpoints, as tab-separated lines that can be saved and compared with a later run.
//!
//! The numbers are descriptive, not a score: territory, army, industry and wars say how a
//! change to the AI moved the world, and the world checksum says whether it moved at all.

use aoww_world::World;
use std::collections::BTreeMap;

pub const MAJORS: [&str; 8] = ["GER", "FRA", "ENG", "SOV", "ITA", "JAP", "USA", "CHI"];
const FIELDS: [&str; 9] = ["provinces", "lost", "divisions", "strength", "mil", "civ", "manpower_k", "wars", "air"];

/// One country at one checkpoint.
pub fn row(w: &World, c: u16) -> [i64; 9] {
    crate::inspection::evaluation_row(w, c)
}

/// Scorecard lines for every major at `w.day`: `day tag field... ` (tab separated).
pub fn scorecard(w: &World, tags: &[(String, u16)]) -> Vec<String> {
    tags.iter()
        .map(|(tag, c)| {
            let r = row(w, *c);
            format!("{}\t{tag}\t{}", w.day, r.iter().map(|v| v.to_string()).collect::<Vec<_>>().join("\t"))
        })
        .collect()
}

pub fn header() -> String {
    format!("day\ttag\t{}", FIELDS.join("\t"))
}

/// Compares scorecard lines with a saved baseline: per (day, tag), the change of each field.
pub fn compare(baseline: &str, now: &[String]) -> Vec<String> {
    let parse = |l: &str| -> Option<((u32, String), Vec<i64>)> {
        let mut it = l.split('\t');
        let day = it.next()?.parse().ok()?;
        let tag = it.next()?.to_string();
        Some(((day, tag), it.map(|v| v.parse().ok()).collect::<Option<Vec<i64>>>()?))
    };
    let old: BTreeMap<_, _> = baseline.lines().filter_map(parse).collect();
    let mut out = vec![format!("day\ttag\t{}   (change against the baseline)", FIELDS.join("\t"))];
    for line in now {
        let Some((key, new)) = parse(line) else { continue };
        let Some(was) = old.get(&key) else { continue };
        let d: Vec<String> = new.iter().zip(was).map(|(n, o)| format!("{:+}", n - o)).collect();
        out.push(format!("{}\t{}\t{}", key.0, key.1, d.join("\t")));
    }
    out
}

/// A limited war for judging the AI under real pressure: the listed wars are declared on day 0
/// of the dynamic scenario and the rest of the world carries on as usual. Unlike the historical
/// stress scenario, every country not named here is at peace, so the numbers are about the
/// named countries' own decisions.
pub struct Scenario {
    pub name: &'static str,
    /// (attacker, defender) tag pairs.
    pub wars: &'static [(&'static str, &'static str)],
    /// A sustained multi-front war (run for a year by default) rather than a quick limited one.
    pub long: bool,
}

pub const SCENARIOS: [Scenario; 7] = [
    Scenario { name: "france39", wars: &[("GER", "FRA")], long: false },
    Scenario { name: "poland", wars: &[("GER", "POL")], long: false },
    Scenario { name: "finland", wars: &[("SOV", "FIN")], long: false },
    Scenario { name: "china", wars: &[("JAP", "CHI")], long: false },
    Scenario { name: "west", wars: &[("GER", "POL"), ("GER", "FRA"), ("GER", "ENG")], long: true },
    Scenario { name: "east", wars: &[("GER", "POL"), ("GER", "SOV")], long: true },
    Scenario { name: "pacific", wars: &[("JAP", "CHI"), ("JAP", "USA"), ("JAP", "ENG")], long: true },
];

/// How one side of a scenario ended: its numbers at the end and the weighted score.
///
/// `score = fielded divisions (strength in full divisions) + factories / 2 + net provinces / 10`:
/// an army that is still there and supplied, an industry that kept growing, and ground gained or
/// lost. The weights are a judgement, kept here in one place so they can be argued with.
pub struct SideResult {
    pub tag: String,
    pub fielded: i64,
    pub factories: i64,
    pub net_provinces: i64,
}

impl SideResult {
    pub fn score(&self) -> i64 {
        self.fielded + self.factories / 2 + self.net_provinces / 10
    }
}

pub fn side_result(w: &World, start: &[i64; 9], tag: &str, c: u16) -> SideResult {
    let end = row(w, c);
    SideResult { tag: tag.to_string(), fielded: end[3], factories: end[4] + end[5], net_provinces: end[0] - start[0] }
}

#[cfg(test)]
#[path = "eval_unit_tests.rs"]
mod tests;
