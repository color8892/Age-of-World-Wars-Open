use super::*;

fn read_cooldowns(lists: Vec<Vec<(u16, u32)>>, countries: usize, decisions: usize) -> Result<(), String> {
    // Write the raw lists: the writer runs the same checks as a read.
    let mut lists = lists;
    let mut w = Bin::writer();
    w.vec(&mut lists);
    let mut back = DecisionState::new(0);
    let mut r = Bin::reader(w.written().unwrap());
    back.state_cooldowns(&mut r, countries, decisions);
    r.done().map_err(String::from)
}

#[test]
fn cooldowns_must_be_one_list_per_country_of_known_unique_decisions() {
    assert!(read_cooldowns(vec![vec![(1, 9), (0, 3)], vec![]], 2, 2).is_ok());
    assert!(read_cooldowns(vec![vec![]], 2, 2).is_err());
    assert!(read_cooldowns(vec![vec![(2, 9)], vec![]], 2, 2).is_err());
    assert!(read_cooldowns(vec![vec![(1, 9), (1, 3)], vec![]], 2, 2).is_err());
}

#[test]
fn taken_and_active_round_trip() {
    let mut s = DecisionState::new(2);
    s.decisions_taken[0].push((5, 10));
    s.decisions_active[1].push((2, 40));
    let mut w = Bin::writer();
    s.state_taken(&mut w, 2);
    let mut back = DecisionState::new(2);
    let mut r = Bin::reader(w.written().unwrap());
    back.state_taken(&mut r, 2);
    r.done().unwrap();
    assert_eq!(back, s);
}
