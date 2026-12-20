use crate::testkit::encode_world as encode;
use aoww_core::sim::WarMode;
use aoww_core::sim::test_runtime::state_player_journal;
use aoww_save::Bin;
use aoww_sim_politics::player_journal::PlayerCommandJournal;
use aoww_sim_politics::player_journal::PlayerCommandReceipt;

fn receipt() -> PlayerCommandReceipt {
    PlayerCommandReceipt {
        revision: 1,
        id: "once".into(),
        fingerprint: "[0,{\"command_id\":\"once\",\"player_revision\":0,\"action\":{\"kind\":\"advance\",\"days\":1}}]".into(),
        response:
            "{\"accepted\":true,\"command_id\":\"once\",\"player_revision\":1,\"day\":1,\"action\":{\"kind\":\"advance\",\"days\":1}}"
                .into(),
    }
}

#[test]
fn player_journal_bad_receipts_and_duplicate_ids_are_rejected() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    for bad in 0..6 {
        let mut r = receipt();
        match bad {
            0 => r.id = "bad id".into(),
            1 => r.fingerprint = "invalid json".into(),
            2 => r.response = "{}".into(),
            3 => r.fingerprint = r.fingerprint.replacen("[0,", "[9999,", 1),
            4 => r.response = r.response.replace("\"days\":1", "\"days\":2"),
            _ => r.response = r.response.replace("\"player_revision\":1", "\"player_revision\":2"),
        }
        w.session.player_command_journal = PlayerCommandJournal { revision: 1, receipts: vec![r], ..Default::default() };
        assert!(encode(&w).unwrap_err().contains("player command journal"));
        let mut raw = Bin::writer();
        raw.header(&mut crate::save::Header::default());
        raw.num(&mut 1u64);
        raw.num(&mut 0u64);
        raw.vec(&mut w.session.player_command_journal.receipts.clone());
        let mut b = Bin::reader(raw.written().unwrap());
        b.header(&mut crate::save::Header::default());
        state_player_journal(&mut w, &mut b);
        assert!(b.done().unwrap_err().to_string().contains("player command journal"));
    }
    let mut j = PlayerCommandJournal { revision: 1, ..Default::default() };
    j.record(receipt()).unwrap();
    assert!(j.record(receipt()).is_err());
    w.session.player_command_journal = PlayerCommandJournal { revision: 1, receipts: vec![receipt(), receipt()], ..Default::default() };
    assert!(encode(&w).is_err());
}

#[test]
fn review_guard_journal_rejects_corrupt_replay_boundaries_on_read_and_write() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    for bad in 0..5 {
        let mut journal = PlayerCommandJournal { revision: 1, receipts: vec![receipt()], ..Default::default() };
        match bad {
            0 => journal.replay_floor = 2,
            1 => journal.replay_floor = 1,
            2 => journal.receipts[0].revision = 0,
            3 => {
                let mut duplicate = receipt();
                duplicate.id = "twice".into();
                duplicate.fingerprint = duplicate.fingerprint.replace("once", "twice");
                duplicate.response = duplicate.response.replace("once", "twice");
                journal.receipts.push(duplicate);
            }
            _ => {
                journal.replay_floor = 1;
                journal.receipts.clear();
            }
        }
        w.session.player_command_journal = journal.clone();
        assert!(encode(&w).unwrap_err().contains("player command journal"));
        let mut raw = Bin::writer();
        raw.header(&mut crate::save::Header::default());
        raw.num(&mut journal.revision);
        raw.num(&mut journal.replay_floor);
        raw.vec(&mut journal.receipts);
        let mut reader = Bin::reader(raw.written().unwrap());
        reader.header(&mut crate::save::Header::default());
        state_player_journal(&mut w, &mut reader);
        assert!(reader.done().unwrap_err().to_string().contains("player command journal"));
    }
}
