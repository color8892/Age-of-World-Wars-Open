#[cfg(test)]
mod index_tests {
    use aoww_world::air_zone_mapping::AirZoneMapping;
    use std::sync::Arc;

    fn checked(mapping: &AirZoneMapping) {
        for zone in [0, 1, 2, 3, 4, 7, 65534, u16::MAX] {
            let expected = mapping.iter().enumerate().filter_map(|(p, &z)| (z == zone).then_some(p)).collect::<Vec<_>>();
            assert_eq!(mapping.provinces(zone), expected);
            let old = mapping
                .iter()
                .enumerate()
                .filter(|(_, z)| **z == zone)
                .fold(0.0_f64, |sum, (p, _)| sum + [1.0e16, 1.0, 0.25, 3.0, 7.5][p % 5]);
            let indexed = mapping.provinces(zone).iter().fold(0.0_f64, |sum, &p| sum + [1.0e16, 1.0, 0.25, 3.0, 7.5][p % 5]);
            assert_eq!(indexed.to_bits(), old.to_bits(), "zone {zone} retains floating accumulation order");
        }
    }

    #[test]
    fn air_zone_index_mutable_vec_entries_invalidate_and_preserve_scan_bits() {
        let mut mapping: AirZoneMapping = vec![3, u16::MAX, 1, 3, 65534, 0, 1].into();
        checked(&mapping);
        mapping[0] = 1;
        checked(&mapping);
        *mapping.get_mut(1).unwrap() = 2;
        checked(&mapping);
        for z in mapping.iter_mut() {
            *z = 3;
        }
        checked(&mapping);
        mapping.fill(7);
        checked(&mapping);
        mapping.push(u16::MAX);
        checked(&mapping);
        mapping.resize(12, 65534);
        checked(&mapping);
        mapping.swap(0, 11);
        checked(&mapping);
        mapping.truncate(5);
        checked(&mapping);
        let slice: &mut [u16] = mapping.as_mut();
        slice[1] = 4;
        checked(&mapping);
        let vector: &mut Vec<u16> = mapping.as_mut();
        *vector = vec![1, 0, 3, 1, 4];
        checked(&mapping);
        let taken = std::mem::take(&mut *mapping);
        assert_eq!(taken, vec![1, 0, 3, 1, 4]);
        checked(&mapping);
        mapping.extend(taken);
        checked(&mapping);
        (&mut mapping).into_iter().into_slice().fill(2);
        checked(&mapping);
        let previous = std::mem::replace(&mut mapping, vec![3, 1, 3, u16::MAX, 1].into());
        checked(&previous);
        checked(&mapping);
        mapping = vec![0, 3, 0, 3, 0].into();
        checked(&mapping);
        mapping.clear();
        checked(&mapping);
        assert_eq!(mapping.clone().into_iter().collect::<Vec<_>>(), Vec::<u16>::new());
    }

    #[test]
    fn air_zone_index_clone_and_arc_mutation_keep_assignments_independent() {
        let mut original = Arc::new(AirZoneMapping::from(vec![3, 0, 3, u16::MAX]));
        checked(&original);
        let shared = original.clone();
        Arc::make_mut(&mut original)[0] = 1;
        checked(&original);
        checked(&shared);
        assert_eq!(shared.provinces(3), &[0, 2]);
        assert_eq!(original.provinces(3), &[2]);
        let mut cloned = shared.as_ref().clone();
        assert!(!cloned.is_index_cached(), "clones start with a cold derived index");
        checked(&cloned);
        cloned.clone_from(&original);
        assert!(!cloned.is_index_cached());
        checked(&cloned);
        assert_eq!(cloned, original.as_ref().clone());
        assert_eq!(cloned, vec![1, 0, 3, u16::MAX]);
    }

    #[test]
    fn air_zone_index_first_query_one_and_eight_threads_match_forward_scan() {
        let assignments = (0..1000).map(|p| [0, 3, 1, u16::MAX, 65534][p % 5]).collect::<Vec<_>>();
        let one = AirZoneMapping::from(assignments.clone());
        checked(&one);
        let eight = Arc::new(AirZoneMapping::from(assignments));
        assert!(!eight.is_index_cached());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let mapping = eight.clone();
                scope.spawn(move || checked(&mapping));
            }
        });
        for zone in [0, 1, 3, u16::MAX, 65534] {
            assert_eq!(one.provinces(zone), eight.provinces(zone));
        }
    }
}
