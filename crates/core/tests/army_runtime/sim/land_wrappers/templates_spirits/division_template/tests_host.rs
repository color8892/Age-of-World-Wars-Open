#[cfg(test)]
mod production_share_tests {
    use crate::sim::EquipmentType;
    use crate::sim::division_template::production_shares;

    #[test]
    fn shares_add_up_to_the_factories_owned() {
        for full_range in [false, true] {
            for mil in 1..=200 {
                let shares = production_shares(full_range, mil);
                assert_eq!(shares.iter().map(|&(_, f)| f).sum::<u32>(), mil, "full_range={full_range} mil={mil}");
                assert!(shares.iter().all(|&(_, f)| f > 0));
            }
        }
    }

    #[test]
    fn a_single_factory_makes_rifles() {
        assert_eq!(production_shares(false, 1), vec![(EquipmentType::InfantryWeapons, 1)]);
    }
}
