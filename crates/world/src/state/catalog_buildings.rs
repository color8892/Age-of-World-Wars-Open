#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CatalogBuilding {
    pub state: u32,
    pub province: u32,
    pub id: String,
    pub levels: u16,
    pub damage_milli: u32,
    pub repair_speed_millionths: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CatalogProject {
    pub owner: u16,
    pub state: u32,
    pub province: u32,
    pub id: String,
    pub repair: bool,
    pub progress: i64,
}
