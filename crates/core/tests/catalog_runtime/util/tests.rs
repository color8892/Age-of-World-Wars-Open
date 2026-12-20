use aoww_types::rng::splitmix64_next;

#[test]
fn shared_random_stream_keeps_word_sequence_and_wrapping_state() {
    // Generic inference retains the function-item type; no fn-pointer coercion or wrapper.
    fn same_function_item<T>(_: T, _: T) {}
    same_function_item(splitmix64_next, aoww_types::rng::splitmix64_next);
    let mut state = 0;
    assert_eq!(
        [splitmix64_next(&mut state), splitmix64_next(&mut state), splitmix64_next(&mut state)],
        [0xe220a8397b1dcdaf, 0x6e789e6aa1b965f4, 0x06c45d188009454f]
    );
    assert_eq!(state, 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(3));
}
