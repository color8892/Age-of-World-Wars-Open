//! Absolute native leader-role expiry dates; identity and role remain distinct.
use crate::pdx::{self, Block};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};
#[derive(Clone, Debug, Default)]
pub struct LeaderExpiryData {
    pub roles: BTreeMap<(String, String), u64>,
    pub history: Vec<(String, String, String, u64)>,
}
pub fn date_hour(date: &str) -> Result<u64, String> {
    let parts =
        date.split('.').map(str::parse::<i64>).collect::<Result<Vec<_>, _>>().map_err(|_| format!("invalid leader expiry {date}"))?;
    if !(3..=4).contains(&parts.len()) {
        return Err(format!("invalid leader expiry {date}"));
    }
    let &[y, m, d, ..] = parts.as_slice() else {
        return Err(format!("invalid leader expiry {date}"));
    };
    let h = parts.get(3).copied().unwrap_or(0);
    const DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let m_idx = usize::try_from(m - 1).ok().filter(|&i| i < DAYS.len());
    if !(1..=12).contains(&m) || m_idx.and_then(|i| DAYS.get(i)).is_none_or(|&max_d| d < 1 || d > max_d) || !(0..=23).contains(&h) {
        return Err(format!("invalid leader expiry {date}"));
    }
    let prefix_days = m_idx.and_then(|i| DAYS.get(..i)).map_or(0, |s| s.iter().sum::<i64>());
    let day = y
        .checked_sub(1936)
        .and_then(|n| n.checked_mul(365))
        .and_then(|n| n.checked_add(prefix_days))
        .and_then(|n| n.checked_add(d - 1))
        .ok_or("leader expiry overflow")?;
    let hour = aoww_types::cast::to_u64(day.checked_mul(24).and_then(|n| n.checked_add(h)).ok_or("leader expiry overflow")?.max(0));
    if hour > u32::MAX as u64 * 24 + 23 {
        return Err("leader expiry exceeds simulation clock".into());
    }
    Ok(hour)
}
pub fn load(dir: &Path, dlcs: &HashSet<String>) -> Result<LeaderExpiryData, String> {
    let mut result = LeaderExpiryData::default();
    for (relative, characters) in [("common/characters", true), ("history/countries", false)] {
        let directory = dir.join(relative);
        if !directory.exists() {
            continue;
        }
        let mut files = std::fs::read_dir(&directory)
            .map_err(|e| e.to_string())?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        files.retain(|p| p.extension().is_some_and(|e| e == "txt"));
        files.sort();
        for path in files {
            let text = pdx::read_text(&path).map_err(|e| e.to_string())?;
            let (root, _) = pdx::parse(&text);
            if characters {
                for list in root.get_all("characters").filter_map(|v| v.as_block()) {
                    for item in &list.items {
                        let (Some(id), Some(outer)) = (item.key, item.value.as_block()) else {
                            continue;
                        };
                        let Some(active) = crate::characters::select_active_instance(outer, dlcs) else {
                            continue;
                        };
                        let mut blocks = active.get_all("country_leader").filter_map(|v| v.as_block()).collect::<Vec<_>>();
                        if blocks.is_empty() {
                            blocks = outer.get_all("country_leader").filter_map(|v| v.as_block()).collect();
                        }
                        for role in blocks {
                            if let (Some(ideology), Some(expire)) = (role.get_str("ideology"), role.get_str("expire")) {
                                result.roles.insert(
                                    (id.into(), ideology.into()),
                                    date_hour(expire).map_err(|e| format!("{}: {e}", path.display()))?,
                                );
                            }
                        }
                    }
                }
            } else {
                let tag = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").split_whitespace().next().unwrap_or("");
                history_roles(&root, tag, &mut result.history).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
    }
    result.history.sort();
    result.history.dedup();
    Ok(result)
}
fn history_roles(block: &Block<'_>, tag: &str, out: &mut Vec<(String, String, String, u64)>) -> Result<(), String> {
    for item in &block.items {
        let (Some(key), Some(value)) = (item.key, item.value.as_block()) else {
            continue;
        };
        if key == "create_country_leader" {
            if let (Some(name), Some(ideology), Some(expire)) = (value.get_str("name"), value.get_str("ideology"), value.get_str("expire"))
            {
                out.push((tag.into(), name.into(), ideology.into(), date_hour(expire)?));
            }
        } else if key.chars().next().is_some_and(|c| c.is_ascii_digit()) && date_day(key).is_some_and(|d| d <= 0) {
            history_roles(value, tag, out)?;
        }
    }
    Ok(())
}

/// Days since 1936.1.1 of a `YYYY.M.D` date on the game's 365-day calendar.
fn date_day(s: &str) -> Option<i64> {
    let mut it = s.split('.').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next().flatten().unwrap_or(1), it.next().flatten().unwrap_or(1));
    const MONTH_START: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let idx = usize::try_from(m.clamp(1, 12) - 1).ok()?;
    Some((y - 1936) * 365 + *MONTH_START.get(idx)? + d - 1)
}

#[cfg(test)]
#[path = "leader_expiry_data_unit_tests.rs"]
mod tests;
