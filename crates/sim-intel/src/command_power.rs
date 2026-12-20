//! Daily command power and reservations for active raids.
use aoww_types::CountryId;
use aoww_world::World;

/// Command power (×100) a day: `BASE_COMMAND_POWER_GAIN` plus `command_power_gain`, times
/// `1 + command_power_gain_mult`; never negative.
pub fn command_power_gain(w: &World, c: usize) -> i32 {
    let m = w.countries.country_mods.get(c).copied().unwrap_or_default();
    let base = w.st.defines.command_power_daily as f32 / 100.0;
    aoww_types::cast::f32_to_i32((((base + m.command_power_gain) * (1.0 + m.command_power_gain_mult)).max(0.0) * 100.0).round())
}

/// Available command-power cap (×100): the modified national cap minus raid allocations.
pub fn command_power_cap(w: &World, c: usize) -> i32 {
    let m = w.countries.country_mods.get(c).copied().unwrap_or_default();
    let base = w.st.defines.command_power_cap as f32 / 100.0;
    aoww_types::cast::f32_to_i32((((base + m.max_command_power) * (1.0 + m.max_command_power_mult)).max(0.0) * 100.0).round())
        .saturating_sub(crate::raids::setup::raid_reserved_command_power(w, CountryId(aoww_types::cast::to_u16(c))))
        .max(0)
}

pub fn accrue(w: &mut World) {
    // Command power grows per day, up to the cap (both with the country's modifiers).
    for c in 0..w.experience.command_power.len() {
        let (gain, cap) = (command_power_gain(w, c), command_power_cap(w, c));
        if let Some(cp) = w.experience.command_power.get_mut(c)
            && *cp < cap
        {
            *cp = cp.saturating_add(gain).min(cap);
        }
    }
}
