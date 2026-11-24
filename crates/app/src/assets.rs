use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub const LOCK_ICON: &str = "icons/lock.svg";

const LOCK_SVG: &[u8] = include_bytes!("../assets/lock.svg");

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOCK_ICON {
            return Ok(Some(Cow::Borrowed(LOCK_SVG)));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit_assets::Assets.list(path)
    }
}
