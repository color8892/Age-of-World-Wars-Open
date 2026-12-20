use aoww_logistics::shipments::SeaRoute;
use aoww_save::{Bin, Saveable};

#[derive(Default)]
pub struct SavedSeaRoute {
    pub division: u32,
    pub route: SeaRoute,
}

impl Saveable for SavedSeaRoute {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.division);
        b.vec(&mut self.route.provinces);
        b.num(&mut self.route.distance_m);
    }
}

/// Daily trade hull allocation, retained through raids and save/load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeaShipment {
    pub owner: u16,
    pub seller: u16,
    pub res: u8,
    pub convoys: u32,
    pub route: SeaRoute,
}

impl Saveable for SeaShipment {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.seller);
        b.num(&mut self.res);
        b.num(&mut self.convoys);
        b.vec(&mut self.route.provinces);
        b.num(&mut self.route.distance_m);
    }
}
