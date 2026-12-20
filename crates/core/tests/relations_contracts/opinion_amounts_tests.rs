use aoww_core::country_ai::Ideology;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::market::seller_accepts;
use aoww_core::testkit::steps::ai_accepts_attache;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::make_dynamic_country;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::opinion_amounts::OpinionAmount;
use aoww_sim_politics::opinion_amounts::script_opinion_modifier_raw;
use aoww_sim_politics::opinion_amounts::tick_opinion_decay;
use aoww_sim_politics::opinion_modifiers::checked_script_opinion_milli;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_opinion_milli;
use aoww_sim_politics::opinion_modifiers::script_opinion_modifier_milli;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const POSITIVE: &str = "fascists_in_government";
const OTHER: &str = "communists_in_government";

use aoww_core::testkit::script;
fn configure(w: &mut World) {
    let st = Arc::make_mut(&mut w.st);
    st.opinion_data = Arc::new(
        [
            ("different_party_types".into(), Some(-10)),
            (POSITIVE.into(), Some(15)),
            (OTHER.into(), Some(15)),
            ("negative".into(), Some(-15)),
            ("fraction_a".into(), Some(1)),
            ("fraction_b".into(), Some(1)),
        ]
        .into_iter()
        .collect(),
    );
    st.opinion_duration = Arc::new(Default::default());
    st.opinion_extra = Arc::new(
        [POSITIVE, OTHER, "negative", "fraction_a", "fraction_b"]
            .into_iter()
            .map(|id| (id.into(), aoww_core::opinions::OpinionExtra { min_trust: Some(-100), max_trust: Some(100), ..Default::default() }))
            .collect(),
    );
    w.politics.ideology.fill(Ideology::Neutrality);
    w.politics.ideology[1] = Ideology::Democratic;
    w.people.leader_roster.iter_mut().for_each(Vec::clear);
    w.session.human_country = None;
}
fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    configure(&mut w);
    w
}
fn effect(w: &mut World, verb: &str, from: u16, target: &str, id: &str) {
    aoww_core::script::effect_dispatch::run_effects(w, &script(&format!("{verb} = {{ target = {target} modifier = {id} }}")), from);
}
fn full(w: &World) -> Result<Vec<u8>, String> {
    let mut world = w.clone();
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(&world));
    aoww_core::testkit::steps::state_all(&mut world, &mut b);
    b.written().map_err(String::from)
}
fn section(mut rows: Vec<OpinionAmount>) -> Vec<u8> {
    let mut b = Bin::writer();
    b.vec(&mut rows);
    b.written().unwrap()
}
struct Temporary(std::path::PathBuf);
impl Temporary {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
            "aoww-opinion-amount-{label}-{}-{}.aoww",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn opinion_amounts_both_participation_templates_accumulate_and_clamp_in_raw_units() {
    for id in [POSITIVE, OTHER] {
        let mut w = fixture();
        for expected in [15, 30, 45, 60, 75, 90, 100, 100] {
            effect(&mut w, "add_opinion_modifier", 0, "POL", id);
            assert_eq!(script_opinion_modifier_raw(&w, 0, 1, id), Some(expected * 100_000));
            assert_eq!(script_opinion_modifier_milli(&w, 0, 1, id), Some(expected * 1_000));
            assert_eq!(w.diplomacy.opinions.modifiers.iter().filter(|(a, b, key)| *a == 0 && *b == 1 && key == id).count(), 1);
            assert_eq!(
                w.diplomacy.opinions.amounts.len(),
                usize::from(expected != 15),
                "baseline amount is represented by membership alone"
            );
        }
    }
    let mut w = fixture();
    for expected in [-15, -30, -45, -60, -75, -90, -100, -100] {
        effect(&mut w, "add_opinion_modifier", 0, "POL", "negative");
        assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "negative"), Some(expected * 100_000));
    }
}

#[test]
fn opinion_amounts_static_and_scripted_same_template_add_independently_and_remove_restores_static() {
    let mut w = fixture();
    w.politics.ideology.fill(Ideology::Neutrality);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).opinion_data).insert("similar_ruling_party".into(), Some(10));
    assert!(w.people.leader_roster.iter().all(Vec::is_empty));
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(10_000));
    assert_eq!(diplomatic_opinion_milli(&w, 1, 0), Some(10_000));
    effect(&mut w, "add_opinion_modifier", 0, "POL", "similar_ruling_party");
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "similar_ruling_party"), Some(1_000_000));
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(20_000));
    assert_eq!(diplomatic_opinion_milli(&w, 1, 0), Some(10_000), "the scripted instance is directional");
    effect(&mut w, "remove_opinion_modifier", 0, "POL", "similar_ruling_party");
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "similar_ruling_party"), None);
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(10_000));
    assert_eq!(diplomatic_opinion_milli(&w, 1, 0), Some(10_000));
}

#[test]
fn opinion_amounts_direction_removal_and_dynamic_slot_reuse_drop_only_matching_receipts() {
    let mut w = fixture();
    for _ in 0..2 {
        effect(&mut w, "add_opinion_modifier", 0, "POL", POSITIVE);
        effect(&mut w, "add_opinion_modifier", 1, "GER", POSITIVE);
    }
    effect(&mut w, "remove_opinion_modifier", 0, "POL", POSITIVE);
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, POSITIVE), None);
    assert_eq!(script_opinion_modifier_raw(&w, 1, 0, POSITIVE), Some(3_000_000));
    assert!(w.diplomacy.opinions.amounts.iter().all(|row| row.from == 1 && row.to == 0));
    effect(&mut w, "remove_opinion_modifier", 1, "GER", POSITIVE);
    assert!(w.diplomacy.opinions.amounts.is_empty());

    let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "D01"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    configure(&mut w);
    make_dynamic_country(&mut w, 2, 0, None);
    for _ in 0..2 {
        effect(&mut w, "add_opinion_modifier", 0, "D01", POSITIVE);
        effect(&mut w, "add_opinion_modifier", 2, "POL", OTHER);
        effect(&mut w, "add_opinion_modifier", 0, "POL", POSITIVE);
    }
    assert!(w.diplomacy.opinions.amounts.iter().any(|row| row.from == 2 || row.to == 2));
    make_dynamic_country(&mut w, 2, 1, None);
    assert!(w.diplomacy.opinions.amounts.iter().all(|row| row.from != 2 && row.to != 2));
    assert!(w.diplomacy.opinions.modifiers.iter().all(|(a, b, _)| *a != 2 && *b != 2));
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, POSITIVE), Some(3_000_000));
    assert!(full(&w).is_ok(), "slot reuse leaves no orphan amount");
}

#[test]
fn opinion_amounts_quantize_each_instance_toward_zero_before_diplomatic_sum() {
    for raw in [59_999, -59_999] {
        let mut w = fixture();
        for id in ["fraction_a", "fraction_b"] {
            effect(&mut w, "add_opinion_modifier", 0, "POL", id);
        }
        w.diplomacy.opinions.amounts =
            ["fraction_a", "fraction_b"].into_iter().map(|id| OpinionAmount { from: 0, to: 1, id: id.into(), raw }).collect();
        assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "fraction_a"), Some(raw));
        assert_eq!(script_opinion_milli(&w, 0, 1, false), (raw / 100) * 2, "public milli adapter remains distinct");
        assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(-10_000), "two fractional instances each truncate to zero whole points");
        assert!(full(&w).is_ok());
    }
}

#[test]
fn opinion_amounts_pending_license_answer_survives_full_current_save_exactly_once() {
    let mut w = fixture();
    assert_eq!(ai_license_acceptance(&w, CountryId(0), CountryId(1), None), -4.0);
    for _ in 0..2 {
        effect(&mut w, "add_opinion_modifier", 0, "POL", POSITIVE);
    }
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(20_000));
    assert_eq!(ai_license_acceptance(&w, CountryId(0), CountryId(1), None), 8.0);
    let request =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(0))
            .unwrap();
    let file = Temporary::new("pending");
    aoww_core::sim::save_state::save_to(&w, &file.0).unwrap();
    let saved_bytes = aoww_core::save::read(&file.0).unwrap();
    assert_eq!(u32::from_le_bytes(saved_bytes[5..9].try_into().unwrap()), aoww_core::save::version());
    let mut read = Bin::reader(saved_bytes);
    read.header(&mut Header::default());
    assert!(!read.is_err(), "the current complete header is accepted");
    let before = full(&w).unwrap();
    let mut loaded = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &file.0).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(full(&loaded).unwrap(), before);
    assert_eq!(script_opinion_modifier_raw(&loaded, 0, 1, POSITIVE), Some(3_000_000));
    for current in [&mut w, &mut loaded] {
        current.day += 1;
        tick_license_replies(current);
        assert!(current.commerce.equipment_market.production_licensing.requests.iter().all(|row| row.id != request));
        assert!(aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(1),
            aoww_types::CountryId(0)
        ));
        assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
            current,
            aoww_types::CountryId(0),
            aoww_types::CountryId(1)
        ));
        let once = full(current).unwrap();
        tick_license_replies(current);
        assert_eq!(full(current).unwrap(), once);
    }
    assert_eq!(full(&w).unwrap(), full(&loaded).unwrap());
}

#[test]
fn opinion_amounts_corrupt_current_rows_are_refused_atomically_by_full_load() {
    let mut source = fixture();
    for _ in 0..2 {
        effect(&mut source, "add_opinion_modifier", 0, "POL", POSITIVE);
        effect(&mut source, "add_opinion_modifier", 0, "POL", OTHER);
    }
    let valid = full(&source).unwrap();
    let fragment = section(source.diplomacy.opinions.amounts.clone());
    let positions: Vec<_> =
        valid.windows(fragment.len()).enumerate().filter_map(|(at, bytes)| (bytes == fragment.as_slice()).then_some(at)).collect();
    assert_eq!(positions.len(), 1, "identify actual serialized amount section");
    let at = positions[0];
    let file = Temporary::new("corrupt");
    aoww_core::save::write(&file.0, valid.clone()).unwrap();
    let mut control = fixture();
    aoww_core::sim::save_state::load_from(&mut control, &file.0).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&control), aoww_core::sim::world_day::checksum(&source));
    let row = |from, to, id: &str, raw| OpinionAmount { from, to, id: id.into(), raw };
    let cases = [
        vec![row(u16::MAX, 1, POSITIVE, 3_000_000)],
        vec![row(0, 0, POSITIVE, 3_000_000)],
        vec![row(0, 1, "missing_template", 3_000_000)],
        vec![row(1, 0, POSITIVE, 3_000_000)], // no corresponding membership
        vec![row(0, 1, POSITIVE, 1_500_000)], // redundant baseline is noncanonical
        vec![row(0, 1, POSITIVE, 10_000_001)],
        vec![row(0, 1, POSITIVE, 3_000_000), row(0, 1, POSITIVE, 4_000_000)],
        vec![row(0, 1, POSITIVE, 3_000_000), row(0, 1, OTHER, 3_000_000)], // descending id
    ];
    let mut destination = fixture();
    effect(&mut destination, "add_opinion_modifier", 1, "GER", "negative");
    let before = full(&destination).unwrap();
    let hash = aoww_core::sim::world_day::checksum(&destination);
    for (case, rows) in cases.into_iter().enumerate() {
        let replacement = section(rows);
        let mut corrupted = valid.clone();
        drop(corrupted.splice(at..at + fragment.len(), replacement));
        aoww_core::save::write(&file.0, corrupted).unwrap();
        assert!(aoww_core::sim::save_state::load_from(&mut destination, &file.0).is_err(), "case {case}");
        assert_eq!(aoww_core::sim::world_day::checksum(&destination), hash, "case {case} leaves checksum unchanged");
        assert_eq!(full(&destination).unwrap(), before, "case {case} preserves complete valid destination");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn original_opinion_amounts_loader_clamps_cheat_before_live_add_and_separates_final_opinion_cap() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let (values, timers, extras) = aoww_core::opinions::load_with_trust_bounds(&dir.join("common/opinion_modifiers"), -100, 100);
    assert_eq!(values["cheat_opinion_modifier_good"], Some(100));
    let mut w = fixture();
    let st = Arc::make_mut(&mut w.st);
    st.opinion_data = Arc::new(values);
    st.opinion_duration = Arc::new(timers);
    st.opinion_extra = Arc::new(extras);
    effect(&mut w, "add_opinion_modifier", 0, "POL", "cheat_opinion_modifier_good");
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "cheat_opinion_modifier_good"), Some(10_000_000));
    assert_eq!(
        diplomatic_opinion_milli(&w, 0, 1),
        Some(90_000),
        "trust clamps template200 to100, then different-party -10 remains visible"
    );
    effect(&mut w, "add_opinion_modifier", 0, "POL", "cheat_opinion_modifier_good");
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "cheat_opinion_modifier_good"), Some(10_000_000));
    assert!(w.diplomacy.opinions.amounts.is_empty(), "clamped baseline requires no sparse override");
    effect(&mut w, "remove_opinion_modifier", 0, "POL", "cheat_opinion_modifier_good");
    for _ in 0..2 {
        effect(&mut w, "add_opinion_modifier", 0, "POL", POSITIVE);
    }
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, POSITIVE), Some(3_000_000));
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), Some(20_000));
}

fn install_decay(w: &mut World, id: &str, value: i32, decay: i64, lo: i32, hi: i32) {
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.opinion_data).insert(id.into(), Some(value));
    Arc::make_mut(&mut st.opinion_extra).insert(
        id.into(),
        aoww_core::opinions::OpinionExtra {
            decay_raw: Some(decay),
            decay_milli: u32::try_from(decay / 100).unwrap_or(0),
            min_trust: Some(lo),
            max_trust: Some(hi),
            ..Default::default()
        },
    );
}
fn calendar_section(w: &World, cursor: Option<u32>) -> Vec<u8> {
    let mut b = Bin::writer();
    b.vec(&mut w.diplomacy.opinions.amounts.clone());
    b.item(&mut cursor.clone());
    b.written().unwrap()
}

#[test]
fn opinion_amounts_calendar_decay_uses_month_boundaries_not_elapsed_thirty_days() {
    let mut w = fixture();
    install_decay(&mut w, "calendar", 15, 12_345, -100, 100);
    w.day = 29;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 1, 30));
    effect(&mut w, "add_opinion_modifier", 0, "POL", "calendar");
    w.day = 30;
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_500_000));
    assert_eq!(w.diplomacy.opinions.decay_day, None);
    w.day = 31;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 2, 1));
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_500_000), "query has no elapsed-time projection");
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_487_655), "only two days since add, but a new month");
    assert_eq!(w.diplomacy.opinions.decay_day, Some(31));
    w.day = 58;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 2, 28));
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_487_655));
    w.day = 59;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 3, 1));
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_475_310));
    // Direct clock jumps do not replay unobserved monthly service calls.
    w.day = 364;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 12, 31));
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_475_310));
    w.day = 365;
    assert_eq!(aoww_core::sim::world_day::date(&w), (1937, 1, 1));
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_462_965));
}

#[test]
fn opinion_amounts_signed_calendar_decay_crosses_zero_then_clamps_and_negative_decay_moves_away() {
    let mut w = fixture();
    for (id, value, decay, lo, hi) in [
        ("positive_cross", 1, 123_450, -100, 100),
        ("negative_cross", -1, 123_450, -100, 100),
        ("away_positive", 1, -234_567, -2, 2),
        ("away_negative", -1, -234_567, -2, 2),
        ("zero_stays", 0, -234_567, -2, 2),
        ("clamp_after_zero", 1, 200_000, 1, 2),
    ] {
        install_decay(&mut w, id, value, decay, lo, hi);
        effect(&mut w, "add_opinion_modifier", 0, "POL", id);
    }
    tick_opinion_decay(&mut w).unwrap();
    assert_eq!(w.diplomacy.opinions.decay_day, None, "initial January1 day0 is not a normal month transition");
    w.day = 31;
    tick_opinion_decay(&mut w).unwrap();
    for (id, expected) in [
        ("positive_cross", 0),
        ("negative_cross", 0),
        ("away_positive", 200_000),
        ("away_negative", -200_000),
        ("zero_stays", 0),
        ("clamp_after_zero", 100_000),
    ] {
        assert_eq!(script_opinion_modifier_raw(&w, 0, 1, id), Some(expected), "{id}");
    }
    assert!(full(&w).is_ok());
}

#[test]
fn opinion_amounts_invalid_calendar_cursors_refuse_save_and_corrupt_full_load_atomically() {
    let mut source = fixture();
    install_decay(&mut source, "calendar", 15, 12_345, -100, 100);
    effect(&mut source, "add_opinion_modifier", 0, "POL", "calendar");
    source.day = 31;
    tick_opinion_decay(&mut source).unwrap();
    let valid = full(&source).unwrap();
    let fragment = calendar_section(&source, source.diplomacy.opinions.decay_day);
    let positions: Vec<_> =
        valid.windows(fragment.len()).enumerate().filter_map(|(at, bytes)| (bytes == fragment.as_slice()).then_some(at)).collect();
    assert_eq!(positions.len(), 1);
    let at = positions[0];
    let file = Temporary::new("cursor-corrupt");
    aoww_core::save::write(&file.0, valid.clone()).unwrap();
    let mut destination = source.clone();
    aoww_core::sim::save_state::load_from(&mut destination, &file.0).unwrap();
    let before = full(&destination).unwrap();
    let hash = aoww_core::sim::world_day::checksum(&destination);
    for cursor in [0, 30, 59] {
        let mut broken = source.clone();
        broken.diplomacy.opinions.decay_day = Some(cursor);
        assert!(full(&broken).is_err(), "writer rejects cursor {cursor}");
        let mut corrupted = valid.clone();
        drop(corrupted.splice(at..at + fragment.len(), calendar_section(&source, Some(cursor))));
        aoww_core::save::write(&file.0, corrupted).unwrap();
        assert!(aoww_core::sim::save_state::load_from(&mut destination, &file.0).is_err(), "reader rejects cursor {cursor}");
        assert_eq!(aoww_core::sim::world_day::checksum(&destination), hash);
        assert_eq!(full(&destination).unwrap(), before);
    }
    for tag in [2, 255] {
        let mut corrupted = valid.clone();
        corrupted[at + fragment.len() - 5] = tag;
        aoww_core::save::write(&file.0, corrupted).unwrap();
        assert!(aoww_core::sim::save_state::load_from(&mut destination, &file.0).is_err(), "noncanonical cursor tag {tag}");
        assert_eq!(aoww_core::sim::world_day::checksum(&destination), hash);
        assert_eq!(full(&destination).unwrap(), before);
    }
}

#[test]
fn opinion_amounts_step_day_runs_month_transition_hook_after_day_increment() {
    let mut w = fixture();
    install_decay(&mut w, "calendar", 15, 12_345, -100, 100);
    w.day = 30;
    effect(&mut w, "add_opinion_modifier", 0, "POL", "calendar");
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 1, 31));
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.day, 31);
    assert_eq!(aoww_core::sim::world_day::date(&w), (1936, 2, 1));
    assert_eq!(w.diplomacy.opinions.decay_day, Some(31));
    assert_eq!(script_opinion_modifier_raw(&w, 0, 1, "calendar"), Some(1_487_655));
    aoww_core::testkit::assert_world_unchanged!(w, tick_opinion_decay(&mut w).unwrap());
}

#[test]
fn opinion_amounts_unsupported_live_input_cannot_become_zero_for_automatic_decisions() {
    let mut w = fixture();
    w.politics.ideology.fill(Ideology::Neutrality);
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.opinion_data).insert("similar_ruling_party".into(), Some(10));
    let defines = Arc::make_mut(&mut st.defines);
    defines.market_accept_same_ideology = 100.0;
    defines.attache_accept_base = 100.0;
    defines.attache_accept_opinion_penalty = 0.0;
    effect(&mut w, "add_opinion_modifier", 0, "POL", POSITIVE);
    assert!(ai_license_acceptance(&w, CountryId(0), CountryId(1), None).is_finite());
    assert!(seller_accepts(&w, CountryId(0), CountryId(1)));
    assert!(ai_accepts_attache(&w, CountryId(1), CountryId(0)));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).opinion_extra).get_mut(POSITIVE).unwrap().min_trust = Some(32768);
    assert_eq!(checked_script_opinion_milli(&w, 0, 1, false), None);
    assert_eq!(diplomatic_opinion_milli(&w, 0, 1), None);
    assert!(ai_license_acceptance(&w, CountryId(0), CountryId(1), None).is_nan());
    assert!(!seller_accepts(&w, CountryId(0), CountryId(1)));
    assert!(!ai_accepts_attache(&w, CountryId(1), CountryId(0)));
}
