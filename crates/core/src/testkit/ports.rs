//! Shared synthetic port network and scripted passage witnesses.
use crate::sim::{WarMode, World};
use crate::testkit::scenarios::prepare_sea_supply;
use std::sync::Arc;
pub fn fixture(two_destinations: bool) -> World {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.naval.fleet_registry.fleets.clear();
    w.air.wings.clear();
    w.buildings.local_supply.fill(0);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.pools.convoys.fill(100);
    w.equipment.train_stockpiles.fill(10000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = if two_destinations { vec![61, 62, 63, 64] } else { vec![61, 62, 63] };
    st.naval_bases[61] = 1;
    st.naval_bases[62] = 1;
    st.naval_bases[63] = 5;
    if two_destinations {
        st.naval_bases[64] = 5;
    }
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61, 62], 1));
    w
}

pub fn scripted_port_fixture() -> World {
    let mut w = fixture(true);
    let policy = "is_disabled = { OR = { AND = { passage_audit_probe = yes always = no } check_variable = { block_convoys = 1 } } }
                  required_provinces = { 1 } friend = { trade = yes } neutral = { trade = yes }";
    let script = crate::pdx::Script::from_block(&crate::pdx::parse(policy).0, &Default::default());
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    for a in [61u32, 62] {
        for b in map.neighbors(a as usize).to_vec() {
            map.sea_passages.insert(
                (a.min(b), a.max(b)),
                crate::sea_passage::Passage { name: "temporary port policy".into(), rule: Some(script.clone()) },
            );
        }
    }
    w
}

pub fn plan_scripted_ports(w: &mut World) -> (Vec<(u16, u32, u32)>, Vec<u8>) {
    prepare_sea_supply(w);
    if !w.naval.sea_supply_shipments.is_empty() {
        for port in [61, 62] {
            assert!(w.naval.sea_supply_shipments.iter().any(|s| s.route.provinces.first() == Some(&port)));
        }
    }
    let deliveries = crate::testkit::scenarios::sea_supply_deliveries(w);
    (deliveries, complete_bytes(w))
}

pub fn complete_bytes(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("sea-fast-path");
    crate::sim::save_state::save_to(w, &path).expect("synthetic funding fixture has a complete current save");
    crate::save::read(&path).unwrap()
}
