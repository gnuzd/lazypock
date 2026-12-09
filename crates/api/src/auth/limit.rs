//! A small in-memory rate limiter for sign-in and reset-request.
//!
//! A sliding window per key: the last `max` attempts inside `window` are remembered,
//! and one attempt older than that is forgotten. Two keys are used — the email being
//! attempted, and the caller's address — so neither a single account nor a single
//! host can be hammered.
//!
//! shortcut: in-memory and per node. A restart forgets attempts, and a second node
//! counts independently; move it into Postgres (or a shared cache) when the API runs
//! as more than one process, as the device sessions already note.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Beyond this many distinct keys, expired entries are swept so an attacker cannot
/// grow the map without bound by varying the email.
const SWEEP_AT: usize = 10_000;

#[derive(Debug)]
pub struct Limiter {
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
    max: usize,
    window: Duration,
}

impl Limiter {
    pub fn new(max: usize, window: Duration) -> Self {
        Limiter {
            attempts: Mutex::new(HashMap::new()),
            max,
            window,
        }
    }

    /// Count this attempt. `Err(seconds)` when the caller is over the limit and should
    /// be refused for that long; the attempt is then not counted.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if map.len() > SWEEP_AT {
            map.retain(|_, tries| tries.back().is_some_and(|at| now - *at < self.window));
        }
        let tries = map.entry(key.to_string()).or_default();
        while tries.front().is_some_and(|at| now - *at >= self.window) {
            tries.pop_front();
        }
        if tries.len() >= self.max {
            let oldest = tries.front().copied().unwrap_or(now);
            return Err((self.window - (now - oldest)).as_secs().max(1));
        }
        tries.push_back(now);
        Ok(())
    }

    /// Forget a key's attempts: a successful sign-in must not count against the next.
    pub fn reset(&self, key: &str) {
        self.attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }
}

/// The limiters an auth request runs through.
#[derive(Debug)]
pub struct Limits {
    /// Per email attempted.
    pub email: Limiter,
    /// Per caller address.
    pub ip: Limiter,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            email: Limiter::new(10, Duration::from_secs(15 * 60)),
            ip: Limiter::new(30, Duration::from_secs(15 * 60)),
        }
    }
}

impl Limits {
    /// `Err(retry_after)` when either key is over its limit.
    pub fn check(&self, email: &str, ip: Option<&str>) -> Result<(), u64> {
        self.email.check(&email.to_lowercase())?;
        if let Some(ip) = ip {
            self.ip.check(ip)?;
        }
        Ok(())
    }

    /// Sign-in worked: stop counting against this email.
    pub fn forgive(&self, email: &str) {
        self.email.reset(&email.to_lowercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_holds_until_the_window_moves_on() {
        let limiter = Limiter::new(2, Duration::from_millis(50));
        assert!(limiter.check("a").is_ok());
        assert!(limiter.check("a").is_ok());
        assert!(limiter.check("a").is_err());
        // Another key is unaffected.
        assert!(limiter.check("b").is_ok());
        std::thread::sleep(Duration::from_millis(60));
        assert!(limiter.check("a").is_ok());
    }

    #[test]
    fn a_forgiven_key_starts_over() {
        let limiter = Limiter::new(1, Duration::from_secs(60));
        assert!(limiter.check("a").is_ok());
        assert!(limiter.check("a").is_err());
        limiter.reset("a");
        assert!(limiter.check("a").is_ok());
    }

    #[test]
    fn the_email_key_is_case_insensitive() {
        let limits = Limits::default();
        for _ in 0..10 {
            assert!(limits.check("Someone@Example.test", None).is_ok());
        }
        assert!(limits.check("someone@example.test", None).is_err());
    }
}
