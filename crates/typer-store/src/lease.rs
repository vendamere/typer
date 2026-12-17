//! Editing leases: which tab (or window, or device) may write a document (DESIGN.md §4,
//! "Writing and viewing").
//!
//! One holder at a time writes a document; everyone else views it. A lease isn't released when
//! it lapses, only made claimable: until someone else claims it, its holder can carry on with
//! the same token, so a laptop that slept for an hour while nobody touched the document just
//! carries on. A lease only says who may write. Whether anything was written in between is
//! still the version's job, checked by the save itself.

use std::{
    collections::HashMap,
    fmt,
    hash::{BuildHasher, RandomState},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{DocId, UserId};

/// How long a lease stays exclusive without a save or a renewal.
pub const LEASE_TTL: Duration = Duration::from_secs(60);

/// Identifies a lease holder. It tells tabs apart; it isn't a secret (there is no
/// authentication yet).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LeaseToken(String);

impl LeaseToken {
    fn new() -> LeaseToken {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        // `RandomState` is seeded randomly per process, so tokens don't repeat across restarts.
        let a = RandomState::new().hash_one(n);
        let b = RandomState::new().hash_one((n, a));
        LeaseToken(format!("{a:016x}{b:016x}"))
    }

    /// A token as `as_str` writes it, or `None` if `s` can't be one.
    pub fn parse(s: &str) -> Option<LeaseToken> {
        let valid = s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        valid.then(|| LeaseToken(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LeaseToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Someone else holds the lease and has used it within `LEASE_TTL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leased;

#[derive(Debug)]
struct Held {
    token: LeaseToken,
    renewed: Instant,
}

/// The leases on every document, kept in memory. A restart forgets them, which costs nothing:
/// the next save simply claims the lease again.
#[derive(Debug)]
pub struct Leases {
    ttl: Duration,
    held: Mutex<HashMap<(UserId, DocId), Held>>,
}

impl Default for Leases {
    fn default() -> Leases {
        Leases::new(LEASE_TTL)
    }
}

impl Leases {
    pub fn new(ttl: Duration) -> Leases {
        Leases {
            ttl,
            held: Mutex::new(HashMap::new()),
        }
    }

    /// Claims or renews the lease on a document, returning the token to write with.
    ///
    /// - Its holder (`token` matches) renews it, even after it lapsed.
    /// - A free or lapsed lease goes to the caller, keeping `token` if one was given.
    /// - A live lease held by someone else goes to the caller only with `take_over`.
    pub fn claim(
        &self,
        user: &UserId,
        id: &DocId,
        token: Option<LeaseToken>,
        take_over: bool,
        now: Instant,
    ) -> Result<LeaseToken, Leased> {
        let mut held = self.lock();
        // A lapsed lease left in the map behaves exactly as a free one (its holder can claim it
        // back either way), so dropping them only keeps the map small.
        held.retain(|_, h| !self.lapsed(h, now));
        let key = (user.clone(), id.clone());
        match held.get(&key) {
            Some(h) if Some(&h.token) != token.as_ref() && !take_over => Err(Leased),
            _ => {
                let token = token.unwrap_or_else(LeaseToken::new);
                held.insert(
                    key,
                    Held {
                        token: token.clone(),
                        renewed: now,
                    },
                );
                Ok(token)
            }
        }
    }

    /// Gives up the lease, if `token` holds it.
    pub fn release(&self, user: &UserId, id: &DocId, token: &LeaseToken) {
        let mut held = self.lock();
        let key = (user.clone(), id.clone());
        if held.get(&key).is_some_and(|h| h.token == *token) {
            held.remove(&key);
        }
    }

    fn lapsed(&self, held: &Held, now: Instant) -> bool {
        now.saturating_duration_since(held.renewed) > self.ttl
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(UserId, DocId), Held>> {
        // Every update leaves the map consistent, so a panic elsewhere can't corrupt it.
        self.held
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTL: Duration = Duration::from_secs(60);

    fn user() -> UserId {
        UserId::default_user()
    }

    fn doc(name: &str) -> DocId {
        DocId::new(name).unwrap()
    }

    fn claim(
        leases: &Leases,
        token: Option<&LeaseToken>,
        take_over: bool,
        at: Instant,
    ) -> Result<LeaseToken, Leased> {
        leases.claim(&user(), &doc("draft"), token.cloned(), take_over, at)
    }

    #[test]
    fn the_first_claim_gets_a_new_token() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let token = claim(&leases, None, false, t0).unwrap();
        assert_eq!(LeaseToken::parse(token.as_str()), Some(token.clone()));
        assert_ne!(claim(&leases, None, true, t0).unwrap(), token);
    }

    #[test]
    fn a_live_lease_is_refused_to_others() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        assert_eq!(claim(&leases, None, false, t0 + TTL), Err(Leased));
        let other = LeaseToken::new();
        assert_eq!(claim(&leases, Some(&other), false, t0), Err(Leased));
        assert_eq!(claim(&leases, Some(&a), false, t0 + TTL), Ok(a));
    }

    #[test]
    fn renewing_keeps_a_lease_live() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        claim(&leases, Some(&a), false, t0 + TTL).unwrap();
        assert_eq!(claim(&leases, None, false, t0 + TTL * 2), Err(Leased));
    }

    #[test]
    fn a_lapsed_lease_goes_back_to_its_holder_until_claimed() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        let later = t0 + Duration::from_secs(3600);
        assert_eq!(claim(&leases, Some(&a), false, later), Ok(a));
    }

    #[test]
    fn a_lapsed_lease_can_be_claimed_by_someone_else() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        let later = t0 + TTL + Duration::from_secs(1);
        let b = claim(&leases, None, false, later).unwrap();
        assert_ne!(a, b);
        assert_eq!(claim(&leases, Some(&a), false, later), Err(Leased));
    }

    #[test]
    fn take_over_replaces_a_live_lease() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        let b = claim(&leases, None, true, t0).unwrap();
        assert_eq!(claim(&leases, Some(&a), false, t0), Err(Leased));
        assert_eq!(claim(&leases, Some(&b), false, t0), Ok(b));
    }

    #[test]
    fn a_token_is_kept_when_a_free_lease_is_claimed_with_it() {
        // After a restart, a tab's next save claims the lease again with the token it has.
        let leases = Leases::new(TTL);
        let token = LeaseToken::new();
        assert_eq!(
            claim(&leases, Some(&token), false, Instant::now()),
            Ok(token)
        );
    }

    #[test]
    fn only_the_holder_releases() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        let a = claim(&leases, None, false, t0).unwrap();
        leases.release(&user(), &doc("draft"), &LeaseToken::new());
        assert_eq!(claim(&leases, None, false, t0), Err(Leased));
        leases.release(&user(), &doc("draft"), &a);
        assert!(claim(&leases, None, false, t0).is_ok());
    }

    #[test]
    fn documents_and_users_have_separate_leases() {
        let leases = Leases::new(TTL);
        let t0 = Instant::now();
        leases.claim(&user(), &doc("a"), None, false, t0).unwrap();
        assert!(leases.claim(&user(), &doc("b"), None, false, t0).is_ok());
        let other = UserId::new("other").unwrap();
        assert!(leases.claim(&other, &doc("a"), None, false, t0).is_ok());
    }
}
