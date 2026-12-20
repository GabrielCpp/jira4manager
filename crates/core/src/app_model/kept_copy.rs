use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jira_api::JiraError;

use super::{AppModel, Cmd, CopyDeleteBanner, Msg, PendingSignOut, Place};
use crate::copy;
use crate::snapshot::{CoreEvent, MessageKind, SettingsTarget};
use crate::state::kept_copy::{
    Answer, FolderJudge, Judged, Keeping, KeptCopy, Picked, Step, Story, shown_path,
};

impl AppModel {
    fn live_epoch(&self) -> Option<u64> {
        (self.place == Place::Main && !self.signing_out && self.sign_out_prompt.is_none())
            .then_some(self.epoch)
    }

    pub(super) fn ask_for_folder(&mut self, opener: SettingsTarget) -> Vec<Cmd> {
        self.open_folder_picker(opener, KeptCopy::press)
    }

    pub(super) fn choose_folder_while_on(&mut self) -> Vec<Cmd> {
        self.open_folder_picker(SettingsTarget::Choose, KeptCopy::choose_folder)
    }

    fn open_folder_picker(
        &mut self,
        opener: SettingsTarget,
        begin: fn(&mut KeptCopy, u64, u64) -> bool,
    ) -> Vec<Cmd> {
        let epoch = self.epoch;
        let next = self.pick_serial + 1;
        let Some(pane) = &mut self.settings else {
            return Vec::new();
        };
        if !begin(&mut self.kept_copy, epoch, next) {
            return Vec::new();
        }
        self.pick_serial = next;
        pane.refusal = None;
        pane.asked = Some(opener);
        vec![Cmd::Notify(CoreEvent::PickFolder { serial: next })]
    }

    pub(super) fn turn_off_copy(&mut self) -> Vec<Cmd> {
        let Some(pane) = &mut self.settings else {
            return Vec::new();
        };
        let next = self.delete_serial + 1;
        let Some((folder, site)) = self.kept_copy.turn_off(next) else {
            return Vec::new();
        };
        pane.asked = Some(SettingsTarget::Keep);
        self.start_copy_delete(next, folder, site)
    }

    fn start_copy_delete(&mut self, next: u64, folder: PathBuf, site: String) -> Vec<Cmd> {
        self.delete_serial = next;
        self.active_delete = Some(next);
        self.copy_delete_banner = None;
        if let Some(pane) = &mut self.settings {
            pane.refusal = None;
        }
        let mut cmds = self.save_copy_config();
        cmds.push(Cmd::DeleteCopy {
            serial: next,
            folder,
            site,
            keep: None,
        });
        cmds
    }

    pub(super) fn folder_picked(&mut self, serial: u64, folder: Option<PathBuf>) -> Vec<Cmd> {
        match self.kept_copy.picked(self.live_epoch(), serial, folder) {
            Picked::Judge(folder) => match &self.session {
                Some(session) => {
                    let current = self
                        .kept_copy
                        .keeping()
                        .map(|keeping| keeping.folder().to_path_buf());
                    vec![Cmd::JudgeFolder {
                        epoch: self.epoch,
                        folder,
                        site: session.site.as_str().to_owned(),
                        current,
                    }]
                }
                None => Vec::new(),
            },
            Picked::Cancelled => {
                self.answer_focus(SettingsTarget::Keep);
                Vec::new()
            }
            Picked::CancelledMove | Picked::SameFolder => {
                self.answer_focus(SettingsTarget::Choose);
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
                outcome,
            } => self.folder_judged(epoch, folder, outcome),
            Msg::CopyWritten { serial, outcomes } => {
                let Some(keeping) = self.kept_serial(serial) else {
                    return Vec::new();
                };
                let steps = keeping.written(&outcomes);
                self.copy_steps(steps)
            }
            Msg::CopyDeleted {
                serial,
                folder,
                failed,
            } => self.copy_deleted(serial, &folder, failed),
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

    pub(super) fn delete_copy_and_sign_out(&mut self) -> Vec<Cmd> {
        if self.place != Place::Main || self.signing_out {
            return Vec::new();
        }
        if self
            .sign_out_prompt
            .as_ref()
            .is_none_or(|prompt| prompt.deleting.is_some())
        {
            return Vec::new();
        }
        let next = self.delete_serial + 1;
        let Some((folder, site)) = self.kept_copy.turn_off_for_sign_out(next) else {
            return Vec::new();
        };
        if let Some(prompt) = &mut self.sign_out_prompt {
            prompt.deleting = Some(next);
        }
        self.start_copy_delete(next, folder, site)
    }

    pub(super) fn finish_sign_out_copy(&mut self, pending: Option<PendingSignOut>) -> Vec<Cmd> {
        match pending {
            Some(PendingSignOut::Keep) => {
                self.kept_copy.turn_off_keeping_files();
                self.save_copy_config()
            }
            Some(PendingSignOut::DeleteWithBanner(banner)) => {
                if let Some(banner) = banner {
                    self.copy_delete_banner = Some(banner);
                }
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    fn next_delete_banner(&mut self, folder: &Path, failed: usize) -> Option<CopyDeleteBanner> {
        if failed == 0 {
            return None;
        }
        self.banner_serial += 1;
        let shown = shown_path(folder, self.home.as_deref());
        Some(CopyDeleteBanner {
            serial: self.banner_serial,
            text: copy::copy_not_deleted(failed, &shown),
        })
    }

    fn copy_deleted(&mut self, serial: u64, folder: &Path, failed: usize) -> Vec<Cmd> {
        if self.place == Place::Main
            && self
                .sign_out_prompt
                .as_ref()
                .and_then(|prompt| prompt.deleting)
                == Some(serial)
        {
            self.kept_copy.deleted(serial);
            self.active_delete = None;
            self.sign_out_prompt = None;
            let banner = self.next_delete_banner(folder, failed);
            return self.begin_sign_out(Some(PendingSignOut::DeleteWithBanner(banner)));
        }
        let settled_turn_off = self.kept_copy.deleted(serial);
        if self.place == Place::Main && settled_turn_off {
            self.answer_focus(SettingsTarget::Keep);
        }
        if self.active_delete == Some(serial) {
            self.active_delete = None;
            if let Some(banner) = self.next_delete_banner(folder, failed) {
                self.copy_delete_banner = Some(banner);
            }
        }
        Vec::new()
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
        result: Result<HashMap<String, Story>, JiraError>,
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

    fn folder_judged(&mut self, epoch: u64, folder: PathBuf, outcome: FolderJudge) -> Vec<Cmd> {
        let live = self.live_epoch();
        match self.kept_copy.judged(live, epoch, &folder, outcome) {
            Judged::TurnOn => self.turn_on(folder),
            Judged::MoveFrom {
                folder: old_folder,
                site: old_site,
            } => self.move_copy(old_folder, old_site, folder),
            Judged::SameFolder => {
                self.answer_focus(SettingsTarget::Choose);
                Vec::new()
            }
            Judged::Refused => {
                if let Some(opener) = self.take_asked() {
                    self.refuse_folder(&folder);
                    self.focus_setting(opener);
                }
                Vec::new()
            }
            Judged::Dropped => Vec::new(),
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

    fn save_copy_config(&self) -> Vec<Cmd> {
        let project = self
            .current
            .clone()
            .or_else(|| self.restore_project.clone());
        self.saved_config(project)
            .map(Cmd::SaveConfig)
            .into_iter()
            .collect()
    }

    fn start_keeping(
        &mut self,
        folder: PathBuf,
        target: SettingsTarget,
        answer: Answer,
        delete_old: Option<(PathBuf, String)>,
    ) -> Vec<Cmd> {
        let Some(site) = self
            .session
            .as_ref()
            .map(|session| session.site.as_str().to_owned())
        else {
            return Vec::new();
        };
        self.copy_delete_banner = None;
        self.active_delete = None;
        self.copy_serial += 1;
        self.kept_copy = KeptCopy::On(Box::new(Keeping::new(
            self.copy_serial,
            folder.clone(),
            site,
            true,
        )));
        self.answer_focus(target);
        let mut cmds = self.save_copy_config();
        if let Some((old_folder, old_site)) = delete_old {
            self.delete_serial += 1;
            let serial = self.delete_serial;
            self.active_delete = Some(serial);
            cmds.push(Cmd::DeleteCopy {
                serial,
                folder: old_folder,
                site: old_site,
                keep: Some(folder),
            });
        }
        if let Some(keeping) = self.kept_copy.keeping_mut() {
            let steps = keeping.shown(answer);
            cmds.extend(self.copy_steps(steps));
        }
        cmds
    }

    fn turn_on(&mut self, folder: PathBuf) -> Vec<Cmd> {
        let answer = self.view_answer();
        self.start_keeping(folder, SettingsTarget::Keep, answer, None)
    }

    fn move_copy(
        &mut self,
        old_folder: PathBuf,
        old_site: String,
        new_folder: PathBuf,
    ) -> Vec<Cmd> {
        self.start_keeping(
            new_folder,
            SettingsTarget::Choose,
            Answer::default(),
            Some((old_folder, old_site)),
        )
    }
}
