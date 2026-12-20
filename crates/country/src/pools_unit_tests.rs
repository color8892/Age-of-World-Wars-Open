use super::*;

#[test]
fn laws_round_trip_by_id_and_step_up_in_order() {
    let mut law = Some(ConscriptionLaw::DisarmedNation);
    let mut seen = 0;
    while let Some(l) = law {
        assert_eq!(ConscriptionLaw::from_id(l.id()), Some(l));
        assert_eq!(l as u8, seen);
        seen += 1;
        law = l.next();
    }
    assert_eq!(seen, 7);
    assert_eq!(ConscriptionLaw::from_id("unknown"), None);
}

#[test]
fn law_save_encoding_is_its_variant_index() {
    let mut w = Bin::writer();
    w.item(&mut ConscriptionLaw::ExtensiveConscription);
    let mut r = Bin::reader(w.written().unwrap());
    let mut back = ConscriptionLaw::default();
    r.item(&mut back);
    r.done().unwrap();
    assert_eq!(back, ConscriptionLaw::ExtensiveConscription);
}
