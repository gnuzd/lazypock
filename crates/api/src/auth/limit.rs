//! A small in-memory rate limiter for sign-in and reset-request.
//!
//! A sliding window per key: the last `max` attempts inside `window` are remembered,
//! and one attempt older than that is forgotten. Three keys are used per flow: the
//! pair being attempted (an email and the caller's address), the email alone, and the
//! caller's address alone. The pair is the strict one, the email is a loose ceiling so
//! one account cannot be farmed from many addresses, and the address keeps a single
//! host from hammering every account it can name.
//!
//! shortcut: in-memory and per node. A restart forgets attempts, and a second node
//! counts independently; move it into Postgres (or a shared cache) when the API runs
//! as more than one process, as the device sessions already note.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Beyond this many distinct keys a limiter sweeps, so an attacker varying the email
/// cannot grow the map without bound. Keys that are still inside their window survive
/// the sweep; if there are more of those than this, the stalest are dropped.
const CAP: usize = 100_000;

#[derive(Debug)]
pub struct Limiter {
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
    max: usize,
    window: Duration,
    cap: usize,
}

impl Limiter {
    pub fn new(max: usize, window: Duration) -> Self {
        Limiter::with_cap(max, window, CAP)
    }

    fn with_cap(max: usize, window: Duration, cap: usize) -> Self {
        Limiter {
            attempts: Mutex::new(HashMap::new()),
            max,
            window,
            cap,
        }
    }

    /// Count this attempt. `Err(seconds)` when the caller is over the limit and should
    /// be refused for that long; the attempt is then not counted.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let outcome = {
            let tries = map.entry(key.to_string()).or_default();
            while tries.front().is_some_and(|at| now - *at >= self.window) {
                tries.pop_front();
            }
            if tries.len() >= self.max {
                let oldest = tries.front().copied().unwrap_or(now);
                Err((self.window - (now - oldest)).as_secs().max(1))
            } else {
                tries.push_back(now);
                Ok(())
            }
        };
        if map.len() > self.cap {
            map.retain(|_, tries| tries.back().is_some_and(|at| now - *at < self.window));
            // Still too many live keys: drop the ones last seen longest ago.
            while map.len() > self.cap {
                let stalest = map
                    .iter()
                    .min_by_key(|(_, tries)| tries.back().copied())
                    .map(|(key, _)| key.clone());
                match stalest {
                    Some(key) => map.remove(&key),
                    None => break,
                };
            }
        }
        outcome
    }

    /// Forget a key's attempts: a successful sign-in must not count against the next.
    pub fn reset(&self, key: &str) {
        self.attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.attempts.lock().unwrap().len()
    }
}

/// One kind of attempt: sign-in and reset-request each get their own counters, so a
/// flood of reset requests does not lock the account out of signing in.
#[derive(Debug)]
pub struct Flow {
    /// One email from one address.
    pub pair: Limiter,
    /// One email from any address.
    pub email: Limiter,
    /// One address, whatever it names.
    pub ip: Limiter,
}

impl Flow {
    fn new(pair: usize, email: usize, ip: usize, window: Duration) -> Self {
        Flow {
            pair: Limiter::new(pair, window),
            email: Limiter::new(email, window),
            ip: Limiter::new(ip, window),
        }
    }

    /// `Err(retry_after)` when any key is over its limit.
    pub fn check(&self, email: &str, ip: Option<&str>) -> Result<(), u64> {
        let email = email.to_lowercase();
        // A caller with no address (a unix socket, a test harness) shares one bucket:
        // still counted, just not per host.
        let ip = ip.unwrap_or("-");
        self.pair.check(&format!("{email}\n{ip}"))?;
        self.email.check(&email)?;
        self.ip.check(ip)?;
        Ok(())
    }

    /// Sign-in worked: stop counting against this email.
    pub fn forgive(&self, email: &str) {
        self.email.reset(&email.to_lowercase());
    }
}

/// The limiters an auth request runs through.
#[derive(Debug)]
pub struct Limits {
    /// Attempts to prove who the caller is: password, mail code, second factor.
    pub sign_in: Flow,
    /// Requests for a password-reset mail.
    pub reset: Flow,
    /// Mails sent to one address, so none can be flooded.
    pub mail: Limiter,
}

impl Default for Limits {
    fn default() -> Self {
        let window = Duration::from_secs(15 * 60);
        Limits {
            sign_in: Flow::new(10, 100, 30, window),
            reset: Flow::new(10, 100, 30, window),
            mail: Limiter::new(3, Duration::from_secs(60 * 60)),
        }
    }
}

impl Limits {
    /// `Err(retry_after)` when either key is over its limit.
    pub fn check(&self, email: &str, ip: Option<&str>) -> Result<(), u64> {
        self.sign_in.check(email, ip)
    }

    /// Sign-in worked: stop counting against this email.
    pub fn forgive(&self, email: &str) {
        self.sign_in.forgive(email)
    }

    /// A password-reset request, counted apart from sign-in attempts.
    pub fn check_reset(&self, email: &str, ip: Option<&str>) -> Result<(), u64> {
        self.reset.check(email, ip)
    }

    /// One more mail to this address. `Err(retry_after)` when the budget is spent.
    pub fn check_mail(&self, email: &str) -> Result<(), u64> {
        self.mail.check(&email.to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow() -> Flow {
        Flow::new(2, 4, 8, Duration::from_secs(60))
    }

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
    fn one_address_cannot_spend_an_accounts_attempts_from_another() {
        let flow = flow();
        for _ in 0..2 {
            assert!(flow.check("ada@example.test", Some("10.0.0.1")).is_ok());
        }
        // The pair is spent; the same account from elsewhere is not.
        assert!(
            flow.check("ada@example.test", Some("10.0.0.1")).is_err(),
            "a pair over its limit must be refused"
        );
        assert!(flow.check("ada@example.test", Some("10.0.0.2")).is_ok());
    }

    #[test]
    fn the_loose_email_ceiling_holds_across_addresses() {
        let flow = flow();
        for n in 0..4 {
            assert!(
                flow.check("ada@example.test", Some(&format!("10.0.0.{n}")))
                    .is_ok()
            );
        }
        // Four addresses each passed the pair, the email ceiling did not.
        assert!(flow.check("ada@example.test", Some("10.0.0.9")).is_err());
    }

    #[test]
    fn the_two_flows_do_not_share_a_budget() {
        let limits = Limits::default();
        for _ in 0..30 {
            let _ = limits.check_reset("ada@example.test", Some("10.0.0.1"));
        }
        assert!(
            limits
                .check_reset("ada@example.test", Some("10.0.0.1"))
                .is_err()
        );
        assert!(limits.check("ada@example.test", Some("10.0.0.1")).is_ok());
    }

    #[test]
    fn a_flood_cannot_grow_the_map_past_its_cap() {
        let limiter = Limiter::with_cap(5, Duration::from_secs(60), 3);
        for n in 0..50 {
            let _ = limiter.check(&format!("key{n}"));
        }
        assert!(limiter.len() <= 3, "the cap must hold: {}", limiter.len());
        // The newest keys are the ones kept.
        assert!(limiter.check("key49").is_ok());
    }

    #[test]
    fn the_email_key_is_case_insensitive() {
        let limits = Limits::default();
        for _ in 0..10 {
            assert!(
                limits
                    .check("Someone@Example.test", Some("10.0.0.1"))
                    .is_ok()
            );
        }
        assert!(
            limits
                .check("someone@example.test", Some("10.0.0.1"))
                .is_err()
        );
    }
}
