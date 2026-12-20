use super::*;

#[test]
fn mio_bonus_and_research_work_helpers() {
    let work = MioResearchWork {
        total: 100 * RESEARCH_WORK_SCALE,
        completed: 50 * RESEARCH_WORK_SCALE,
        daily: RESEARCH_WORK_SCALE as u32,
        ..Default::default()
    };
    assert_eq!(work.project(), (0, 50, 100));

    let mut eq = MioEquipmentBonus::default();
    eq.add("soft_attack", 0.15);
    assert_eq!(eq.soft_attack, 0.15);

    let mut prod = MioProduction::default();
    prod.add("production_cost_factor", -0.1);
    assert_eq!(prod.cost, -0.1);
}

#[test]
fn mio_reference_number_is_exact_and_distinct() {
    let base = -((1u64 << 40) as f64);
    assert_eq!(mio_reference_number(0, 0), base);
    assert_eq!(mio_reference_number(2, 5), base - 2.0 * 65536.0 - 5.0);
    assert_ne!(mio_reference_number(1, 0), mio_reference_number(0, 1));
    assert_ne!(mio_reference_number(u16::MAX, u16::MAX), mio_reference_number(u16::MAX, u16::MAX - 1));
}

#[test]
fn mio_size_up_cost_handles_scaling_and_clamping() {
    // size = 0 with base 100.0, factor 50.0, pow 1.0, mod 0.0 -> 10_000 hundredths
    assert_eq!(mio_size_up_cost(0, 100.0, 50.0, 1.0, 0.0), 10_000);
    // size = 4 with base 100.0, factor 25.0, pow 2.0, mod +0.2 -> (100 + 25*16) * 1.2 * 100 = 60_000
    assert_eq!(mio_size_up_cost(4, 100.0, 25.0, 2.0, 0.2), 60_000);
    // Negative requirement modifier clamps factor at 0 and cost at minimum 1
    assert_eq!(mio_size_up_cost(3, 100.0, 50.0, 1.0, -1.5), 1);
}
