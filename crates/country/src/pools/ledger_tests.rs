use super::*;

fn pools(n: usize) -> PoolState {
    PoolState {
        fighters: vec![0; n],
        cas: vec![0; n],
        bombers: vec![0; n],
        transports: vec![0; n],
        scouts: vec![0; n],
        ships: vec![0; n],
        submarines: vec![0; n],
        convoys: vec![0; n],
        manpower: vec![0; n],
        conscription_law: vec![ConscriptionLaw::default(); n],
        fuel: vec![0; n],
        max_fuel: vec![0; n],
    }
}

#[test]
fn each_asset_names_its_own_counter() {
    let all =
        [Asset::Fighters, Asset::Cas, Asset::Bombers, Asset::Transports, Asset::Scouts, Asset::Ships, Asset::Submarines, Asset::Convoys];
    let mut p = pools(1);
    for (i, &a) in all.iter().enumerate() {
        p.credit(a, 0, i32::try_from(i + 1).unwrap_or(0));
    }
    let seen = [p.fighters[0], p.cas[0], p.bombers[0], p.transports[0], p.scouts[0], p.ships[0], p.submarines[0], p.convoys[0]];
    assert_eq!(seen, [1, 2, 3, 4, 5, 6, 7, 8]);
    let order: Vec<i32> = p.air_columns_mut().iter().map(|col| col[0]).collect();
    assert_eq!(order, vec![1, 2, 3, 5, 4], "fighters, CAS, bombers, scouts, transports");
}

#[test]
fn moves_follow_the_written_arithmetic_and_skip_missing_countries() {
    let mut p = pools(2);
    p.credit(Asset::Ships, 1, 5);
    p.debit(Asset::Ships, 1, 7);
    assert_eq!(p.ships, vec![0, -2], "a plain debit may go negative");
    p.debit_floored(Asset::Ships, 1, 1);
    assert_eq!(p.ships, vec![0, 0]);
    p.credit(Asset::Ships, 9, 1);
    p.credit_manpower(0, 10);
    p.debit_manpower(0, 3);
    p.credit_fuel(1, 4);
    p.debit_fuel(1, 6);
    p.debit_fuel(9, 1);
    assert_eq!((p.manpower.clone(), p.fuel.clone()), (vec![7, 0], vec![0, -2]));
    p.restore_manpower(vec![1, 2]);
    assert_eq!(p.manpower, vec![1, 2]);
}
