use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jira_api::JiraError;

use super::{AppModel, Cmd, Msg, Place};
use crate::copy;
use crate::copy_folder::Verdict;
use crate::snapshot::{CoreEvent, MessageKind, SettingsTarget};
use crate::state::kept_copy::{Keeping, KeptCopy, Picked, Step, shown_path};

impl AppModel {
    fn live_epoch(&self) -> Option<u64> {
        (self.place == Place::Main).then_some(self.epoch)
    }

    pub(super) fn ask_for_folder(&mut self, opener: SettingsTarget) -> Vec<Cmd> {
        let epoch = self.epoch;
        let Some(pane) = &mut self.settings else {
            return Vec::new();
        };
        if !self.kept_copy.press(epoch) {
            return Vec::new();
        }
        pane.refusal = None;
        pane.asked = Some(opener);
        vec![Cmd::Notify(CoreEvent::PickFolder)]
    }

    pub(super) fn folder_picked(&mut self, folder: Option<PathBuf>) -> Vec<Cmd> {
        match self.kept_copy.picked(self.live_epoch(), folder) {
            Picked::Judge(folder) => match &self.session {
                Some(session) => vec![Cmd::JudgeFolder {
                    epoch: self.epoch,
                    folder,
                    site: session.site.as_str().to_owned(),
                }],
                None => Vec::new(),
            },
            Picked::Cancelled => {
                self.answer_focus(SettingsTarget::Keep);
                Vec::new()
            }
            Picked::Dropped => Vec::new(),
        }
    }

    pub(super) fn copy_answered(&mut self, answer: Msg) -> Vec<Cmd> {
        match answer {
            Msg::FolderJudged {
                epoch,
                folder,
                verdict,
            } => self.folder_judged(epoch, folder, verdict),
            Msg::CopyWritten { serial, outcomes } => {
                let Some(keeping) = self.kept_serial(serial) else {
                    return Vec::new();
                };
                let steps = keeping.written(&outcomes);
                self.copy_steps(steps)
            }
            Msg::EpicsRanked {
                epoch: _,
                serial,
                result,
            } => self.epics_ranked(serial, result),
            Msg::StoriesRead {
                epoch: _,
                serial,
                answer,
                result,
            } => self.stories_read(serial, answer, result),
            _ => Vec::new(),
        }
    }

    fn kept_serial(&mut self, serial: u64) -> Option<&mut Keeping> {
        self.kept_copy
            .keeping_mut()
            .filter(|keeping| keeping.serial() == serial)
    }

    pub(super) fn epics_ranked(
        &mut self,
        serial: u64,
        result: Result<Vec<String>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(keeping) = self.kept_serial(serial) else {
            return Vec::new();
        };
        let steps = keeping.ranked(result.ok());
        self.copy_steps(steps)
    }

    pub(super) fn stories_read(
        &mut self,
        serial: u64,
        answer: u64,
        result: Result<HashMap<String, Option<String>>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(keeping) = self.kept_serial(serial) else {
            return Vec::new();
        };
        let steps = keeping.stories_read(answer, result.ok());
        self.copy_steps(steps)
    }

    pub(super) fn copy_steps(&mut self, steps: Vec<Step>) -> Vec<Cmd> {
        let Some(keeping) = self.kept_copy.keeping() else {
            return Vec::new();
        };
        let (serial, folder, site) = (
            keeping.serial(),
            keeping.folder().to_path_buf(),
            keeping.site().to_owned(),
        );
        let epoch = self.epoch;
        let mut cmds = Vec::new();
        for step in steps {
            match step {
                Step::Write { files } => cmds.push(Cmd::WriteCopy {
                    serial,
                    folder: folder.clone(),
                    site: site.clone(),
                    files,
                }),
                Step::Rank { lists } => cmds.push(Cmd::RankEpics {
                    epoch,
                    serial,
                    lists,
                }),
                Step::ReadStories { answer, keys } => cmds.push(Cmd::ReadStories {
                    epoch,
                    serial,
                    answer,
                    keys,
                }),
                Step::IndexNotRanked => {
                    cmds.extend(self.toast(copy::INDEX_NOT_RANKED, MessageKind::Failure));
                }
            }
        }
        cmds
    }

    fn folder_judged(&mut self, epoch: u64, folder: PathBuf, verdict: Verdict) -> Vec<Cmd> {
        let live = self.live_epoch();
        if !self.kept_copy.judged(live, epoch, &folder) {
            return Vec::new();
        }
        match verdict {
            Verdict::Accepted => self.turn_on(folder),
            Verdict::Refused => {
                if let Some(opener) = self.take_asked() {
                    self.refuse_folder(&folder);
                    self.focus_setting(opener);
                }
                Vec::new()
            }
        }
    }

    fn answer_focus(&mut self, target: SettingsTarget) {
        if self.take_asked().is_some() {
            self.focus_setting(target);
        }
    }

    fn refuse_folder(&mut self, folder: &Path) {
        let shown = shown_path(folder, self.home.as_deref());
        if let Some(pane) = &mut self.settings {
            pane.refusal = Some(copy::pick_an_empty_folder(&shown));
        }
    }

    fn turn_on(&mut self, folder: PathBuf) -> Vec<Cmd> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let site = session.site.as_str().to_owned();
        self.copy_serial += 1;
        self.kept_copy = KeptCopy::On(Box::new(Keeping::new(self.copy_serial, folder, site, true)));
        self.answer_focus(SettingsTarget::Keep);
        let project = self
            .current
            .clone()
            .or_else(|| self.restore_project.clone());
        let mut cmds: Vec<Cmd> = self
            .saved_config(project)
            .map(Cmd::SaveConfig)
            .into_iter()
            .collect();
        let answer = self.view_answer();
        if let Some(keeping) = self.kept_copy.keeping_mut() {
            let steps = keeping.shown(answer);
            cmds.extend(self.copy_steps(steps));
        }
        cmds
    }
}
