use std::path::PathBuf;

use shadowcut_editor::{ClipEdit, EditorError, Footage, History};

use crate::drafts::DraftStore;

/// What is being cut, and what was done with it so far.
#[derive(Clone)]
pub struct Project {
    pub footage: Footage,
    /// Decides which folder new files go to.
    pub game: String,
    pub history: History,
    /// The edit that needs no draft: nothing was changed yet, or a new file has
    /// everything.
    pub saved: Option<ClipEdit>,
    pub draft: DraftState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftState {
    None,
    /// There is a file with an older state of this edit.
    Stored,
    /// There is a file, but its clips were moved or changed. They may come back,
    /// so it is set aside before a newer draft is stored.
    Unusable,
}

impl Project {
    /// Opens a clip, and continues its draft if there is one.
    pub fn open(path: PathBuf, game: String) -> Result<Self, EditorError> {
        let draft = DraftStore::for_user().load(&path);
        let state = if draft.is_some() {
            DraftState::Unusable
        } else {
            DraftState::None
        };
        if let Some(draft) = draft.filter(|draft| draft.is_complete())
            && let Ok(footage) = Footage::reopen(&draft.clips(), draft.edit.places())
            && let Some(saved) = draft.edit.open(&footage)
        {
            // A single step back leads to the original clip.
            let original = footage.first_clip();
            let mut history = History::new(original.clone());
            history.change(|edit| *edit = saved);
            return Ok(Self {
                footage,
                game,
                history,
                saved: Some(original),
                draft: DraftState::Stored,
            });
        }
        let footage = Footage::read(&[path])?;
        let original = footage.unchanged();
        Ok(Self {
            footage,
            game,
            history: History::new(original.clone()),
            saved: Some(original),
            draft: state,
        })
    }

    /// Whether everything is in a file, so no draft is needed.
    pub fn is_saved(&self) -> bool {
        self.saved.as_ref() == Some(self.history.current())
    }
}
