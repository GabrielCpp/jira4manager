use std::collections::{HashMap, VecDeque};

use crate::commands::{CommandId, IssueAct};
use crate::snapshot::{PaletteContext, PaletteMode};
use crate::state::go_to_issue::{Lookup, Search};
use crate::state::pause::Pause;

const KEPT: usize = 5;

#[derive(Debug, Clone)]
pub struct Palette {
    pub mode: PaletteMode,
    pub text: String,
    pub highlight: Option<String>,
    pub context: PaletteContext,
    pub revision: u64,
    pub lookups: HashMap<String, Lookup>,
    pub queued: Option<String>,
    pub search: Search,
    pub pause: Pause,
}

impl Palette {
    #[must_use]
    pub fn opened(mode: PaletteMode, context: PaletteContext, revision: u64) -> Self {
        Self {
            mode,
            text: String::new(),
            highlight: None,
            context,
            revision,
            lookups: HashMap::new(),
            queued: None,
            search: Search::Idle,
            pause: Pause::default(),
        }
    }

    pub fn switch(&mut self, mode: PaletteMode, revision: u64) {
        self.mode = mode;
        self.revision = revision;
        self.text.clear();
        self.highlight = None;
        self.lookups.clear();
        self.queued = None;
        self.search = Search::Idle;
        self.pause.stop();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPick {
    pub generation: u64,
    pub act: IssueAct,
}

#[derive(Debug, Default)]
pub struct Recent {
    ids: VecDeque<CommandId>,
}

impl Recent {
    pub fn push(&mut self, command: CommandId) {
        self.ids.retain(|held| *held != command);
        self.ids.push_front(command);
        self.ids.truncate(KEPT);
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }

    pub fn ids(&self) -> impl Iterator<Item = CommandId> + '_ {
        self.ids.iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(recent: &Recent) -> Vec<&'static str> {
        recent.ids().map(CommandId::id).collect()
    }

    #[test]
    fn the_newest_command_is_first_and_a_repeat_moves_up_without_a_copy() {
        let mut recent = Recent::default();
        recent.push(CommandId::ShowDone);
        recent.push(CommandId::GoEpics);
        assert_eq!(held(&recent), ["go-epics", "show-done"]);
        recent.push(CommandId::ShowDone);
        assert_eq!(held(&recent), ["show-done", "go-epics"]);
    }

    #[test]
    fn it_keeps_the_five_newest_and_clears() {
        let mut recent = Recent::default();
        for command in &CommandId::ALL[..6] {
            recent.push(*command);
        }
        assert_eq!(recent.ids().count(), 5);
        assert_eq!(recent.ids().last(), Some(CommandId::GoIssues));
        recent.clear();
        assert_eq!(recent.ids().count(), 0);
    }
}
