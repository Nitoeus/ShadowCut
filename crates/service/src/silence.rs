use std::collections::HashSet;

/// Notices chosen apps that run but made no sound in a clip. Each one is only
/// told once, until it is heard again.
#[derive(Default)]
pub struct Silence {
    told: HashSet<String>,
}

impl Silence {
    /// `apps` come with whether they were heard, `running` is lowercase.
    pub fn news(&mut self, apps: &[(&str, bool)], running: &HashSet<String>) -> Vec<String> {
        let mut news = Vec::new();
        for &(app, was_heard) in apps {
            if was_heard {
                self.told.remove(app);
            } else if running.contains(&app.to_lowercase()) && self.told.insert(app.to_owned()) {
                news.push(app.to_owned());
            }
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_once_until_the_app_is_heard() {
        let mut silence = Silence::default();
        let running = HashSet::from(["discord".to_owned()]);
        let apps = [("Discord", false), ("Spotify", false)];
        assert_eq!(silence.news(&apps, &running), ["Discord"]);
        assert!(silence.news(&apps, &running).is_empty());
        assert!(silence.news(&[("Discord", true)], &running).is_empty());
        assert_eq!(silence.news(&apps, &running), ["Discord"]);
    }
}
