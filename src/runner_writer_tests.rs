use super::*;

#[test]
fn a_stopped_writer_fails_the_saves_it_held_and_the_next_one_is_written() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let path = crate::testkit::TempSave::new("runner-writer-stopped");
    let mut writer = Writer::start();
    // Stand in for a writer that died: its queue and its outcomes are both closed.
    writer.orders = None;
    if let Some(thread) = writer.thread.take() {
        thread.join().unwrap();
    }
    let job = |world: &World, ticket| Job {
        world: world.clone(),
        path: path.to_path_buf(),
        autosave: false,
        request: Request::Player { ticket, reply: std::sync::mpsc::channel().0, accepted: serde_json::Value::Null },
    };
    writer.submit(job(&world, 3));
    assert_eq!(writer.completed(9), 2);
    let lost = writer.finish();
    assert_eq!(lost.len(), 1);
    assert!(lost[0].result.is_err());
    assert_eq!(writer.completed(9), 9);
    writer.submit(job(&world, 4));
    assert!(writer.finish()[0].result.is_ok());
    assert!(path.is_file());
}
