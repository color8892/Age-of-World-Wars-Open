//! Read-only numbers of a country for the player interface: population, party popularity, command power,
//! preferred tactic and medals on offer.
use super::{PoliticsHost, World, state_population};
use aoww_types::CountryId;

/// People living in the states the country owns.
pub fn country_population(w: &World, country: CountryId) -> i64 {
    (0..w.st.states.len()).filter(|&s| w.state_owner.get(s).map(|o| o.raw()) == Some(country.raw())).map(|s| state_population(w, s)).sum()
}

/// Popularity of the four ideologies in the country (shares of 1).
pub fn party_popularity(w: &World, country: CountryId) -> [f64; 4] {
    w.politics.popularity.get(country.index()).copied().unwrap_or_default()
}

/// Command power in hundredths.
pub fn command_power(w: &World, country: CountryId) -> i32 {
    w.experience.command_power.get(country.index()).copied().unwrap_or(0)
}

/// The tactic the country prefers, if any.
pub fn preferred_tactic(w: &World, country: CountryId) -> Option<&str> {
    w.army_command.preferred_tactics.iter().find(|p| p.country == country).map(|p| p.tactic.as_str())
}

/// The tactics the country may prefer now, sorted: unlocked ones except the assault, the counter-attack and
/// the evasion.
pub fn preferable_tactics(w: &World, host: &dyn PoliticsHost, country: CountryId) -> Vec<String> {
    host.unlocked_tactics(w, country).into_iter().filter(|t| host.is_preferable_tactic(t)).collect()
}

/// The medals the country may award now, as (index, id) pairs.
pub fn available_medals(w: &World, host: &dyn PoliticsHost, country: CountryId) -> Vec<(u16, String)> {
    w.st.unit_medals
        .medals
        .iter()
        .enumerate()
        .filter(|&(i, _)| host.unit_medal_available(w, country, i))
        .map(|(i, m)| (aoww_types::cast::to_u16(i), m.id.clone()))
        .collect()
}

/// Whether `division` already wears `medal`.
pub fn division_has_medal(w: &World, division: u32, medal: u16) -> bool {
    u8::try_from(medal).is_ok_and(|m| w.people.unit_medals_awarded.contains(&(division, m)))
}
