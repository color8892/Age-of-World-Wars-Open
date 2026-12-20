#[cfg(test)]
mod tests {
    use crate::sim::CountryId;
    use crate::sim::WarMode;
    use aoww_sim_land::theatres::border_distance;
    use aoww_sim_land::theatres::border_distance_heap;

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn two_queue_distances_equal_the_heap_version() {
        let Some((w, _)) = crate::testkit::real_world(WarMode::Historical) else { return };
        let st = &*w.st;
        let mut checked = 0;
        for owner in 0..st.n_countries as u16 {
            let land: Vec<u32> =
                (0..w.controller.len() as u32).filter(|&p| w.controller[p as usize] == owner && st.land[p as usize]).collect();
            if land.is_empty() {
                continue;
            }
            let picks = [vec![land[0]], vec![land[land.len() / 2]], land.iter().copied().step_by(7).collect::<Vec<_>>()];
            for border in picks {
                let fast = border_distance(st, &w.controller, &w.logistics.rail_connected, CountryId(owner), &border);
                let slow = border_distance_heap(st, &w.controller, &w.logistics.rail_connected, CountryId(owner), &border);
                assert_eq!(fast, slow, "owner {owner}");
                checked += 1;
            }
        }
        assert!(checked > 100, "checked {checked}");
    }
}
