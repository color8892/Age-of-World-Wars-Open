use aoww_core::occupation_runtime::{
    ActivePair, CoreOccupationGroup, CountryPair, OccupationRuntime, StateOccupationRuntime, StateThresholdContext,
};
use aoww_core::occupation_thresholds::{ActiveThreshold, ActiveThresholds};
use aoww_core::save::{Bin, Header, Saveable};
use aoww_core::sim::NONE;

fn encode(mut runtime: OccupationRuntime) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    runtime.state(&mut b);
    b.written().map_err(String::from)
}

fn decode(bytes: &[u8]) -> Result<OccupationRuntime, String> {
    let mut b = Bin::reader(bytes.to_vec());
    b.header(&mut Header::default());
    let mut runtime = OccupationRuntime::default();
    runtime.state(&mut b);
    b.done()?;
    Ok(runtime)
}

fn pair(occupier: u16, occupied: u16) -> CountryPair {
    CountryPair { occupier, occupied }
}
fn group(countries: CountryPair, members: Vec<u32>) -> CoreOccupationGroup {
    CoreOccupationGroup { countries, members, active: None }
}
fn active() -> ActivePair {
    ActivePair {
        resistance: ActiveThresholds::from_entries(vec![ActiveThreshold { id: "resistance_25".into(), threshold_raw: 2_500_000 }]).unwrap(),
        compliance: ActiveThresholds::default(),
    }
}

#[test]
fn occupation_runtime_unknown_and_known_empty_are_distinct_component_states() {
    let unknown = OccupationRuntime::unresolved(1);
    let mut known = unknown.clone();
    known.states[0] = StateOccupationRuntime {
        core_order: Some(vec![]),
        selected: Some(NONE),
        eligibility: Some(false),
        thresholds: Some(StateThresholdContext::default()),
    };
    known.groups = Some(vec![]);
    unknown.validate(1, 0, Some(&[vec![]])).unwrap();
    known.validate(1, 0, Some(&[vec![]])).unwrap();
    assert_ne!(encode(unknown.clone()).unwrap(), encode(known.clone()).unwrap());
    for value in [unknown, known] {
        assert_eq!(decode(&encode(value.clone()).unwrap()).unwrap(), value);
    }
    assert!(OccupationRuntime::default().validate(1, 0, None).is_err());
}

#[test]
fn occupation_runtime_retains_core_and_member_order_without_guessing_cache() {
    let mut runtime = OccupationRuntime::unresolved(3);
    runtime.states[0].core_order = Some(vec![2, 0, 1]);
    runtime.states[0].selected = Some(NONE);
    runtime.states[0].eligibility = Some(true);
    runtime.states[1].selected = Some(1);
    runtime.states[1].eligibility = Some(false);
    runtime.groups = Some(vec![group(pair(0, 0), vec![2, 0]), group(pair(0, 1), vec![1])]);
    runtime.validate(3, 3, Some(&[vec![0, 1, 2], vec![], vec![]])).unwrap();
    let bytes = encode(runtime.clone()).unwrap();
    let restored = decode(&bytes).unwrap();
    assert_eq!(restored, runtime);
    assert_eq!(encode(restored).unwrap(), bytes);
}

#[test]
fn occupation_runtime_validator_checks_dimensions_ids_and_core_provenance() {
    let mut runtime = OccupationRuntime::unresolved(1);
    assert!(runtime.validate(2, 3, None).is_err());
    assert!(runtime.validate(1, NONE as usize + 1, None).is_err());
    assert!(runtime.validate(1, 3, Some(&[])).is_err());
    assert!(runtime.validate(1, 3, Some(&[vec![1, 0]])).is_err());
    assert!(runtime.validate(1, 3, Some(&[vec![1, 1]])).is_err());
    runtime.validate(1, 3, Some(&[vec![0, 1]])).unwrap(); // Unknown order stays unknown.
    for order in [vec![NONE], vec![1, 1], vec![3], vec![0]] {
        runtime.states[0].core_order = Some(order);
        assert!(runtime.validate(1, 3, Some(&[vec![0, 1]])).is_err());
    }
    runtime.states[0].core_order = Some(vec![1, 0]);
    runtime.states[0].selected = Some(NONE);
    runtime.validate(1, 3, Some(&[vec![0, 1]])).unwrap();
    runtime.states[0].selected = Some(3);
    assert!(runtime.validate(1, 3, None).is_err());
    runtime.states[0].selected = None;
    for countries in [pair(NONE, 0), pair(0, NONE), pair(0, 3)] {
        runtime.states[0].thresholds = Some(StateThresholdContext { countries: Some(countries), active: ActivePair::default() });
        assert!(runtime.validate(1, 3, None).is_err());
    }
}

#[test]
fn occupation_runtime_validator_rejects_unordered_groups_and_repeated_members() {
    let mut runtime = OccupationRuntime::unresolved(3);
    for groups in [
        vec![group(pair(1, 0), vec![0]), group(pair(0, 1), vec![1])],
        vec![group(pair(0, 1), vec![0]), group(pair(0, 1), vec![1])],
        vec![group(pair(0, 1), vec![0, 0])],
        vec![group(pair(0, 1), vec![0]), group(pair(0, 2), vec![0])],
        vec![group(pair(0, 1), vec![3])],
    ] {
        runtime.groups = Some(groups);
        assert!(runtime.validate(3, 3, None).is_err());
        assert!(encode(runtime.clone()).is_err());
    }
}

#[test]
fn occupation_runtime_active_contexts_preserve_unknown_and_known_membership() {
    let mut runtime = OccupationRuntime::unresolved(1);
    runtime.groups = Some(vec![group(pair(0, 1), vec![0])]);
    let unknown = encode(runtime.clone()).unwrap();
    runtime.groups.as_mut().unwrap()[0].active = Some(ActivePair::default());
    assert_ne!(encode(runtime.clone()).unwrap(), unknown);
    runtime.states[0].thresholds = Some(StateThresholdContext { countries: None, active: active() });
    assert!(runtime.validate_intrinsic().is_err());
    runtime.states[0].thresholds.as_mut().unwrap().countries = Some(pair(0, 1));
    runtime.groups.as_mut().unwrap()[0].active = Some(active());
    runtime.validate(1, 2, None).unwrap();
    assert_eq!(decode(&encode(runtime.clone()).unwrap()).unwrap(), runtime);
}

#[test]
fn occupation_runtime_codec_rejects_intrinsic_corruption_and_truncation() {
    let mut malformed = OccupationRuntime::unresolved(2);
    malformed.groups = Some(vec![group(pair(0, 1), vec![0]), group(pair(0, 2), vec![0])]);
    // Bypass the book's writing validator to exercise its reading validator.
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    malformed.states.state(&mut b);
    malformed.groups.state(&mut b);
    assert!(decode(&b.written().unwrap()).is_err());
    let bytes = encode(OccupationRuntime::unresolved(1)).unwrap();
    assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    let mut trailing = bytes;
    trailing.push(0);
    assert!(decode(&trailing).is_err());
}

#[test]
fn occupation_runtime_codec_does_not_substitute_for_world_country_validation() {
    let mut runtime = OccupationRuntime::unresolved(1);
    runtime.states[0].selected = Some(100);
    runtime.states[0].core_order = Some(vec![100]);
    runtime.groups = Some(vec![group(pair(100, 101), vec![0])]);
    let restored = decode(&encode(runtime).unwrap()).unwrap();
    restored.validate_intrinsic().unwrap();
    assert!(restored.validate(1, 2, None).is_err());
    restored.validate(1, 102, None).unwrap();
}
