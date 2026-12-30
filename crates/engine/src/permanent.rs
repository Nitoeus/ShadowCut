use shadowcut_audio::{
    AudioError, AudioSource, AudioStream, Result, default_microphone, is_microphone_connected,
};

use crate::microphone_gate::MicrophoneGate;

/// Attempts in a row after which a source is tried less often.
const QUICK_ATTEMPTS: u32 = 3;
/// Scans between two attempts from then on, which take about ten seconds.
const PAUSE: u32 = 20;

/// A source that should be recorded for as long as the session runs.
pub(crate) struct Permanent {
    pub track: usize,
    /// What the user chose. It may not be connected.
    wanted: AudioSource,
    /// What is recorded now. It names the default microphone by its id, so
    /// another one is noticed.
    source: AudioSource,
    gate: Option<MicrophoneGate>,
    stream: Option<AudioStream>,
    attempts: Attempts,
}

impl Permanent {
    pub fn new(track: usize, wanted: AudioSource, gate: Option<MicrophoneGate>) -> Self {
        Self {
            track,
            source: wanted.clone(),
            wanted,
            gate,
            stream: None,
            attempts: Attempts::default(),
        }
    }

    /// Runs with every scan, and opens the source again after it was unplugged.
    /// Returns an error that the user should know.
    pub fn connect(
        &mut self,
        record: impl FnOnce(AudioSource, Option<MicrophoneGate>) -> Result<AudioStream>,
    ) -> Option<AudioError> {
        self.follow(is_microphone_connected, default_microphone);
        if !self.attempts.is_due(self.is_running()) {
            return None;
        }
        match record(self.source.clone(), self.gate.clone()) {
            Ok(stream) => {
                self.stream = Some(stream);
                None
            }
            Err(error) => self.attempts.is_news().then_some(error),
        }
    }

    /// Changes between the chosen microphone and the default one when the chosen
    /// one is unplugged or comes back, and when Windows gets another default.
    fn follow(
        &mut self,
        is_connected: impl Fn(&str) -> bool,
        default: impl Fn() -> Option<String>,
    ) {
        let AudioSource::Microphone { id: chosen } = &self.wanted else {
            return;
        };
        let chosen = chosen.clone().filter(|id| is_connected(id));
        let id = chosen.or_else(default);
        // Without a default one, a microphone that still works is the best.
        if id.is_none() && self.is_running() {
            return;
        }
        let source = AudioSource::Microphone { id };
        if source != self.source {
            self.source = source;
            self.stream = None;
            self.attempts = Attempts::default();
        }
    }

    fn is_running(&self) -> bool {
        self.stream.as_ref().is_some_and(AudioStream::is_running)
    }
}

/// Spreads out the attempts to open a source that does not work.
#[derive(Default)]
struct Attempts {
    count: u32,
    /// Scans that pass before the next one.
    pause: u32,
    is_told: bool,
}

impl Attempts {
    /// Whether a source has to be opened in this scan. One that runs since the
    /// last scan works, so everything starts over when it stops.
    fn is_due(&mut self, is_running: bool) -> bool {
        if is_running {
            *self = Self::default();
            return false;
        }
        if self.pause > 0 {
            self.pause -= 1;
            return false;
        }
        self.count += 1;
        if self.count >= QUICK_ATTEMPTS {
            self.pause = PAUSE;
        }
        true
    }

    /// Whether the user should know that the last attempt failed. They are only
    /// told once, when it does not look like it is just a moment.
    fn is_news(&mut self) -> bool {
        self.count >= QUICK_ATTEMPTS && !std::mem::replace(&mut self.is_told, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn microphone(id: Option<&str>) -> AudioSource {
        let id = id.map(str::to_owned);
        AudioSource::Microphone { id }
    }

    /// What is recorded after a scan with these microphones.
    fn scan(
        permanent: &mut Permanent,
        connected: &[&str],
        default: Option<&str>,
    ) -> Option<String> {
        permanent.follow(|id| connected.contains(&id), || default.map(str::to_owned));
        match &permanent.source {
            AudioSource::Microphone { id } => id.clone(),
            AudioSource::App { .. } => panic!("a microphone never becomes an app"),
        }
    }

    #[test]
    fn uses_the_default_microphone_while_the_chosen_one_is_missing() {
        let mut chosen = Permanent::new(0, microphone(Some("headset")), None);
        let both = ["headset", "webcam"];
        let headset = Some("headset".to_owned());
        let webcam = Some("webcam".to_owned());
        assert_eq!(scan(&mut chosen, &both, Some("webcam")), headset);
        assert_eq!(scan(&mut chosen, &["webcam"], Some("webcam")), webcam);
        assert_eq!(scan(&mut chosen, &both, Some("webcam")), headset);
        assert_eq!(scan(&mut chosen, &[], None), None);
    }

    #[test]
    fn follows_another_default_microphone() {
        let mut default = Permanent::new(0, microphone(None), None);
        default.attempts.count = QUICK_ATTEMPTS;
        let both = ["headset", "webcam"];
        let webcam = scan(&mut default, &both, Some("webcam"));
        assert_eq!(webcam.as_deref(), Some("webcam"));
        assert_eq!(default.attempts.count, 0);
        // Staying there does not start again from the beginning.
        default.attempts.count = 1;
        scan(&mut default, &both, Some("webcam"));
        assert_eq!(default.attempts.count, 1);
        let headset = scan(&mut default, &both, Some("headset"));
        assert_eq!(headset.as_deref(), Some("headset"));
        assert_eq!(default.attempts.count, 0);
    }

    #[test]
    fn apps_stay_what_they_are() {
        let app = AudioSource::App { process_id: 7 };
        let mut permanent = Permanent::new(0, app.clone(), None);
        permanent.follow(|_| false, || Some("webcam".to_owned()));
        assert_eq!(permanent.source, app);
    }

    #[test]
    fn keeps_trying_but_less_often() {
        let mut attempts = Attempts::default();
        let mut scans = |count: usize| -> Vec<usize> {
            (0..count).filter(|_| attempts.is_due(false)).collect()
        };
        let pause = PAUSE as usize;
        let expected = [0, 1, 2, 3 + pause, 4 + 2 * pause];
        assert_eq!(scans(5 + 2 * pause), expected);
    }

    #[test]
    fn tells_once_until_it_worked() {
        let mut attempts = Attempts::default();
        let mut news = |scans: usize| {
            let failed = (0..scans).filter(|_| attempts.is_due(false) && attempts.is_news());
            failed.count()
        };
        assert_eq!(news(2), 0);
        assert_eq!(news(1), 1);
        assert_eq!(news(100), 0);
        assert!(!attempts.is_due(true));
        let mut again = |scans: usize| {
            let failed = (0..scans).filter(|_| attempts.is_due(false) && attempts.is_news());
            failed.count()
        };
        assert_eq!(again(100), 1);
    }
}
