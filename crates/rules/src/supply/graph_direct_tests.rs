#[cfg(test)]
#[test]
fn permission_rows_follow_grants_not_map_sentinels() {
    let root = Root { owner: 0, province: 0, capacity: 42 };
    for (grants, words, expected) in [(vec![], 0, 0), (vec![1, 63], 1, 0), (vec![64], 2, 0), (vec![u16::MAX], 1024, 42)] {
        let graph = Graph::new(vec![u16::MAX], vec![grants, vec![]], vec![]);
        assert_eq!(graph.allowed_bits.len(), 2 * words);
        assert_eq!(graph.widest(&root, &[]).capacity.first(), Some(&expected));
    }
}

#[test]
fn compact_rows_keep_sorted_parallel_edges_loops_and_partial_endpoints() {
    let link = |a, b, capacity| Edge { a, b, capacity, level: 2, owner: None };
    let graph = Graph::new(
        vec![0; 4],
        vec![vec![0]],
        vec![link(2, 0, 2), link(0, 0, 5), link(0, 1, 0), link(0, 2, 1), link(4, 0, 9), link(1, 0, 7)],
    );
    assert_eq!(graph.neighbors(0).collect::<Vec<_>>(), [(0, 1), (0, 1), (1, 5), (2, 0), (2, 3), (4, 4)]);
    assert_eq!(graph.neighbors(1).collect::<Vec<_>>(), [(0, 5)]);
    assert_eq!(graph.neighbors(2).collect::<Vec<_>>(), [(0, 0), (0, 3)]);
    for province in [3, 4, u32::MAX] {
        assert_eq!(graph.neighbors(province).next(), None);
    }
    let routes = graph.widest(&Root { owner: 0, province: 0, capacity: 10 }, &[2, 5, 0, 1, 9, 7]);
    assert_eq!(routes.capacity, [10, 7, 2, 0]);
}
