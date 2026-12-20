use aoww_core::sim::CountryId;
use aoww_core::sim::Wars;

mod wars_generation_tests {
    use super::Wars;

    #[test]
    fn war_generation_changes_exactly_when_the_matrix_changes_and_never_repeats() {
        let mut wars = Wars::new(4);
        let start = wars.generation();
        wars.declare(0, 0);
        wars.end(0, 1);
        wars.end_all(2);
        assert_eq!(wars.generation(), start, "no-op calls keep the generation");
        assert!(wars.record_isolated_defender(super::CountryId(1), super::CountryId(0)) || !wars.at_war(0, 1));
        assert_eq!(wars.generation(), start, "observations are not part of the matrix");
        wars.declare(0, 1);
        let declared = wars.generation();
        assert!(wars.at_war(1, 0));
        assert_ne!(declared, start);
        wars.declare(0, 1);
        assert_eq!(wars.generation(), declared, "a redundant declaration is not a change");
        // A copy shares the generation until either side changes; then both differ.
        let mut copy = wars.clone();
        assert_eq!(copy.generation(), declared);
        copy.declare(2, 3);
        wars.declare(2, 3);
        assert_ne!(copy.generation(), wars.generation(), "diverging copies never share a new generation");
        assert_ne!(copy.generation(), declared);
        let before_end = wars.generation();
        wars.end_all(2);
        assert_ne!(wars.generation(), before_end);
    }

    #[test]
    fn a_loaded_war_matrix_gets_a_new_generation() {
        let (w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::Historical);
        let path = aoww_core::testkit::TempSave::new("wars-generation");
        aoww_core::sim::save_state::save_to(&w, &path).expect("complete save");
        let mut loaded = w.clone();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("complete reader");
        assert_ne!(loaded.wars.generation(), w.wars.generation(), "loaded content must not reuse the old generation");
    }
}

mod isolated_defender_tests {
    use super::{CountryId, Wars};

    #[test]
    fn isolated_defender_observation_requires_unique_war_and_real_mutations_invalidate() {
        let mut wars = Wars::new(5);
        assert!(!wars.record_isolated_defender(CountryId(1), CountryId(0)));
        assert!(!wars.record_isolated_defender(CountryId(u16::MAX), CountryId(0)));
        assert!(!wars.record_isolated_defender(CountryId(0), CountryId(0)));

        wars.declare(0, 1);
        assert!(wars.record_isolated_defender(CountryId(1), CountryId(0)));
        assert!(wars.record_isolated_defender(CountryId(1), CountryId(0)), "duplicate evidence is idempotent");
        assert!(wars.knows_isolated_defender(CountryId(1), CountryId(0)));
        assert!(!wars.knows_isolated_defender(CountryId(0), CountryId(1)));
        assert_eq!(wars.isolated_defenders(), &[(1, 0)]);

        wars.declare(0, 1);
        assert!(wars.knows_isolated_defender(CountryId(1), CountryId(0)), "a redundant declaration is not a mutation");
        wars.declare(0, 2);
        assert!(!wars.knows_isolated_defender(CountryId(1), CountryId(0)), "a new adjacent war changes the evidence boundary");
        assert!(!wars.record_isolated_defender(CountryId(1), CountryId(0)), "neither endpoint is isolated now");

        wars.declare(3, 4);
        assert!(wars.record_isolated_defender(CountryId(4), CountryId(3)));
        wars.end(1, 2); // no such relation: preserve unrelated evidence
        assert!(wars.knows_isolated_defender(CountryId(4), CountryId(3)));
        wars.end(3, 4);
        assert!(!wars.knows_isolated_defender(CountryId(4), CountryId(3)));
    }

    #[test]
    fn isolated_defender_pair_cleanup_and_end_all_are_directional_and_touch_scoped() {
        let mut wars = Wars::new(6);
        wars.declare(0, 1);
        wars.declare(2, 3);
        assert!(wars.record_isolated_defender(CountryId(0), CountryId(1)));
        assert!(wars.record_isolated_defender(CountryId(1), CountryId(0)));
        assert!(wars.record_isolated_defender(CountryId(3), CountryId(2)));
        wars.clear_isolated_defender_pair(1, 0);
        assert!(!wars.knows_isolated_defender(CountryId(0), CountryId(1)));
        assert!(!wars.knows_isolated_defender(CountryId(1), CountryId(0)));
        assert!(wars.knows_isolated_defender(CountryId(3), CountryId(2)));

        wars.end_all(2);
        assert!(!wars.knows_isolated_defender(CountryId(3), CountryId(2)));
        assert!(wars.isolated_defenders().is_empty());

        wars.declare(4, 5);
        assert!(wars.record_isolated_defender(CountryId(5), CountryId(4)));
        wars.forget_isolated_defenders();
        assert!(wars.isolated_defenders().is_empty());
    }
}
