use super::*;

#[test]
fn posting_recalling_and_tokens_keep_records_sorted() {
    let mut s = IntelNetworkState::default();
    s.post_agents(2, 1, vec![NetworkAgent { slot: 3, identity: None, anchor: 0 }]);
    s.post_agents(1, 2, vec![NetworkAgent { slot: 1, identity: Some(7), anchor: 1 }, NetworkAgent { slot: 0, identity: None, anchor: 1 }]);
    assert_eq!(s.networks.iter().map(|n| n.owner).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(s.networks[0].agents.iter().map(|a| a.slot).collect::<Vec<_>>(), vec![0, 1]);
    assert!(s.insert_token(1, 2, "b") && s.insert_token(1, 2, "a") && !s.insert_token(1, 2, "a"));
    assert_eq!(s.tokens_between(1, 2).map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    assert!(s.is_valid(3, 2, 0, |_, _| true, |_| true));
    assert!(!s.is_valid(3, 2, 0, |_, _| true, |id| id == "a"));
    s.recall(2, 1);
    assert_eq!(s.networks.len(), 1);
    s.clear_country(2);
    assert!(s.networks.is_empty() && s.tokens.is_empty());
}

#[test]
fn gains_stack_and_decay_along_the_graph() {
    let graph = vec![vec![1], vec![0, 2], vec![1]];
    let gains = spread_anchor_gains(&graph, BTreeMap::from([(0, vec![1.0, 2.0])]), 0.5, 0.5);
    assert_eq!(gains, vec![2.5, 1.25, 0.625]);
    let far = spread_anchor_gains(&graph, BTreeMap::from([(0, vec![0.000_001])]), 0.5, 0.1);
    assert_eq!(far, vec![0.000_001, 0.0, 0.0]);
}

#[test]
fn networks_round_trip() {
    let mut s = IntelNetworkState::default();
    s.post_agents(0, 1, vec![NetworkAgent { slot: 2, identity: Some(9), anchor: 4 }]);
    s.networks[0].nodes.push(NetworkNode { state: 4, strength_micro: strength(12.5) });
    s.networks[0].last_day = Some(3);
    s.networks[0].quiet = true;
    s.insert_token(0, 1, "radar");
    let mut w = Bin::writer();
    w.item(&mut s);
    let mut back = IntelNetworkState::default();
    let mut r = Bin::reader(w.written().unwrap());
    r.item(&mut back);
    r.done().unwrap();
    assert_eq!(back, s);
    assert_eq!(back.node_strength(0, 1, 4), 12.5);
}
