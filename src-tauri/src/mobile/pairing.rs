use super::*;
use qrcode::{Color, QrCode};
use rand::Rng;
use std::net::IpAddr;

/// Wrong guesses one invite accepts, from all addresses together.
const GUESSES: u32 = 6;
/// Invites that may be used up by wrong guesses before pairing stops.
const ERROR_RENEWALS: u32 = 3;
/// Addresses remembered for waits. The LAN is small; the cap bounds memory.
const PEERS: usize = 256;
/// How long a code is shown, and how long one that paired is still recognized.
const LIFETIME: Duration = Duration::from_secs(120);
/// Codes that paired and are still recognized, at most: one per phone and one more.
const USED: usize = MAX_PHONES + 1;

/// One-time invite. Waits are per address, so a guesser never delays the real phone.
/// Once wrong guesses add up to three used-up invites (18), no new code appears until
/// someone at the PC asks for one. Spreading guesses over many invites does not help.
pub(super) struct Invite {
    secret: String,
    pin: String,
    deadline: Instant,
    failures: u32,
    total: u32,
    locked: bool,
    peers: HashMap<IpAddr, (u32, Instant)>,
    /// QR codes and PINs that paired in the last two minutes, each until its own end. A
    /// phone that sends one again (it read the same QR at the same time as another, or
    /// it repeats its own) is refused without counting a guess: they pair nothing
    /// anymore. All of them are treated alike, so the answer never tells whether another
    /// phone paired since (B1).
    used: Vec<(String, String, Instant)>,
}
impl Invite {
    pub fn new() -> Self {
        Self {
            secret: secret(),
            pin: format!("{:06}", rand::rngs::OsRng.gen_range(0..1_000_000)),
            deadline: Instant::now() + LIFETIME,
            failures: 0,
            total: 0,
            locked: false,
            peers: HashMap::new(),
            used: Vec::new(),
        }
    }
    fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }
    /// Time to replace the code. A locked invite waits for the PC instead.
    pub fn due(&self) -> bool {
        !self.locked && self.expired()
    }
    /// New code after expiry. Keeps the per-address waits. Returns whether anything changed.
    pub fn renew(&mut self) -> bool {
        if self.locked {
            return false;
        }
        let now = Instant::now();
        self.peers
            .retain(|_, (_, until)| *until + Duration::from_secs(600) > now);
        let peers = std::mem::take(&mut self.peers);
        let (total, used) = (self.total, std::mem::take(&mut self.used));
        *self = Self::new();
        self.peers = peers;
        self.total = total;
        self.used = used;
        true
    }
    /// A deliberate request at the PC: fresh code, no lock, no waits.
    pub fn reset(&mut self) {
        let used = std::mem::take(&mut self.used);
        *self = Self::new();
        self.used = used;
    }
    /// Makes the code reach the end of its two minutes now.
    #[cfg(test)]
    pub fn run_out(&mut self) {
        self.deadline = Instant::now();
    }
    pub fn display(&self, base: &str) -> Value {
        if self.locked {
            return json!({"pin":null,"matrix":null,"locked":true});
        }
        let matrix = QrCode::new(format!("{base}/#pair={}", self.secret))
            .ok()
            .map(|qr| {
                let w = qr.width();
                (0..w)
                    .map(|y| {
                        (0..w)
                            .map(|x| if qr[(x, y)] == Color::Dark { '1' } else { '0' })
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
            });
        json!({"pin":self.pin,"matrix":matrix,"locked":false})
    }
    /// A pairing attempt. The flag tells whether the PC must show a new state: a code
    /// that paired, or an invite used up by wrong guesses, is replaced at once, or
    /// pairing just locked. Replacing keeps the waits and the count of wrong guesses.
    pub fn attempt(&mut self, peer: IpAddr, code: &str) -> (Result<(), ApiError>, bool) {
        let was_locked = self.locked;
        let result = self.verify(peer, code);
        let changed = match result {
            Ok(()) => self.renew(),
            Err(_) => (self.due() && self.renew()) || self.locked != was_locked,
        };
        (result, changed)
    }
    fn verify(&mut self, peer: IpAddr, code: &str) -> Result<(), ApiError> {
        if self.locked {
            return Err(ApiError::PairingLocked);
        }
        if self.expired() {
            return Err(ApiError::PairingInvalid);
        }
        let now = Instant::now();
        if self.peers.get(&peer).is_some_and(|(_, until)| now < *until) {
            return Err(ApiError::PairingWait);
        }
        self.used.retain(|(_, _, until)| now < *until);
        if same(code, &self.secret) | same(code, &self.pin) {
            self.deadline = now;
            if self.used.len() >= USED {
                self.used.remove(0);
            }
            let entry = (self.secret.clone(), self.pin.clone(), now + LIFETIME);
            self.used.push(entry);
            return Ok(());
        }
        // Every remembered code is compared, whichever matches.
        let used = self.used.iter().fold(false, |hit, (secret, pin, _)| {
            hit | same(code, secret) | same(code, pin)
        });
        if used {
            return Err(ApiError::PairingInvalid);
        }
        self.failures += 1;
        self.total += 1;
        if self.peers.len() >= PEERS && !self.peers.contains_key(&peer) {
            let oldest = self.peers.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k);
            if let Some(k) = oldest {
                self.peers.remove(&k);
            }
        }
        let entry = self.peers.entry(peer).or_insert((0, now));
        entry.0 += 1;
        entry.1 = now + Duration::from_secs(1 << entry.0.min(5));
        if self.failures >= GUESSES {
            self.deadline = now
        }
        if self.total >= GUESSES * ERROR_RENEWALS {
            self.locked = true;
            self.deadline = now;
            return Err(ApiError::PairingLocked);
        }
        Err(ApiError::PairingInvalid)
    }
}
/// Compare without stopping at the first different byte, nor before the bytes when the
/// lengths differ.
pub(super) fn same(a: &str, b: &str) -> bool {
    let diff = a.bytes().zip(b.bytes()).fold(0u8, |n, (x, y)| n | (x ^ y));
    (a.len() == b.len()) & (diff == 0)
}
pub(super) fn secret() -> String {
    hex::encode(rand::rngs::OsRng.gen::<[u8; 32]>())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peer(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, n))
    }

    #[test]
    fn invitations_expire_and_cannot_be_replayed() {
        let mut a = Invite::new();
        let pin = a.pin.clone();
        let secret = a.secret.clone();
        assert!(
            a.display("http://192.168.1.5:42000")["matrix"]
                .as_array()
                .unwrap()
                .len()
                > 20
        );
        assert!(a.verify(peer(2), &secret).is_ok());
        assert_eq!(a.verify(peer(2), &pin), Err(ApiError::PairingInvalid));
        let mut b = Invite::new();
        assert_eq!(b.verify(peer(2), "bad"), Err(ApiError::PairingInvalid));
        assert_eq!(b.verify(peer(2), "bad"), Err(ApiError::PairingWait));
        let mut c = Invite::new();
        assert!(c.verify(peer(2), &c.pin.clone()).is_ok());
    }

    #[test]
    fn one_address_waiting_does_not_block_another() {
        let mut a = Invite::new();
        let pin = a.pin.clone();
        assert_eq!(a.verify(peer(9), "000000x"), Err(ApiError::PairingInvalid));
        assert_eq!(a.verify(peer(9), &pin), Err(ApiError::PairingWait));
        assert_eq!(a.verify(peer(3), &pin), Ok(()));
    }

    #[test]
    fn waits_survive_a_renewal() {
        let mut a = Invite::new();
        assert_eq!(a.verify(peer(9), "bad"), Err(ApiError::PairingInvalid));
        a.renew();
        let pin = a.pin.clone();
        assert_eq!(a.verify(peer(9), &pin), Err(ApiError::PairingWait));
    }

    #[test]
    fn three_renewals_by_errors_lock_pairing_until_the_pc_acts() {
        let mut a = Invite::new();
        for round in 0..3u8 {
            assert!(!a.locked, "round {round}");
            // Many addresses: each guesses once, so no per-address wait applies.
            for n in 0..6u8 {
                let last = round == 2 && n == 5;
                assert_eq!(
                    a.verify(peer(10 + round * 6 + n), "bad"),
                    Err(if last {
                        ApiError::PairingLocked
                    } else {
                        ApiError::PairingInvalid
                    })
                );
            }
            if round < 2 {
                assert!(a.due());
                assert!(a.renew());
            }
        }
        assert!(a.locked);
        assert!(!a.due());
        assert!(!a.renew());
        let shown = a.display("http://192.168.1.5:42000");
        assert_eq!(shown["locked"], json!(true));
        assert!(shown["pin"].is_null() && shown["matrix"].is_null());
        let pin = a.pin.clone();
        assert_eq!(
            a.verify(peer(200), &pin),
            Err(ApiError::PairingLocked),
            "even the right code waits for the PC"
        );
        a.reset();
        assert!(!a.locked);
        let pin = a.pin.clone();
        assert_eq!(a.verify(peer(200), &pin), Ok(()));
    }

    #[test]
    fn a_used_up_invite_is_replaced_at_once_and_reported() {
        let mut a = Invite::new();
        let first = a.pin.clone();
        for n in 0..5u8 {
            let (result, changed) = a.attempt(peer(40 + n), "bad");
            assert_eq!(result, Err(ApiError::PairingInvalid));
            assert!(!changed);
        }
        let (result, changed) = a.attempt(peer(50), "bad");
        assert_eq!(result, Err(ApiError::PairingInvalid));
        assert!(changed, "the PC must show the new code");
        assert!(!a.due() && !a.locked);
        assert_ne!(a.pin, first);
        let pin = a.pin.clone();
        assert_eq!(a.attempt(peer(51), &pin), (Ok(()), true));
    }

    #[test]
    fn a_code_that_paired_is_replaced_at_once_and_never_pairs_again() {
        let mut a = Invite::new();
        let (pin, secret) = (a.pin.clone(), a.secret.clone());
        assert_eq!(a.attempt(peer(2), &pin), (Ok(()), true));
        assert!(!a.due() && !a.locked, "the next code is ready at once");
        assert_ne!(a.pin, pin);
        assert_ne!(a.secret, secret);
        assert_eq!(a.attempt(peer(3), &pin).0, Err(ApiError::PairingInvalid));
        assert_eq!(a.attempt(peer(4), &secret).0, Err(ApiError::PairingInvalid));
        let next = a.secret.clone();
        assert_eq!(a.attempt(peer(5), &next), (Ok(()), true));
    }

    #[test]
    fn a_second_phone_with_the_code_that_just_paired_is_no_guess() {
        let mut a = Invite::new();
        let (pin, secret) = (a.pin.clone(), a.secret.clone());
        assert_eq!(a.attempt(peer(2), &secret).0, Ok(()));
        for _ in 0..GUESSES * ERROR_RENEWALS {
            assert_eq!(
                a.attempt(peer(3), &secret),
                (Err(ApiError::PairingInvalid), false)
            );
            assert_eq!(a.attempt(peer(3), &pin).0, Err(ApiError::PairingInvalid));
        }
        assert_eq!((a.total, a.failures, a.locked), (0, 0, false));
        let next = a.pin.clone();
        assert_eq!(a.attempt(peer(3), &next).0, Ok(()), "and no wait either");
        // Both pairings are remembered, and the reset at the PC keeps them.
        a.reset();
        for code in [&next, &pin, &secret] {
            assert_eq!(a.attempt(peer(4), code).0, Err(ApiError::PairingInvalid));
        }
        assert_eq!(a.total, 0);
        // Past its two minutes, a used code is a guess like any other.
        for (_, _, until) in &mut a.used {
            *until = Instant::now();
        }
        assert_eq!(a.attempt(peer(4), &secret).0, Err(ApiError::PairingInvalid));
        assert_eq!(a.total, 1);
    }

    /// A repeats its own code twice. Whether another phone paired after it, the answers
    /// are the same: the codes remembered never tell who paired last (B1).
    fn replay_twice(other_pairs: bool) -> (Result<(), ApiError>, Result<(), ApiError>) {
        let a_ip = peer(2);
        let mut i = Invite::new();
        let mine = i.pin.clone();
        assert_eq!(i.attempt(a_ip, &mine).0, Ok(()));
        if other_pairs {
            let next = i.pin.clone();
            assert_eq!(i.attempt(peer(3), &next).0, Ok(()));
        }
        (i.attempt(a_ip, &mine).0, i.attempt(a_ip, &mine).0)
    }

    #[test]
    fn a_paired_phone_cannot_tell_whether_another_one_paired_after_it() {
        let alone = replay_twice(false);
        assert_eq!(
            alone,
            (Err(ApiError::PairingInvalid), Err(ApiError::PairingInvalid))
        );
        assert_eq!(replay_twice(true), alone);
    }

    #[test]
    fn only_the_last_pairings_are_remembered() {
        let mut a = Invite::new();
        let mut codes = vec![];
        for n in 0..=USED as u8 {
            let pin = a.pin.clone();
            assert_eq!(a.attempt(peer(10 + n), &pin).0, Ok(()));
            codes.push(pin);
        }
        assert_eq!(a.used.len(), USED);
        for pin in &codes[1..] {
            assert_eq!(a.attempt(peer(50), pin).0, Err(ApiError::PairingInvalid));
        }
        assert_eq!(a.total, 0);
        assert_eq!(
            a.attempt(peer(50), &codes[0]).0,
            Err(ApiError::PairingInvalid)
        );
        assert_eq!(a.total, 1, "the oldest one fell out and counts");
    }

    #[test]
    fn any_other_wrong_code_still_counts() {
        let mut a = Invite::new();
        let secret = a.secret.clone();
        assert_eq!(a.attempt(peer(2), &secret).0, Ok(()));
        let mut near = secret.clone();
        let last = if near.ends_with('0') { "1" } else { "0" };
        near.replace_range(63.., last);
        assert_eq!(a.attempt(peer(3), &near).0, Err(ApiError::PairingInvalid));
        assert_eq!(a.total, 1);
        assert_eq!(a.attempt(peer(3), "bad").0, Err(ApiError::PairingWait));
        assert_eq!(
            a.attempt(peer(4), &super::secret()).0,
            Err(ApiError::PairingInvalid)
        );
        assert_eq!(a.total, 2);
    }

    #[test]
    fn pairing_keeps_the_count_of_wrong_guesses() {
        let mut a = Invite::new();
        for n in 0..5u8 {
            assert_eq!(a.attempt(peer(n), "bad").0, Err(ApiError::PairingInvalid));
        }
        let pin = a.pin.clone();
        assert_eq!(a.attempt(peer(100), &pin).0, Ok(()));
        assert_eq!(a.total, 5, "a phone that pairs does not wipe the guesses");
        assert_eq!(
            a.attempt(peer(0), "bad").0,
            Err(ApiError::PairingWait),
            "waits survive too"
        );
    }

    #[test]
    fn locking_is_reported_to_the_pc() {
        let mut a = Invite::new();
        let mut last = (Ok(()), false);
        for n in 0..18u8 {
            last = a.attempt(peer(60 + n), "bad");
        }
        assert_eq!(last, (Err(ApiError::PairingLocked), true));
        assert!(a.locked);
        assert_eq!(a.attempt(peer(1), "bad").0, Err(ApiError::PairingLocked));
    }

    #[test]
    fn slow_guessing_across_invites_also_locks() {
        let mut a = Invite::new();
        let mut n = 0u8;
        for _ in 0..3 {
            for _ in 0..5 {
                n += 1;
                assert_eq!(a.verify(peer(n), "bad"), Err(ApiError::PairingInvalid));
            }
            assert!(!a.locked);
            a.renew();
        }
        for left in (0..3).rev() {
            n += 1;
            let want = if left == 0 {
                ApiError::PairingLocked
            } else {
                ApiError::PairingInvalid
            };
            assert_eq!(a.verify(peer(n), "bad"), Err(want));
        }
        assert!(a.locked);
    }

    #[test]
    fn plain_expiry_never_locks() {
        let mut a = Invite::new();
        for _ in 0..10 {
            a.renew();
        }
        assert!(!a.locked);
        assert_eq!(
            a.display("http://192.168.1.5:42000")["locked"],
            json!(false)
        );
    }

    #[test]
    fn codes_are_compared_whole() {
        assert!(same("123456", "123456"));
        assert!(!same("123456", "12345"));
        assert!(!same("123456", "123457"));
        assert!(!same("", "1"));
    }
}
