use super::*;

fn close(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn shares_follow_score_and_respect_the_focus_cap() {
    assert!(close(&focus_shares(&[1.0, 1.0], 0.6), &[0.5, 0.5]));
    // 0.8 of the score on one target is capped at 0.6; the rest goes to the others by score.
    assert!(close(&focus_shares(&[8.0, 1.0, 1.0], 0.6), &[0.6, 0.2, 0.2]));
    // A lone target takes everything; nothing to prefer splits evenly.
    assert!(close(&focus_shares(&[3.0], 0.6), &[1.0]));
    assert!(close(&focus_shares(&[0.0, 0.0], 0.6), &[0.5, 0.5]));
    // The capped excess reaches targets that score nothing.
    assert!(close(&focus_shares(&[5.0, 0.0], 0.6), &[0.6, 0.4]));
    let s = focus_shares(&[9.0, 3.0, 2.0, 1.0], 0.6);
    assert!((s.iter().sum::<f32>() - 1.0).abs() < 1e-6 && s.iter().all(|&x| x <= 0.6 + 1e-6));
}
