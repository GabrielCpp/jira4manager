use std::path::PathBuf;

use gpui::{App, PathPromptOptions, Task};

pub trait FolderPicker: Send + Sync {
    fn pick(&self, cx: &mut App) -> Task<Option<PathBuf>>;
}

pub struct SystemPicker;

impl FolderPicker for SystemPicker {
    fn pick(&self, cx: &mut App) -> Task<Option<PathBuf>> {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.background_executor().spawn(async move {
            match answer.await {
                Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "the folder dialog did not open");
                    None
                }
                Err(error) => {
                    tracing::warn!(%error, "the folder dialog closed with no answer");
                    None
                }
            }
        })
    }
}

pub struct PipePicker {
    path: PathBuf,
}

impl PipePicker {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl FolderPicker for PipePicker {
    fn pick(&self, cx: &mut App) -> Task<Option<PathBuf>> {
        let path = self.path.clone();
        let (sender, answer) = async_channel::bounded(1);
        std::thread::spawn(move || sender.send_blocking(std::fs::read(path)));
        cx.background_executor().spawn(async move {
            match answer.recv().await {
                Ok(Ok(bytes)) => chosen(bytes),
                Ok(Err(error)) => {
                    tracing::warn!(%error, "the folder picker pipe cannot be read");
                    None
                }
                Err(error) => {
                    tracing::warn!(%error, "the folder picker pipe gave no answer");
                    None
                }
            }
        })
    }
}

fn chosen(bytes: Vec<u8>) -> Option<PathBuf> {
    if bytes.is_empty() {
        return None;
    }
    match String::from_utf8(bytes) {
        Ok(path) => Some(PathBuf::from(path)),
        Err(error) => {
            tracing::warn!(%error, "the folder picker pipe gave a path that is not UTF-8");
            None
        }
    }
}
