use std::path::{Path, PathBuf};

use jira_api::JiraError;

use super::{AppModel, Cmd, Msg, Place};
use crate::copy;
use crate::copy_folder::Verdict;
use crate::snapshot::{CoreEvent, MessageKind, SettingsTarget};
use crate::state::copy_file::{epic_file, index_file};
use crate::state::kept_copy::{KeptCopy, OwedIndex, Picked, shown_path};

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
            Msg::CopyWritten { serial } => {
                if let Some(owed) = self
                    .owed_index
                    .as_mut()
                    .filter(|owed| owed.serial == serial)
                {
                    owed.files_written();
                }
                self.write_owed_index()
            }
            Msg::EpicsRanked {
                epoch: _,
                serial,
                result,
            } => self.epics_ranked(serial, result),
            _ => Vec::new(),
        }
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
        self.kept_copy = KeptCopy::On {
            folder: folder.clone(),
            site: site.clone(),
        };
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
        let (rows, type_ids) = self.listed_epics();
        let files: Vec<_> = rows
            .iter()
            .filter_map(|row| epic_file(row, &site))
            .collect();
        self.copy_serial += 1;
        let serial = self.copy_serial;
        if files.is_empty() {
            cmds.push(Cmd::WriteCopy {
                serial,
                folder,
                files: vec![index_file(&rows, &site)],
                site,
            });
            return cmds;
        }
        let keys = rows.iter().map(|row| row.key.clone()).collect();
        let owed = OwedIndex::new(serial, folder.clone(), site.clone(), rows);
        let needs_ranks = owed.needs_ranks();
        self.owed_index = Some(owed);
        cmds.push(Cmd::WriteCopy {
            serial,
            folder,
            site,
            files,
        });
        if let Some(project) = self.current.clone().filter(|_| needs_ranks) {
            cmds.push(Cmd::RankEpics {
                epoch: self.epoch,
                serial,
                project,
                type_ids,
                keys,
            });
        }
        cmds
    }

    pub(super) fn epics_ranked(
        &mut self,
        serial: u64,
        result: Result<Vec<String>, JiraError>,
    ) -> Vec<Cmd> {
        let Some(owed) = self
            .owed_index
            .as_mut()
            .filter(|owed| owed.serial == serial)
        else {
            return Vec::new();
        };
        let mut cmds = Vec::new();
        match result {
            Ok(ranks) => owed.ranked(ranks),
            Err(error) => {
                tracing::warn!(%error, "the rank order of the epics was not read");
                owed.ranked(Vec::new());
                cmds = self.toast(copy::INDEX_NOT_RANKED, MessageKind::Failure);
            }
        }
        cmds.extend(self.write_owed_index());
        cmds
    }

    fn write_owed_index(&mut self) -> Vec<Cmd> {
        let Some(owed) = self.owed_index.take_if(|owed| owed.ready()) else {
            return Vec::new();
        };
        let (serial, folder, site, index) = owed.into_write();
        vec![Cmd::WriteCopy {
            serial,
            folder,
            site,
            files: vec![index],
        }]
    }
}
