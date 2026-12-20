use std::path::PathBuf;

use super::{AppModel, Cmd, Place};
use crate::copy;
use crate::snapshot::{Intent, SettingsFocus, SettingsTarget, SettingsView, ViewKind};
use crate::state::kept_copy::{KeptCopy, shown_path};
use crate::state::settings::SettingsPane;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ShownPlace {
    project: Option<String>,
    view: ViewKind,
    backlog: bool,
}

impl AppModel {
    pub fn set_home(&mut self, home: Option<PathBuf>) {
        self.home = home;
    }

    pub(super) fn settings_intent(&mut self, intent: Intent) -> Vec<Cmd> {
        if let Intent::FolderPicked { serial, folder } = intent {
            return self.folder_picked(serial, folder);
        }
        if self.place != Place::Main {
            return Vec::new();
        }
        match intent {
            Intent::OpenSettings => self.open_settings(),
            Intent::CloseSettings => {
                if self.settings.take().is_some() {
                    self.settings_return += 1;
                }
                Vec::new()
            }
            Intent::PressKeepCopy => {
                if self.signing_out {
                    return Vec::new();
                }
                self.act_on_copy(SettingsTarget::Keep, AppModel::turn_off_copy)
            }
            Intent::ChooseFolder => {
                if self.signing_out {
                    return Vec::new();
                }
                self.act_on_copy(SettingsTarget::Choose, AppModel::choose_folder_while_on)
            }
            _ => Vec::new(),
        }
    }

    fn act_on_copy(
        &mut self,
        off_opener: SettingsTarget,
        when_on: fn(&mut Self) -> Vec<Cmd>,
    ) -> Vec<Cmd> {
        match &self.kept_copy {
            KeptCopy::On(_) => when_on(self),
            KeptCopy::Off => self.ask_for_folder(off_opener),
            KeptCopy::Choosing { .. }
            | KeptCopy::Judging { .. }
            | KeptCopy::ChoosingOn { .. }
            | KeptCopy::JudgingOn { .. }
            | KeptCopy::Deleting { .. } => Vec::new(),
        }
    }

    fn open_settings(&mut self) -> Vec<Cmd> {
        if self.settings.is_some() {
            self.place_focus(SettingsTarget::Keep, true);
            return Vec::new();
        }
        let cmds = self.clear_detail();
        self.settings_serial += 1;
        self.settings = Some(SettingsPane {
            refusal: None,
            focus: SettingsFocus {
                serial: self.settings_serial,
                target: SettingsTarget::Keep,
                pressed: true,
            },
            asked: None,
        });
        cmds
    }

    pub(super) fn focus_setting(&mut self, target: SettingsTarget) {
        self.place_focus(target, false);
    }

    fn place_focus(&mut self, target: SettingsTarget, pressed: bool) {
        if let Some(pane) = &mut self.settings {
            self.settings_serial += 1;
            pane.focus = SettingsFocus {
                serial: self.settings_serial,
                target,
                pressed,
            };
        }
    }

    pub(super) fn take_asked(&mut self) -> Option<SettingsTarget> {
        self.settings.as_mut()?.asked.take()
    }

    pub(super) fn shown_place(&self) -> ShownPlace {
        ShownPlace {
            project: self.current.clone(),
            view: self.view,
            backlog: self.on_backlog(),
        }
    }

    pub(super) fn settle_settings(&mut self, before: &ShownPlace) {
        let left = before.project.is_some() && self.shown_place() != *before;
        if self.nav.is_some() || left {
            self.settings = None;
        }
    }

    pub(super) fn settings_view(&self) -> Option<SettingsView> {
        let pane = self.settings.as_ref()?;
        let keeping = self.kept_copy.keeping();
        let deleting = self.kept_copy.deleting_folder();
        let folder = match (keeping, deleting) {
            (Some(keeping), _) => shown_path(keeping.folder(), self.home.as_deref()),
            (None, Some(folder)) => shown_path(folder, self.home.as_deref()),
            (None, None) => copy::NO_FOLDER.to_owned(),
        };
        let write_failed = keeping
            .filter(|keeping| keeping.write_failed())
            .map(|_| copy::copy_not_written(&folder));
        let busy = match &self.kept_copy {
            KeptCopy::Choosing { .. } | KeptCopy::ChoosingOn { .. } => true,
            KeptCopy::Off
            | KeptCopy::Judging { .. }
            | KeptCopy::On(_)
            | KeptCopy::JudgingOn { .. }
            | KeptCopy::Deleting { .. } => false,
        };
        Some(SettingsView {
            on: keeping.is_some(),
            busy,
            deleting: deleting.is_some(),
            folder,
            write_failed,
            refusal: pane.refusal.clone(),
            focus: pane.focus,
        })
    }
}
