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
        if let Intent::FolderPicked { folder } = intent {
            return self.folder_picked(folder);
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
            Intent::PressKeepCopy => self.ask_for_folder(SettingsTarget::Keep),
            Intent::ChooseFolder => self.ask_for_folder(SettingsTarget::Choose),
            _ => Vec::new(),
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
        let folder = match keeping {
            Some(keeping) => shown_path(keeping.folder(), self.home.as_deref()),
            None => copy::NO_FOLDER.to_owned(),
        };
        let write_failed = keeping
            .filter(|keeping| keeping.write_failed())
            .map(|_| copy::copy_not_written(&folder));
        Some(SettingsView {
            on: keeping.is_some(),
            busy: matches!(self.kept_copy, KeptCopy::Choosing { .. }),
            folder,
            write_failed,
            refusal: pane.refusal.clone(),
            focus: pane.focus,
        })
    }
}
