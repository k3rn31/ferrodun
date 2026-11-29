//! Per-source login attempt limiting (SPEC §3.15.1.2).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use mud_net::{Burst, Decision, RateLimiter, RefillPeriod};
use mud_schema::PeerAddr;

/// SPEC §3.15.1.2 default: 5 attempts per source per minute.
const ATTEMPTS_PER_MINUTE: Burst = Burst::new(NonZeroU32::MIN.saturating_add(4));

/// Drained buckets are swept at most this often, keeping a burst of checks
/// O(1) amortized instead of O(sources) each.
const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

/// What one bucket is keyed by. IPv6 collapses to its /64 because one host
/// usually owns a whole /64; keying on the full address would let it rotate
/// addresses for unlimited buckets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SourceKey {
    V4(Ipv4Addr),
    V6Net(u64),
}

impl SourceKey {
    fn of(source: PeerAddr) -> Self {
        match source.ip() {
            IpAddr::V4(v4) => Self::V4(v4),
            // A dual-stack listener reports IPv4 clients as ::ffff:a.b.c.d;
            // without this they would all share one /64 bucket.
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => Self::V4(v4),
                None => Self::V6Net((v6.to_bits() >> 64) as u64),
            },
        }
    }
}

/// Leaky-bucket login limiter keyed by source, holding only sources with a
/// recent attempt.
#[derive(Debug)]
pub(crate) struct LoginLimiter {
    buckets: HashMap<SourceKey, RateLimiter>,
    last_sweep: Instant,
}

impl LoginLimiter {
    /// An empty limiter at the SPEC default rate; `now` starts the sweep clock.
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            buckets: HashMap::new(),
            last_sweep: now,
        }
    }

    /// Records one credential check from `source` at `now` and decides
    /// whether it may proceed.
    pub(crate) fn check(&mut self, source: PeerAddr, now: Instant) -> Decision {
        self.sweep(now);
        self.buckets
            .entry(SourceKey::of(source))
            .or_insert_with(|| {
                RateLimiter::draining(ATTEMPTS_PER_MINUTE, RefillPeriod::MINUTE, now)
            })
            .check(now)
    }

    fn sweep(&mut self, now: Instant) {
        if now.saturating_duration_since(self.last_sweep) >= SWEEP_INTERVAL {
            self.buckets.retain(|_, bucket| !bucket.is_drained(now));
            self.last_sweep = now;
        }
    }

    #[cfg(test)]
    fn tracked(&self) -> usize {
        self.buckets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(ip: &str) -> PeerAddr {
        PeerAddr::new(ip.parse::<IpAddr>().expect("literal is an IP"))
    }

    fn exhaust(limiter: &mut LoginLimiter, ip: &str, now: Instant) {
        for i in 0..5 {
            assert_eq!(
                limiter.check(peer(ip), now),
                Decision::Forward,
                "attempt {i}"
            );
        }
    }

    #[test]
    fn sixth_attempt_from_one_source_is_dropped() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        exhaust(&mut limiter, "203.0.113.7", t0);
        assert_eq!(limiter.check(peer("203.0.113.7"), t0), Decision::Drop);
    }

    #[test]
    fn a_second_source_is_unaffected() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        exhaust(&mut limiter, "203.0.113.7", t0);
        assert_eq!(limiter.check(peer("198.51.100.1"), t0), Decision::Forward);
    }

    #[test]
    fn v6_addresses_in_one_64_share_a_bucket() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        exhaust(&mut limiter, "2001:db8::1", t0);
        assert_eq!(limiter.check(peer("2001:db8::ffff"), t0), Decision::Drop);
    }

    #[test]
    fn v6_addresses_in_different_64s_do_not() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        exhaust(&mut limiter, "2001:db8::1", t0);
        assert_eq!(
            limiter.check(peer("2001:db8:0:1::1"), t0),
            Decision::Forward
        );
    }

    #[test]
    fn ipv4_mapped_v6_shares_the_v4_bucket() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        exhaust(&mut limiter, "192.0.2.1", t0);
        assert_eq!(limiter.check(peer("::ffff:192.0.2.1"), t0), Decision::Drop);
    }

    #[test]
    fn drained_sources_are_pruned() {
        let t0 = Instant::now();
        let mut limiter = LoginLimiter::new(t0);
        for ip in ["192.0.2.1", "192.0.2.2", "192.0.2.3"] {
            exhaust(&mut limiter, ip, t0);
        }
        let _ = limiter.check(peer("192.0.2.4"), t0 + Duration::from_secs(61));
        assert_eq!(limiter.tracked(), 1);
    }
}
