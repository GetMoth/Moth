pub const OFFER_TTL_SECS: i64 = 600;
pub const MAX_WRONG_TRIES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferRefusal {
    Expired,
    /// Too many wrong tries, or already used: the code is dead.
    Dead,
}

/// A code on show. Time is always an argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    created_at: i64,
    wrong: u32,
    used: bool,
}

impl Offer {
    pub fn new(now: i64) -> Self {
        Self { created_at: now, wrong: 0, used: false }
    }

    pub fn seconds_left(&self, now: i64) -> i64 {
        (self.created_at + OFFER_TTL_SECS - now).max(0)
    }

    /// Whether another device may try the code now.
    pub fn may_try(&self, now: i64) -> Result<(), OfferRefusal> {
        if self.used || self.wrong >= MAX_WRONG_TRIES {
            return Err(OfferRefusal::Dead);
        }
        if self.seconds_left(now) == 0 {
            return Err(OfferRefusal::Expired);
        }
        Ok(())
    }

    pub fn wrong_try(&mut self) {
        self.wrong += 1;
    }

    pub fn tries_left(&self) -> u32 {
        MAX_WRONG_TRIES.saturating_sub(self.wrong)
    }

    pub fn use_up(&mut self) {
        self.used = true;
    }

    pub fn is_used(&self) -> bool {
        self.used
    }
}

/// `9:41` from seconds.
pub fn countdown(secs: i64) -> String {
    let s = secs.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_lasts_ten_minutes() {
        let o = Offer::new(1000);
        assert_eq!(o.may_try(1000), Ok(()));
        assert_eq!(o.may_try(1599), Ok(()));
        assert_eq!(o.may_try(1600), Err(OfferRefusal::Expired));
        assert_eq!(o.seconds_left(1581), 19);
        assert_eq!(o.seconds_left(9999), 0);
    }

    #[test]
    fn five_wrong_tries_kill_the_code() {
        let mut o = Offer::new(0);
        for _ in 0..4 {
            o.wrong_try();
            assert_eq!(o.may_try(1), Ok(()));
        }
        o.wrong_try();
        assert_eq!(o.may_try(1), Err(OfferRefusal::Dead));
        assert_eq!(o.tries_left(), 0);
    }

    #[test]
    fn a_code_works_once() {
        let mut o = Offer::new(0);
        o.use_up();
        assert_eq!(o.may_try(1), Err(OfferRefusal::Dead));
        assert!(o.is_used());
    }

    #[test]
    fn the_countdown_reads_minutes_and_seconds() {
        assert_eq!(countdown(581), "9:41");
        assert_eq!(countdown(600), "10:00");
        assert_eq!(countdown(5), "0:05");
        assert_eq!(countdown(-3), "0:00");
    }
}
