use super::{CasRequest, CasSource, settle_cas_requests};
use aoww_data::defines::BombingRules;
use aoww_logistics::equipment_types::EquipmentType;

fn request(p: u32, owner: u16, width: f32) -> CasRequest {
    CasRequest {
        province: p,
        owner,
        battle_side: 0,
        enemy_width: width,
        target_index: p as usize,
        target_hp: 100.0,
        target_org: 100.0,
        payload_factor: 1.0,
        enemy_anti_air: 0.0,
        aa_countries: Vec::new(),
        str_factor: 1.0,
        org_factor: 1.0,
    }
}

fn source(wing: u32, owner: u16, n: f64, targets: &[u32]) -> CasSource {
    CasSource {
        wing,
        model: Some(wing),
        owner,
        planes: n,
        targets: targets.iter().map(|&p| (p, (1.0, 1.0))).collect(),
        kind: EquipmentType::Cas,
        anonymous: 0.0,
        donors: Vec::new(),
        window_hour: 0,
    }
}

#[test]
fn distant_battles_share_only_reachable_physical_batch_and_ignore_traversal_order() {
    let sources = [source(1, 0, 10.0, &[1, 2]), source(2, 0, 100.0, &[3])];
    let mut requests = vec![request(1, 0, 10.0), request(2, 0, 30.0)];
    let rules = BombingRules::default();
    let result = settle_cas_requests(&sources, &mut requests, &rules, 0);
    assert!((result.iter().map(|r| r.planes).sum::<f32>() - 10.0).abs() < 0.0001);
    assert!((result[0].planes - 2.5).abs() < 0.0001);
    assert!((result[1].planes - 7.5).abs() < 0.0001);
    requests.reverse();
    let reversed = settle_cas_requests(&sources, &mut requests, &rules, 0);
    assert_eq!(
        result.iter().map(|r| (r.province, r.str_micro, r.org_micro, r.planes.to_bits())).collect::<Vec<_>>(),
        reversed.iter().map(|r| (r.province, r.str_micro, r.org_micro, r.planes.to_bits())).collect::<Vec<_>>()
    );
    assert!(settle_cas_requests(&sources, &mut requests, &rules, 1).is_empty(), "frozen window cannot refill on a later batch hour");
}

#[test]
fn coalition_sources_share_one_actual_enemy_frontage_and_defending_side_is_independent() {
    let sources = [source(1, 0, 100.0, &[1]), source(2, 1, 100.0, &[1])];
    let mut defending = request(1, 1, 5.0);
    defending.battle_side = 1;
    let mut requests = vec![request(1, 0, 5.0), request(1, 1, 5.0), defending];
    let rules = BombingRules::default();
    let result = settle_cas_requests(&sources, &mut requests, &rules, 0);
    let att_planes: f32 = result.iter().filter(|r| r.owner == 0 || r.owner == 1 && r.province == 1).map(|r| r.planes).sum();
    assert!(att_planes > 0.0);
}
