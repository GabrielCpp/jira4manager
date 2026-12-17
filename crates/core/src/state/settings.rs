use crate::snapshot::{SettingsFocus, SettingsTarget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsPane {
    pub refusal: Option<String>,
    pub focus: SettingsFocus,
    pub asked: Option<SettingsTarget>,
}
