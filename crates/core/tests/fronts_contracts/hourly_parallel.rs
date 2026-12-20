//! Exercise enough simultaneous fronts to take the parallel path.
use aoww_core::sim::{CountryId, DivisionKind, FULL, NO_HOP, NO_SLOT, WarMode, World};
use aoww_core::testkit::{equipment::new_division, grid_data, grid_map, scenarios::land_batch, world_bytes};
use std::sync::Arc;

fn wide_front(rows: usize) -> World {
    let cols = 12;
    let data = grid_data(cols, rows, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(grid_map(cols, rows, 0)), &data, WarMode::None, 1.0);
    w.wars.declare(0, 1);
    w.day = 3;
    w.event_queue.script_military_hour = Some(72);
    w.divisions.clear();
    w.combat.in_front.fill(false);
    w.combat.front_len = rows;
    // Reversed order makes accidental province sorting observable.
    for y in 0..rows {
        let target = (1 + y * cols + cols / 2) as u32;
        let source = target - 1;
        assert_eq!(w.controller[source as usize], 0);
        assert_eq!(w.controller[target as usize], 1);
        w.combat.in_front[target as usize] = true;
        w.combat.front[rows - y - 1] = target;
        for (owner, loc, next) in [(0, source, target), (1, target, NO_HOP)] {
            let mut unit = new_division(&mut w, CountryId(owner), loc, DivisionKind::Infantry, 0);
            unit.next = next;
            unit.order = NO_HOP;
            unit.order_slot = NO_SLOT;
            unit.manual = true;
            unit.org = FULL;
            unit.strength = FULL;
            w.divisions.push(unit);
        }
    }
    w
}

#[test]
fn simultaneous_battles_preserve_credits_captures_and_hourly_state_across_pools() {
    compare_front(wide_front(145));
}

#[test]
fn concentrated_twentyfold_front_preserves_order_across_weighted_batches() {
    let mut seed = wide_front(145);
    let initial = seed.divisions.len();
    for i in 0..initial * 19 {
        let source = seed.divisions[i % 100];
        let mut unit = new_division(&mut seed, source.owner, source.loc, DivisionKind::Infantry, 0);
        unit.next = source.next;
        unit.manual = true;
        unit.org = FULL;
        unit.strength = FULL;
        seed.divisions.push(unit);
    }
    compare_front(seed);
}

#[test]
fn short_dense_front_preserves_order_with_concentrated_attackers() {
    let mut seed = wide_front(120);
    let initial = seed.divisions.len();
    for i in 0..initial * 19 {
        let source = seed.divisions[2 * (i % 12)];
        let mut unit = new_division(&mut seed, source.owner, source.loc, DivisionKind::Infantry, 0);
        unit.next = source.next;
        unit.manual = true;
        unit.org = FULL;
        unit.strength = FULL;
        seed.divisions.push(unit);
    }
    compare_front(seed);
}

#[test]
fn mixed_orders_and_automatic_targets_share_only_eligible_stack_choices() {
    let mut seed = wide_front(145);
    for i in 0..145 * 20 {
        let source = seed.divisions[(i % 145) * 2];
        let mut unit = new_division(&mut seed, source.owner, source.loc, DivisionKind::Infantry, 0);
        unit.manual = i % 4 == 0;
        unit.next = if i % 8 == 0 { source.next } else { NO_HOP };
        unit.org = if i % 11 == 0 { 0 } else { FULL };
        unit.strength = FULL;
        seed.divisions.push(unit);
    }
    compare_front(seed);
}

fn compare_front(seed: World) {
    let run = |workers| {
        let mut world = seed.clone();
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        let losses = pool.install(|| land_batch(&mut world, 0, 3));
        assert!(world.divisions.iter().any(|d| d.org < FULL || d.strength < FULL));
        (world, losses)
    };
    let (serial, losses) = run(1);
    let bytes = world_bytes(&serial);
    let (parallel, actual) = run(8);
    assert_eq!(parallel.controller, serial.controller);
    assert_eq!(parallel.combat.tactics.land_tactics, serial.combat.tactics.land_tactics);
    assert_eq!(parallel.army_command.land_reserve_front, serial.army_command.land_reserve_front);
    assert_eq!(actual.manpower, losses.manpower);
    assert_eq!(actual.carry, losses.carry);
    assert_eq!(actual.fort_siege, losses.fort_siege);
    assert!(world_bytes(&parallel) == bytes, "different world at 8 workers");
}

#[test]
fn crossing_columns_merge_shared_province_counts_in_division_order() {
    crossing_columns(1);
}

#[test]
fn twentyfold_columns_merge_shared_province_counts_in_division_order() {
    crossing_columns(20);
}

fn crossing_columns(scale: usize) {
    let mut seed = wide_front(153);
    let initial = seed.divisions.len();
    for i in initial..initial * scale {
        let source = seed.divisions[i % initial];
        let mut unit = new_division(&mut seed, source.owner, source.loc, source.kind, source.template_id);
        unit.strength = FULL;
        unit.org = FULL;
        unit.manual = true;
        seed.divisions.push(unit);
    }
    assert_eq!(seed.divisions.len(), 306 * scale);
    seed.combat.front_len = 0;
    seed.combat.in_front.fill(false);
    seed.supply.fill(FULL);
    seed.logistics.supply_ratio.fill(1000);
    Arc::make_mut(&mut Arc::make_mut(&mut seed.st).map).adj_len_m.fill(100);
    for (i, d) in seed.divisions.iter_mut().enumerate() {
        let (from, to) = if i % 3 == 0 { (2, 3) } else { (3, 2) };
        d.owner = CountryId(0);
        d.loc = from;
        d.order = to;
        d.next = to;
        d.progress_m = 99;
    }
    let run = |workers| {
        let mut w = seed.clone();
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        pool.install(|| land_batch(&mut w, 0, 1));
        assert!(w.divisions.iter().zip(&seed.divisions).filter(|(now, old)| now.loc != old.loc).count() > 256);
        (world_bytes(&w), w.combat.prov_str, w.combat.prov_def, w.combat.prov_divs)
    };
    let baseline = run(1);
    assert!(run(8) == baseline, "province totals diverged on 8 workers");
}

#[test]
fn reserve_lookup_handles_sorted_swapped_and_dead_divisions_with_reused_scratch() {
    let mut seed = wide_front(6);
    seed.divisions.sort_by_key(|d| d.id);
    let rows: Vec<_> = seed.divisions.iter().step_by(2).map(|d| (d.id, d.loc)).collect();
    seed.divisions[2].strength = 0;
    let mut scratch = vec![0; 99];
    for _ in 0..2 {
        aoww_sim_land::land_reserves::fill_land_reserve_previous_front(&seed.divisions, &rows, &mut scratch);
        let expected: Vec<_> =
            seed.divisions.iter().map(|d| rows.iter().find(|r| r.0 == d.id && d.strength > 0).map_or(u32::MAX, |r| r.1)).collect();
        assert_eq!(scratch, expected);
        let ids: Vec<_> = rows.iter().map(|r| r.0).collect();
        let mut engaged = vec![1; 99];
        aoww_sim_land::land_reserves::fill_engaged(&seed.divisions, &ids, &mut engaged);
        assert_eq!(engaged, seed.divisions.iter().map(|d| u8::from(ids.contains(&d.id))).collect::<Vec<_>>());
        seed.divisions.reverse();
    }
}

#[test]
fn reserve_membership_and_save_checks_follow_ids_after_a_swap() {
    use aoww_save::Bin;
    use aoww_sim_land::land_reserves::{reconcile_land_reserves, state_land_reserves};
    let mut original = wide_front(11);
    original.divisions.sort_by_key(|d| d.id);
    original.divisions[2].strength = 0;
    original.army_command.land_reserve_front =
        original.divisions.iter().map(|d| (d.id, if d.owner == 0 { d.next } else { d.loc })).collect();
    let mut reordered = original.clone();
    reordered.divisions.swap(2, 8);
    reordered.army_command.land_reserve_front.reverse();
    for w in [&mut original, &mut reordered] {
        let mut invalid = Bin::writer();
        state_land_reserves(w, &mut invalid);
        assert!(invalid.written().is_err());
        reconcile_land_reserves(w);
        let mut valid = Bin::writer();
        state_land_reserves(w, &mut valid);
        valid.written().unwrap();
        assert_eq!(w.army_command.land_reserve_front.len(), 20);
    }
    assert_eq!(original.army_command.land_reserve_front, reordered.army_command.land_reserve_front);
}

#[test]
fn parallel_issue_snapshot_preserves_deficits_origins_and_returning_divisions() {
    use aoww_logistics::lots::{AssignedEquipment, EquipmentDeficit};
    use aoww_sim_economy::equipment_readiness::division_equipment_held;
    use aoww_sim_economy::issued_ledger::{DailyIssues, land_issued_equipment};
    use std::collections::BTreeMap;
    let mut w = wide_front(3);
    let base = w.divisions[0];
    w.divisions = (0..4127)
        .map(|i| {
            let mut d = base;
            d.id = 100 + i;
            d.template_id = u8::MAX;
            if i % 3 == 0 {
                d.kind = DivisionKind::Armor;
            }
            d.strength -= (i % 5) as i32;
            d
        })
        .collect();
    let mut expected = Vec::new();
    let mut hours = vec![0.0; w.divisions.len()];
    let mut exposure = 0.0;
    for (i, d) in w.divisions.iter().enumerate() {
        if i % 2 == 0 {
            let mut deficit = EquipmentDeficit { division: d.id, strength: d.strength, ..Default::default() };
            deficit.missing[0] = 5;
            w.equipment.equipment_deficits.insert(d.id, deficit);
        }
        let mut held = division_equipment_held(&w, d);
        if i % 7 == 0 {
            let mut assignment = AssignedEquipment { division: d.id, strength: d.strength, ..Default::default() };
            assignment.lots.set_first_anonymous_origin(0, 3, 1);
            w.equipment.named_inventory.divisions.insert(d.id, assignment);
            held[0] -= 3;
            hours[i] = 1.0 / (1 + i) as f64;
            exposure += 3.0 * hours[i];
        }
        expected.push((d.strength, held));
    }
    for workers in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        let mut ledger = DailyIssues::default();
        let initial = pool.install(|| land_issued_equipment(&w, &mut ledger));
        assert_eq!(initial.as_ref(), &expected);
        let mut amounts = BTreeMap::new();
        ledger.record_exposure(&hours, &mut amounts);
        assert_eq!(amounts.values().copied().collect::<Vec<_>>(), vec![exposure]);
        let mut changed = w.clone();
        let mut first = changed.divisions.remove(0);
        let _ = land_issued_equipment(&changed, &mut ledger);
        first.strength /= 2;
        changed.equipment.named_inventory.divisions.remove(&first.id);
        changed.divisions.push(first);
        let reordered = land_issued_equipment(&changed, &mut ledger);
        assert_eq!(reordered.last(), initial.first());
        let mut last_hour = vec![0.0; reordered.len()];
        *last_hour.last_mut().unwrap() = 1.0;
        amounts.clear();
        ledger.record_exposure(&last_hour, &mut amounts);
        assert_eq!(amounts.values().sum::<f64>(), 3.0);
        ledger.invalidate(first.id);
        let refreshed = land_issued_equipment(&changed, &mut ledger);
        assert_eq!(refreshed.last(), Some(&(first.strength, division_equipment_held(&changed, &first))));
        amounts.clear();
        ledger.record_exposure(&last_hour, &mut amounts);
        assert_eq!(amounts.values().sum::<f64>(), 0.0);
    }
}

#[test]
fn batch_roster_matches_independent_projections_after_arrivals_and_swaps() {
    use aoww_sim_land::{batch_damage::BatchDamageCarry, batch_roster, combat, land_reserves};
    let mut seed = wide_front(270);
    seed.divisions.sort_by_key(|d| d.id);
    let n = seed.divisions.len();
    assert!(n >= 512);
    let mut carry = BatchDamageCarry::default();
    let damage: Vec<_> = (0..n).map(|i| if i % 7 == 0 { (i as i32, -1) } else { (0, 0) }).collect();
    carry.capture(&seed.divisions, &damage);
    seed.army_command.land_reserve_front = seed.divisions.iter().step_by(2).map(|d| (d.id, d.loc)).collect();
    seed.army_command.front_line = seed.divisions.iter().step_by(3).map(|d| d.id).collect();
    seed.divisions[6].strength = 0;
    seed.combat.dmg_org = vec![99; n + 1];
    seed.combat.dmg_str = vec![15; n + 1];
    let named = Default::default();
    let mut previous = vec![42; n + 2];
    let mut engaged = vec![1; n + 2];
    for pass in 0..3 {
        match pass {
            1 => {
                seed.divisions.swap_remove(7);
            }
            2 => {
                seed.combat.front_len = 0;
                seed.army_command.front_line.clear();
            }
            _ => {}
        }
        let n = seed.divisions.len();
        let mask: Vec<_> = (0..n).map(|i| i % 11 == 0).collect();
        let mut expected = seed.clone();
        let c = &mut expected.combat;
        let rows = &expected.divisions;
        combat::occupancy_with_sea(
            rows,
            &expected.countries.template_combat,
            &named,
            &mask,
            &mut c.prov_str,
            &mut c.prov_def,
            &mut c.prov_divs,
            &mut c.prov_entrench,
            &expected.st.defines,
        );
        c.div_start.resize(expected.controller.len() + 1, 0);
        c.div_fill.resize(expected.controller.len() + 1, 0);
        c.div_list.resize(n, 0);
        if c.front_len > 0 {
            combat::index_divisions_with_sea(rows, &mask, &mut c.div_start, &mut c.div_list, &mut c.div_fill);
        }
        carry.restore(rows, &mut c.dmg_carry);
        let mut front = Vec::new();
        let mut active = Vec::new();
        land_reserves::fill_land_reserve_previous_front(rows, &expected.army_command.land_reserve_front, &mut front);
        land_reserves::fill_engaged(rows, &expected.army_command.front_line, &mut active);
        for threads in [1, 8] {
            let mut w = seed.clone();
            let built = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| batch_roster::prepare(&mut w, &mask, &named, &carry, &mut previous, &mut engaged));
            assert_eq!(built, c.front_len > 0);
            assert_eq!(previous, front);
            assert_eq!(engaged, active);
            assert_eq!(w.combat.dmg_carry, c.dmg_carry);
            assert_eq!(w.combat.dmg_org, vec![0; n]);
            assert_eq!(w.combat.dmg_str, vec![0; n]);
            assert_eq!(w.combat.prov_str, c.prov_str);
            assert_eq!(w.combat.prov_def, c.prov_def);
            assert_eq!(w.combat.prov_divs, c.prov_divs);
            assert_eq!(w.combat.prov_entrench, c.prov_entrench);
            assert_eq!(w.combat.div_start, c.div_start);
            assert_eq!(w.combat.div_list, c.div_list);
            assert_eq!(w.combat.div_fill, c.div_fill);
        }
    }
}
