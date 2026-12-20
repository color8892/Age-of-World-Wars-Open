use super::ManpowerLedger;

fn ledger<'a>(manpower: &'a mut [i64], carry: &'a mut [i64], veteran: &'a mut [i64]) -> ManpowerLedger<'a> {
    ManpowerLedger { manpower, trickle_carry: carry, veteran_manpower: veteran }
}

#[test]
fn a_recruit_draws_from_the_veteran_or_the_ordinary_reserve_only() {
    let (mut manpower, mut carry, mut veteran) = ([1_000, 50], [0, 0], [300, 0]);
    let mut l = ledger(&mut manpower, &mut carry, &mut veteran);
    assert_eq!((l.available(0, false), l.available(0, true), l.available(9, false)), (1_000, 300, 0));
    l.take(0, true, 100);
    l.take(0, false, 400);
    l.take(9, false, 7);
    assert_eq!((manpower, veteran), ([600, 50], [200, 0]));
}

#[test]
fn the_reserve_in_millionths_counts_a_negative_pool_as_empty_and_keeps_the_remainder() {
    let (mut manpower, mut carry, mut veteran) = ([12, -5], [250_000, 999_999], [0, 0]);
    let mut l = ledger(&mut manpower, &mut carry, &mut veteran);
    assert_eq!((l.micro(0), l.micro(1), l.micro(2)), (12_250_000, 999_999, 0));
    l.set_micro(1, 7_000_001);
    l.set_micro(0, 0);
    l.set_micro(5, 1);
    assert_eq!((manpower, carry), ([0, 7], [0, 1]));
}
