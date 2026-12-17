use std::path::PathBuf;
use std::sync::Arc;

use j4m_core::adapters::ConfigFile;
use j4m_core::adapters::DiskCopyFolder;
use j4m_core::adapters::HttpConnector;
use j4m_core::adapters::KeyringStore;
use j4m_core::adapters::TokioClock;
use j4m_core::{DebugOverrides, Ports};

use crate::folder_picker::{FolderPicker, PipePicker, SystemPicker};
use crate::opener::{Opener, SystemOpener};

#[must_use]
pub fn opener() -> Arc<dyn Opener> {
    Arc::new(SystemOpener)
}

#[must_use]
pub fn folder_picker(overrides: &DebugOverrides) -> Arc<dyn FolderPicker> {
    match &overrides.folder_picker {
        Some(path) => Arc::new(PipePicker::new(path.clone())),
        None => Arc::new(SystemPicker),
    }
}

#[must_use]
pub fn compose() -> Ports {
    let overrides = DebugOverrides::from_lookup(|name| std::env::var(name).ok());
    let config = ConfigFile::locate(&overrides)
        .unwrap_or_else(|| ConfigFile::in_dir(PathBuf::from(".").join(crate::APP_NAME)));
    Ports {
        connector: Arc::new(HttpConnector::new()),
        credentials: Arc::new(KeyringStore::new()),
        config: Arc::new(config),
        copy_folder: Arc::new(DiskCopyFolder::new()),
        clock: Arc::new(TokioClock),
        overrides,
    }
}
