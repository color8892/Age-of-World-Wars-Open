//! Private operations exercised by the standalone game_data tests.
use super::{Country, CountryHistory, HashMap, HashSet, Path};

pub fn load_countries(game_dir: &Path) -> (Vec<Country>, HashMap<String, u16>) {
    super::load_countries(game_dir)
}

pub fn load_history(
    game_dir: &Path,
    countries: &[Country],
    installed_dlcs: &HashSet<String>,
    start_tables: &crate::start_tables::StartTables,
) -> Vec<CountryHistory> {
    super::history::load_history(game_dir, countries, installed_dlcs, start_tables)
}
