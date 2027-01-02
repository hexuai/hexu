//! Bounded exponential backoff with deterministic jitter for retry and wait loops.
//!
//! Re-exports zero-dependency `hexu-network` (`default-features = false`) backoff policy
//! and retry primitives (overflow-free shift capping, non-zero `MIN_BACKOFF_DELAY = 1ms`
//! floor, bounded cap, and deterministic SplitMix64 downward jitter in `0..=5000` bps)
//! alongside the installer's FNV-1a string seeder.

pub use hexu_network::{BackoffPolicy, MAX_JITTER_BPS, MIN_BACKOFF_DELAY, RetryState, policy};

/// Deterministic FNV-1a 64-bit seed from an arbitrary string (for stable jitter seeding).
pub fn seed_from_str(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn exponential_backoff_is_bounded_overflow_free_and_nonzero() {
        let policy = BackoffPolicy {
            initial_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(250),
            max_attempts: None,
            jitter_ratio_bps: 0,
        };
        assert_eq!(policy.delay_for_attempt(0, 0), Duration::from_millis(10));
        assert_eq!(policy.delay_for_attempt(1, 0), Duration::from_millis(20));
        assert_eq!(policy.delay_for_attempt(2, 0), Duration::from_millis(40));
        assert_eq!(policy.delay_for_attempt(3, 0), Duration::from_millis(80));
        assert_eq!(policy.delay_for_attempt(4, 0), Duration::from_millis(160));
        assert_eq!(policy.delay_for_attempt(5, 0), Duration::from_millis(250));
        assert_eq!(
            policy.delay_for_attempt(u32::MAX, u64::MAX),
            Duration::from_millis(250)
        );

        // Zero initial/max delays still obey MIN_BACKOFF_DELAY floor.
        let zero = BackoffPolicy {
            initial_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
            max_attempts: None,
            jitter_ratio_bps: u16::MAX,
        };
        assert_eq!(zero.delay_for_attempt(0, u64::MAX), MIN_BACKOFF_DELAY);
    }

    #[test]
    fn jitter_and_attempt_budget_match_hexu_network_policy() {
        let policy = BackoffPolicy {
            max_attempts: Some(3),
            ..BackoffPolicy::default()
        };
        let mut state = RetryState::new(policy, seed_from_str("https://github.com/hexuai/hexu"));
        let d0 = state.next_delay().unwrap();
        let d1 = state.next_delay().unwrap();
        assert!(
            d0 >= Duration::from_millis(200) && d0 <= Duration::from_millis(250),
            "{d0:?}"
        );
        assert!(
            d1 >= Duration::from_millis(400) && d1 <= Duration::from_millis(500),
            "{d1:?}"
        );
        assert_eq!(state.next_delay(), None);
        assert!(state.is_exhausted());

        // Determinism for identical seeds.
        let mut replay = RetryState::new(policy, seed_from_str("https://github.com/hexuai/hexu"));
        assert_eq!(replay.next_delay(), Some(d0));
        assert_eq!(replay.next_delay(), Some(d1));
        assert_eq!(replay.next_delay(), None);
    }

    #[test]
    fn reexported_core_policy_controls_exhaustion_and_clamping() {
        let mut single = RetryState::new(
            BackoffPolicy {
                max_attempts: Some(1),
                ..BackoffPolicy::default()
            },
            seed_from_str("single-attempt"),
        );
        assert!(!policy::is_attempt_exhausted(single.attempts(), true, 1));
        assert_eq!(single.next_delay(), None);
        assert!(single.is_exhausted());
        assert!(policy::is_attempt_exhausted(single.attempts(), true, 1));

        assert_eq!(policy::clamp_jitter_bps(u16::MAX), MAX_JITTER_BPS);
        assert_eq!(
            policy::effective_floor_ns(0, 0),
            policy::MIN_BACKOFF_DELAY_NS
        );
        assert_eq!(
            policy::effective_floor_ns(50_000_000_000, 30_000_000_000),
            30_000_000_000
        );
    }
}
