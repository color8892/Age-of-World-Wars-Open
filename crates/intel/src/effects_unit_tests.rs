use super::*;

const BOUNDS: ReceiptBounds = ReceiptBounds { countries: 3, day: 10, air_zones: 4, next_wing_id: 5 };

fn check(c: &[CipherCompletion], r: &[DirectIntelReward], s: &[CovertStrike]) -> bool {
    receipts_valid(c, r, s, BOUNDS, |op| op == 1, |op| (op == 2).then_some(3))
}

#[test]
fn rewards_need_a_matching_cipher_completion() {
    let completion = CipherCompletion { owner: 0, operation: 1, target: 1, completion: 1 };
    let reward = DirectIntelReward {
        owner: 0,
        target: 1,
        operation: 1,
        completion: 1,
        granted_day: 2,
        expires_day: 5,
        levels: [1.0, 0.0, 0.0, 0.0],
    };
    assert!(check(std::slice::from_ref(&completion), std::slice::from_ref(&reward), &[]));
    assert!(!check(&[], std::slice::from_ref(&reward), &[]));
    let wrong_op = CipherCompletion { operation: 2, ..completion };
    assert!(!check(&[wrong_op], &[], &[]));
}

#[test]
fn strikes_check_attack_count_and_wing_reuse() {
    let strike = CovertStrike { owner: 0, target: 1, operation: 2, wing: 1, ..Default::default() };
    assert!(check(&[], &[], std::slice::from_ref(&strike)));
    let mut launched = strike.clone();
    launched.launched = true;
    launched.remaining = 2;
    launched.next_hour = 0;
    assert!(!check(&[], &[], &[launched.clone()]), "2 remaining + 0 attacks is not the 3 the operation defines");
    launched.remaining = 3;
    assert!(check(&[], &[], &[launched]));
    let second = CovertStrike { completion: 1, ..strike.clone() };
    assert!(!check(&[], &[], &[strike, second]), "one wing serves one open strike");
}
