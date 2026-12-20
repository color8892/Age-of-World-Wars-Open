#[cfg(test)]
#[test]
fn edge_access_matches_owner_scan_across_mask_boundary() {
    let allowed: Vec<Vec<u16>> = (0..130u16).map(|o| vec![o % 5, 6 + o % 3, 129, u16::MAX]).collect();
    let owners: Vec<u16> = (0..130).step_by(2).collect();
    for n in [0, 1, 3, 64, 65] {
        let active = &owners[..n];
        let access = edge_access(active, &allowed);
        for a in [0, 1, 6, 7, 8, 129, u16::MAX] {
            for b in [0, 2, 6, 8, 129, u16::MAX] {
                for restricted in [None, Some(1), Some(4), Some(126), Some(128)] {
                    let expected = active.iter().any(|&owner| {
                        let row = &allowed[usize::from(owner)];
                        restricted.is_none_or(|o| o == owner) && row.contains(&a) && row.contains(&b)
                    });
                    assert_eq!(access(a, b, restricted), expected);
                }
            }
        }
    }
}

#[test]
fn shipment_geometry_deduplicates_zones_and_checks_colliding_passage_keys() {
    let shipment = |owner, provinces| SeaSupplyShipment {
        owner,
        route: aoww_logistics::shipments::SeaRoute { provinces, ..Default::default() },
        ..Default::default()
    };
    let shipments =
        [shipment(3, vec![0, 2, 1, 2, 3, 4]), shipment(1, vec![2, 1, 1025, 1026, 4]), shipment(1, vec![0, 4]), shipment(1, vec![])];
    let passages = std::collections::BTreeMap::from([((1, 2), ()), ((2, 3), ())]);
    assert_eq!(shipment_passages(&passages, &shipments), vec![(1, 1, 2), (3, 1, 2), (3, 2, 3)]);
    let zones = [0, 2, 1, u16::MAX, 3];
    assert_eq!(sea_supply_traversed_zones(&zones, 4, &shipments), vec![(1, 2), (3, 1), (3, 2)]);
    assert_eq!(sea_supply_traversed_zones(&zones, usize::MAX, &shipments), vec![(1, 2), (3, 1), (3, 2), (3, u16::MAX)]);
    assert!(sea_supply_traversed_zones(&zones, 0, &shipments).is_empty());
}
