use super::{CountryId, DEFAULT_TEMPLATES, DivisionKind, DivisionTemplate, FULL, OobCountry, OobTemplate, StartingArmies, divisions};
use aoww_data::history_oob::OobDivision;

#[test]
fn estimated_start_uses_victory_points_then_area_then_province_id() {
    let (army, next, templates) = divisions(StartingArmies {
        countries: 2,
        controller: &[CountryId(0), CountryId(0), CountryId(0), CountryId::NONE, CountryId(0), CountryId(0)],
        land: &[true, true, true, true, true, false],
        vp: &[1, 1, 2, 99, 1, 100],
        pixels: &[10, 20, 1, 80, 20, 120],
        per_country: &[],
        major: &[true, false],
        div_scale: 1.0,
        oob: &|_| None,
        armor_researched: &|_| false,
        template: &|_, _| unreachable!(),
    });
    assert_eq!(next, 4);
    assert_eq!(army.iter().map(|d| d.loc).collect::<Vec<_>>(), [2, 1, 4, 0]);
    assert_eq!(army[0].kind, DivisionKind::Armor);
    assert_eq!(army[1].kind, DivisionKind::Cavalry);
    assert!(army.iter().enumerate().all(|(i, d)| d.owner == CountryId(0)
        && d.id as usize == i
        && d.exp == 0
        && d.org == FULL
        && d.strength == FULL));
    assert!(templates.iter().all(Vec::is_empty));
}

#[test]
fn scaled_start_preserves_template_ids_and_replaces_foreign_locations() {
    let row = |location, equipment| OobDivision { name: String::new(), location, equipment, experience: 0.0, template_name: "line".into() };
    let oob = OobCountry {
        templates: vec![OobTemplate { name: "line".into(), ..Default::default() }],
        divisions: vec![row(2, f32::NAN), row(1, 1.5)],
    };
    let (army, next, templates) = divisions(StartingArmies {
        countries: 1,
        controller: &[CountryId(0), CountryId(0), CountryId::NONE],
        land: &[true; 3],
        vp: &[3, 1, 99],
        pixels: &[],
        per_country: &[],
        major: &[],
        div_scale: 2.0,
        oob: &|_| Some(&oob),
        armor_researched: &|_| unreachable!(),
        template: &|_, id| {
            assert_eq!(id, DEFAULT_TEMPLATES);
            DivisionTemplate::default()
        },
    });
    assert_eq!(templates[0].len(), 1);
    assert_eq!(next, 4);
    assert_eq!(army.iter().map(|d| d.loc).collect::<Vec<_>>(), [0, 1, 1, 1]);
    assert!(army.iter().all(|d| u32::from(d.template_id) == DEFAULT_TEMPLATES));
    assert_eq!(army.iter().map(|d| d.strength).collect::<Vec<_>>(), [FULL / 10, FULL / 10, FULL, FULL]);
}
