use shadowcut_protocol::NoticeKind;

/// Seconds between attempts. What keeps failing is tried less and less often,
/// because every attempt slows down a running game.
const DELAYS: [u32; 5] = [5, 10, 20, 40, 60];

/// Decides when a session starts again by itself, and which failures are news.
#[derive(Default)]
pub struct Retry {
    failures: usize,
    /// Counts down once per second. A clock would go on while the computer
    /// sleeps, and everything would start before Windows is ready.
    seconds: u32,
    told: Vec<NoticeKind>,
}

impl Retry {
    pub fn is_due(&self) -> bool {
        self.seconds == 0
    }

    pub fn count_down(&mut self) {
        self.seconds = self.seconds.saturating_sub(1);
    }

    /// Returns whether the user should know. They are told once, and not again
    /// with every new attempt.
    pub fn failed(&mut self, kind: NoticeKind) -> bool {
        self.seconds = DELAYS[self.failures.min(DELAYS.len() - 1)];
        self.failures += 1;
        let is_news = !self.told.contains(&kind);
        if is_news {
            self.told.push(kind);
        }
        is_news
    }

    /// Waits although nothing has failed.
    pub fn pause(&mut self, seconds: u32) {
        self.seconds = seconds;
    }

    /// Starts over, because everything works or the settings are different.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waits for the next attempt and returns how long that took.
    fn wait(retry: &mut Retry) -> u32 {
        let mut seconds = 0;
        while !retry.is_due() {
            retry.count_down();
            seconds += 1;
        }
        seconds
    }

    #[test]
    fn waits_longer_after_every_failure() {
        let mut retry = Retry::default();
        assert_eq!(wait(&mut retry), 0);
        let mut failed = || {
            retry.failed(NoticeKind::ReplayOff);
            wait(&mut retry)
        };
        assert_eq!([0; 6].map(|_| failed()), [5, 10, 20, 40, 60, 60]);
        retry.reset();
        assert_eq!(wait(&mut retry), 0);
        retry.failed(NoticeKind::ReplayOff);
        assert_eq!(wait(&mut retry), 5);
    }

    #[test]
    fn tells_every_kind_of_failure_once() {
        let mut retry = Retry::default();
        assert!(retry.failed(NoticeKind::CaptureFailed));
        assert!(retry.failed(NoticeKind::ReplayOff));
        assert!(!retry.failed(NoticeKind::CaptureFailed));
        assert!(!retry.failed(NoticeKind::ReplayOff));
        retry.reset();
        assert!(retry.failed(NoticeKind::CaptureFailed));
    }

    #[test]
    fn a_pause_is_no_failure() {
        let mut retry = Retry::default();
        retry.pause(180);
        // The user came back earlier.
        retry.pause(5);
        assert_eq!(wait(&mut retry), 5);
        assert!(retry.failed(NoticeKind::ReplayOff));
        assert_eq!(wait(&mut retry), 5);
    }
}
