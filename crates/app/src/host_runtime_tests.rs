use super::derive_session_id;
use std::time::Duration;

#[test]
fn derive_session_id_is_distinct_within_same_second_and_nonzero() {
    let a = derive_session_id(Duration::from_nanos(1_795_577_708_000_100_000), 1001);
    let b = derive_session_id(Duration::from_nanos(1_795_577_708_000_100_000), 1002);
    let c = derive_session_id(Duration::from_nanos(1_795_577_708_100_000_000), 1001);
    assert_ne!(a, 0);
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_ne!(b, c);
    assert_eq!(derive_session_id(Duration::ZERO, 0), 1);
}
