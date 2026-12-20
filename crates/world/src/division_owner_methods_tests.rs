use super::*;

fn division(id: u32, owner: u16) -> Division {
    Division { id, owner: CountryId(owner), strength: 100, ..Default::default() }
}

#[test]
fn a_taken_division_leaves_the_rest_in_order_and_comes_back_last() {
    let mut list = vec![division(1, 0), division(2, 0), division(3, 1)];
    let taken = list.take_division(2).map(|d| d.id);
    assert_eq!(taken, Some(2));
    assert!(list.take_division(9).is_none());
    list.add_division(division(2, 0));
    assert_eq!(list.iter().map(|d| d.id).collect::<Vec<_>>(), vec![1, 3, 2]);
}

#[test]
fn restored_orders_need_the_owner_and_clear_the_march() {
    let mut list = vec![Division { next: 5, progress_m: 40, order_slot: 2, ..division(1, 0) }];
    assert!(!list.restore_orders_of(1, CountryId(1), true, 7, CountryId(2)));
    assert!(list.restore_orders_of(1, CountryId(0), true, 7, CountryId(2)));
    let d = list[0];
    assert!(d.manual);
    assert_eq!((d.order, d.front, d.next, d.progress_m, d.order_slot), (7, CountryId(2), NO_HOP, 0, NO_SLOT));
}

#[test]
fn manual_orders_take_divisions_off_the_front() {
    let front = Division { front: CountryId(4), order_slot: 3, ..division(1, 0) };
    let mut list = vec![front, Division { id: 2, ..front }, Division { id: 3, ..front }];
    assert_eq!(list.set_manual_order_where(|d| d.id != 2, true, 9), vec![1, 3]);
    assert_eq!(list.set_manual_order_of_first(|d| d.id >= 2, false, NO_HOP), Some(2));
    assert!(list.set_manual_order_at(2, false, 4));
    assert!(!list.set_manual_order_at(3, false, 4));
    let orders: Vec<_> = list.iter().map(|d| (d.manual, d.order, d.front, d.order_slot)).collect();
    assert_eq!(
        orders,
        vec![(true, 9, CountryId::NONE, NO_SLOT), (false, NO_HOP, CountryId::NONE, NO_SLOT), (false, 4, CountryId::NONE, NO_SLOT)]
    );
}

#[test]
fn refits_wipe_outs_and_directives_change_only_the_chosen() {
    let mut list = vec![division(1, 0), division(2, 1)];
    list.retemplate_where(|d| d.owner == 1, 3, DivisionKind::default());
    assert!(list.set_strength_and_exp_of(1, 60, 500));
    assert!(!list.set_strength_and_exp_of(7, 60, 500));
    list.set_directives_where(|d| (d.id == 1).then_some(TacticalDirective::LastStand), 30);
    list.wipe_out_divisions_of(1);
    assert_eq!((list[0].strength, list[0].exp, list[0].template_id), (60, 500, 0));
    assert_eq!((list[1].strength, list[1].template_id), (0, 3));
    assert!(list[0].directive == TacticalDirective::LastStand && list[0].directive_until_day == 30);
    assert!(list[1].directive == TacticalDirective::None);
}
