use super::{DivisionKind, QueueAction, Training, process_queue};

#[test]
fn stable_priority_and_compaction_match_the_original_queue_for_every_completion_mask() {
    let original: Vec<_> = [1, 2, 0, 2, 1, 0, 2, 0]
        .into_iter()
        .enumerate()
        .map(|(i, priority)| Training { priority, template_id: aoww_types::cast::to_u8(i), days_left: 2, ..Default::default() })
        .collect();
    for mask in 0..256u16 {
        let mut queue = original.clone();
        let selected = |id: u8| mask & (1 << id) != 0;
        let mut visited = Vec::new();
        let deployed = process_queue(&mut queue, |entry| {
            let id = entry.template_id;
            visited.push(id);
            entry.days_left -= 1;
            if !selected(id) {
                QueueAction::Keep
            } else if id == 3 {
                QueueAction::Cancel
            } else {
                QueueAction::Deploy(DivisionKind::Infantry)
            }
        });
        let expected = [1, 3, 6, 0, 4, 2, 5, 7];
        assert_eq!(visited, expected);
        assert_eq!(
            deployed.iter().map(|(_, t)| t.template_id).collect::<Vec<_>>(),
            expected.into_iter().filter(|&id| selected(id) && id != 3).collect::<Vec<_>>()
        );
        assert_eq!(queue.iter().map(|t| t.template_id).collect::<Vec<_>>(), (0..8).filter(|&id| !selected(id)).collect::<Vec<_>>());
        assert!(queue.iter().chain(deployed.iter().map(|(_, t)| t)).all(|entry| entry.days_left == 1));
    }
}
