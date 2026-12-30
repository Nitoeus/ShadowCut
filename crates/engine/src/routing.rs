use std::collections::{HashMap, HashSet};

use shadowcut_audio::AudioApp;

/// Which applications belong to a track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppFilter {
    /// Apps that were seen in full screen.
    Game,
    /// Apps with one of these program names.
    Named(Vec<String>),
    /// Everything that no other track wants.
    Others,
}

/// Where the sound of an application goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Track(usize),
    /// Not even on the track for all others.
    Nowhere,
}

/// Assigns applications to tracks.
#[derive(Debug, Default)]
pub(crate) struct AppRules {
    places: Vec<(Place, AppFilter)>,
    /// Names of apps that were in full screen since the session started.
    games: HashSet<String>,
}

impl AppRules {
    pub fn new(tracks: Vec<(usize, AppFilter)>, left_out: Vec<AppFilter>) -> Self {
        let tracks = tracks.into_iter();
        let tracks = tracks.map(|(track, filter)| (Place::Track(track), filter));
        let left_out = left_out.into_iter().map(|filter| (Place::Nowhere, filter));
        Self {
            places: tracks.chain(left_out).collect(),
            games: HashSet::new(),
        }
    }

    /// Whether no application is recorded at all.
    pub fn is_empty(&self) -> bool {
        let mut places = self.places.iter();
        places.all(|(place, _)| *place == Place::Nowhere)
    }

    /// Remembers a game, so its sound stays on its track after switching windows.
    /// Returns whether it is a new one.
    pub fn note_game(&mut self, name: &str) -> bool {
        self.games.insert(name.to_lowercase())
    }

    /// A name chosen by the user wins over the automatic game detection.
    fn place_of(&self, app: &AudioApp) -> Option<Place> {
        let name = app.name.to_lowercase();
        let find = |wanted: &dyn Fn(&AppFilter) -> bool| {
            self.places
                .iter()
                .find(|(_, filter)| wanted(filter))
                .map(|(place, _)| *place)
        };
        find(&|filter| {
            matches!(filter, AppFilter::Named(names)
                if names.iter().any(|known| known.to_lowercase() == name))
        })
        .or_else(|| {
            self.games
                .contains(&name)
                .then(|| find(&|filter| *filter == AppFilter::Game))
                .flatten()
        })
        .or_else(|| find(&|filter| *filter == AppFilter::Others))
    }

    /// Decides which processes to record, and on which track.
    ///
    /// Windows always records a process together with all processes it started.
    /// A launcher such as Steam would therefore bring its game's sound along, so
    /// a process is left out if one of its descendants belongs to another track,
    /// or to none.
    pub fn plan(&self, apps: &[AudioApp], parents: &HashMap<u32, u32>) -> HashMap<u32, usize> {
        let places: HashMap<u32, Place> = apps
            .iter()
            .filter_map(|app| Some((app.process_id, self.place_of(app)?)))
            .collect();
        let mixed: HashSet<u32> = places
            .iter()
            .flat_map(|(&process, &place)| {
                let places = &places;
                ancestors(process, parents)
                    .filter(move |ancestor| places.get(ancestor).is_some_and(|&p| p != place))
            })
            .collect();
        places
            .iter()
            .filter(|(process, _)| !mixed.contains(process))
            .filter(|(process, _)| {
                // Already part of the sound of a process that started this one.
                !ancestors(**process, parents)
                    .any(|ancestor| places.contains_key(&ancestor) && !mixed.contains(&ancestor))
            })
            .filter_map(|(&process, &place)| match place {
                Place::Track(track) => Some((process, track)),
                Place::Nowhere => None,
            })
            .collect()
    }
}

fn ancestors(process: u32, parents: &HashMap<u32, u32>) -> impl Iterator<Item = u32> {
    /// Windows reuses process numbers, which can turn the chain into a loop.
    const DEEPEST: usize = 32;
    std::iter::successors(parents.get(&process).copied(), |id| {
        parents.get(id).copied()
    })
    .take(DEEPEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: usize = 1;
    const CHAT: usize = 2;
    const OTHER: usize = 3;

    fn rules() -> AppRules {
        let tracks = vec![
            (GAME, AppFilter::Game),
            (CHAT, AppFilter::Named(vec!["Discord".to_owned()])),
            (OTHER, AppFilter::Others),
        ];
        let mut rules = AppRules::new(tracks, Vec::new());
        rules.note_game("Game");
        rules
    }

    fn plan(apps: &[(u32, &str)], parents: &[(u32, u32)]) -> Vec<(u32, usize)> {
        plan_with(&rules(), apps, parents)
    }

    fn plan_with(
        rules: &AppRules,
        apps: &[(u32, &str)],
        parents: &[(u32, u32)],
    ) -> Vec<(u32, usize)> {
        let apps: Vec<_> = apps
            .iter()
            .map(|&(process_id, name)| AudioApp {
                process_id,
                name: name.to_owned(),
            })
            .collect();
        let mut plan: Vec<_> = rules
            .plan(&apps, &parents.iter().copied().collect())
            .into_iter()
            .collect();
        plan.sort_unstable();
        plan
    }

    #[test]
    fn gives_each_app_its_track() {
        let apps = [(10, "game"), (20, "discord"), (30, "brave")];
        assert_eq!(plan(&apps, &[]), [(10, GAME), (20, CHAT), (30, OTHER)]);
    }

    #[test]
    fn prefers_the_users_choice_over_game_detection() {
        let mut rules = rules();
        rules.note_game("Discord");
        let app = AudioApp {
            process_id: 1,
            name: "Discord".to_owned(),
        };
        assert_eq!(rules.place_of(&app), Some(Place::Track(CHAT)));
    }

    #[test]
    fn keeps_a_game_out_of_its_launchers_track() {
        let apps = [(1, "steam"), (2, "steamwebhelper"), (3, "Game")];
        let parents = [(2, 1), (3, 1)];
        assert_eq!(plan(&apps, &parents), [(2, OTHER), (3, GAME)]);
    }

    #[test]
    fn records_a_process_family_once() {
        let apps = [(1, "steam"), (2, "steamwebhelper")];
        assert_eq!(plan(&apps, &[(2, 9), (9, 1)]), [(1, OTHER)]);
    }

    #[test]
    fn survives_a_loop_of_reused_process_numbers() {
        let apps = [(1, "a"), (2, "b")];
        assert!(plan(&apps, &[(1, 2), (2, 1)]).is_empty());
    }

    #[test]
    fn what_is_switched_off_joins_no_other_track() {
        let chat = AppFilter::Named(vec!["Discord".to_owned()]);
        let left_out = vec![AppFilter::Game, chat];
        let mut rules = AppRules::new(vec![(OTHER, AppFilter::Others)], left_out);
        rules.note_game("Game");
        // The sound of Steam would contain the one of the game.
        let apps = [(1, "steam"), (2, "Game"), (3, "discord"), (4, "brave")];
        assert_eq!(plan_with(&rules, &apps, &[(2, 1)]), [(4, OTHER)]);
        assert!(!rules.is_empty());
        assert!(AppRules::new(Vec::new(), vec![AppFilter::Game]).is_empty());
    }

    #[test]
    fn leaves_out_apps_without_a_track() {
        let rules = AppRules::new(vec![(GAME, AppFilter::Game)], Vec::new());
        let app = AudioApp {
            process_id: 1,
            name: "brave".to_owned(),
        };
        assert!(rules.plan(&[app], &HashMap::new()).is_empty());
    }
}
