use super::*;

// ---------------------------------------------------------------------------
// Naval order of battle
// ---------------------------------------------------------------------------

/// The equipment reference inside one OOB ship entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OobEquipmentRef {
    /// The hull (or legacy hull) name, e.g. `ship_hull_cruiser_panzerschiff`.
    pub hull: String,
    pub amount: u32,
    /// `owner = TAG` inside the equipment block: who the *design* belongs to.
    /// The ship itself belongs to the fleet's country.
    pub design_owner: Option<String>,
    pub version_name: Option<String>,
}

/// One `ship = { ... }` entry of a task force.
#[derive(Debug, Clone, Default)]
pub struct OobShip {
    /// Display name (`name = "Admiral Scheer"`); not an identity.
    pub name: String,
    /// The sub-unit class (`definition = heavy_cruiser`).
    pub definition: String,
    pub pride_of_the_fleet: bool,
    pub start_experience_factor: Option<f32>,
    pub equipment: Vec<OobEquipmentRef>,
}

#[derive(Debug, Clone, Default)]
pub struct OobTaskForce {
    pub name: String,
    pub location: Option<u32>,
    pub ships: Vec<OobShip>,
}

#[derive(Debug, Clone, Default)]
pub struct OobFleet {
    pub name: String,
    pub naval_base: Option<u32>,
    pub task_forces: Vec<OobTaskForce>,
}

/// A parsed `history/units/*naval*.txt` file. Ships written outside a task
/// force (or outside a fleet) are collected into synthetic containers so the
/// tree is always total.
#[derive(Debug, Clone, Default)]
pub struct NavalOob {
    pub fleets: Vec<OobFleet>,
}

/// Production orders (`add_equipment_production`) present in the file. This
/// batch does not model shipbuilding; the entries are counted and kept for
/// diagnosis instead of being dropped silently.
#[derive(Debug, Clone, Default)]
pub struct OobProductionEntry {
    pub equipment: String,
    pub amount: i64,
    pub ordered_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NavalOobFile {
    pub oob: NavalOob,
    pub production: Vec<OobProductionEntry>,
}

fn parse_ship(b: &Block) -> OobShip {
    let mut ship = OobShip {
        name: b.get_str("name").unwrap_or_default().to_owned(),
        definition: b.get_str("definition").unwrap_or_default().to_owned(),
        pride_of_the_fleet: b.get_str("pride_of_the_fleet").is_some_and(|p| p == "yes"),
        start_experience_factor: b.get_f64("start_experience_factor").map(aoww_types::cast::f64_to_f32),
        equipment: Vec::new(),
    };
    if let Some(eq) = b.get_block("equipment") {
        for item in &eq.items {
            let Some(hull) = item.key else { continue };
            let Some(eb) = item.value.as_block() else { continue };
            ship.equipment.push(OobEquipmentRef {
                hull: hull.to_owned(),
                amount: aoww_types::cast::to_u32(eb.get_i64("amount").unwrap_or(1).max(0)),
                design_owner: eb.get_str("owner").map(str::to_owned),
                version_name: eb.get_str("version_name").map(str::to_owned),
            });
        }
    }
    ship
}

fn parse_task_force(b: &Block, into: &mut OobTaskForce) {
    for item in &b.items {
        if item.key == Some("ship")
            && let Some(sb) = item.value.as_block()
        {
            into.ships.push(parse_ship(sb));
        }
    }
}

/// Parses the text of a naval OOB file. Lenient like the game: unknown keys
/// are ignored, ships outside task forces land in synthetic containers.
pub fn parse_naval_oob(src: &str) -> NavalOobFile {
    let (root, _) = pdx::parse(src);
    let mut file = NavalOobFile::default();
    let Some(units) = root.get_block("units") else { return file };

    let mut loose_fleet = OobFleet { name: String::new(), naval_base: None, task_forces: Vec::new() };

    for item in &units.items {
        match item.key {
            Some("fleet") => {
                let Some(fb) = item.value.as_block() else { continue };
                let mut fleet = OobFleet {
                    name: fb.get_str("name").unwrap_or_default().to_owned(),
                    // An id outside u32 is no province: drop it instead of wrapping.
                    naval_base: fb.get_i64("naval_base").and_then(|v| u32::try_from(v).ok()),
                    task_forces: Vec::new(),
                };
                let mut loose_tf = OobTaskForce { name: String::new(), location: fleet.naval_base, ships: Vec::new() };
                for fi in &fb.items {
                    match fi.key {
                        Some("task_force") => {
                            if let Some(tb) = fi.value.as_block() {
                                let mut tf = OobTaskForce {
                                    name: tb.get_str("name").unwrap_or_default().to_owned(),
                                    location: tb.get_i64("location").and_then(|v| u32::try_from(v).ok()),
                                    ships: Vec::new(),
                                };
                                parse_task_force(tb, &mut tf);
                                fleet.task_forces.push(tf);
                            }
                        }
                        Some("ship") => {
                            if let Some(sb) = fi.value.as_block() {
                                loose_tf.ships.push(parse_ship(sb));
                            }
                        }
                        _ => {}
                    }
                }
                if !loose_tf.ships.is_empty() {
                    fleet.task_forces.push(loose_tf);
                }
                if !fleet.task_forces.is_empty() {
                    file.oob.fleets.push(fleet);
                }
            }
            Some("ship") => {
                if let Some(sb) = item.value.as_block() {
                    let mut tf = OobTaskForce { name: String::new(), location: None, ships: Vec::new() };
                    tf.ships.push(parse_ship(sb));
                    loose_fleet.task_forces.push(tf);
                }
            }
            Some("add_equipment_production") => {
                if let Some(pb) = item.value.as_block()
                    && let Some(eb) = pb.get_block("equipment")
                {
                    file.production.push(OobProductionEntry {
                        equipment: eb.get_str("type").unwrap_or_default().to_owned(),
                        amount: eb.get_i64("amount").unwrap_or(0),
                        ordered_name: eb.get_str("ordered_name").map(str::to_owned),
                    });
                }
            }
            _ => {}
        }
    }
    if loose_fleet.task_forces.iter().any(|t| !t.ships.is_empty()) {
        file.oob.fleets.push(loose_fleet);
    }
    file
}

/// Reads and parses one naval OOB file.
pub fn load_naval_oob_file(path: &Path) -> std::io::Result<NavalOobFile> {
    let src = pdx::read_text(path)?;
    Ok(parse_naval_oob(&src))
}

/// One `set_naval_oob` reference: the file it loads and the DLC condition it
/// sits behind (the game loads either the MTG or the legacy OOB, never both).
#[derive(Debug, Clone, PartialEq)]
pub struct OobRef {
    pub tag: String,
    pub stem: String,
    pub condition: VariantCondition,
}

impl OobRef {
    /// Whether the engine with `dlc` state loads this OOB at all.
    pub fn active(&self, dlc: &dyn DlcEligibility) -> bool {
        self.condition.eligible(dlc)
    }
}
