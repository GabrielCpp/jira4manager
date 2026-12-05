use std::borrow::Cow;
use std::sync::Arc;

use gpui::{AssetSource, DevicePixels, Result, SharedString, SvgRenderer, SvgSize, size};
use gpui_kit_assets::IconName;
use image::RgbaImage;

gpui_kit_assets::icon_assets!(ExtraIcons, [Lock]);

pub const APP_ICON_PATH: &str = "icons/app.svg";
pub const APP_ICON_SVG: &[u8] = include_bytes!("../../../assets/icon.svg");
const WINDOW_ICON_SIZE: i32 = 128;

#[must_use]
pub fn lock_icon() -> SharedString {
    IconName::Lock.path()
}

#[must_use]
pub fn window_icon() -> Option<Arc<RgbaImage>> {
    let renderer = SvgRenderer::new(Arc::new(AppAssets));
    let parsed = renderer.parse_svg(APP_ICON_SVG).ok()?;
    let target = size(
        DevicePixels(WINDOW_ICON_SIZE),
        DevicePixels(WINDOW_ICON_SIZE),
    );
    let frame = renderer
        .render_parsed(&parsed, SvgSize::ExactSize(target))
        .ok()?;
    let mut pixels = frame.as_bytes(0)?.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let bounds = frame.size(0);
    let width = u32::try_from(bounds.width.0).ok()?;
    let height = u32::try_from(bounds.height.0).ok()?;
    RgbaImage::from_raw(width, height, pixels).map(Arc::new)
}

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == APP_ICON_PATH {
            return Ok(Some(Cow::Borrowed(APP_ICON_SVG)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit_assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        if path.is_empty() || APP_ICON_PATH.starts_with(path) {
            paths.push(SharedString::from(APP_ICON_PATH));
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AssetSource as _, SharedString};

    use super::{APP_ICON_PATH, APP_ICON_SVG, AppAssets, window_icon};

    #[test]
    fn app_icon_is_bundled_and_listed() {
        let loaded = AppAssets.load(APP_ICON_PATH).ok().flatten();
        assert_eq!(loaded.as_deref(), Some(APP_ICON_SVG));

        let listed = AppAssets.list("icons").unwrap_or_default();
        assert!(listed.contains(&SharedString::from(APP_ICON_PATH)));
    }

    #[test]
    fn window_icon_rasterizes_the_svg_in_rgba_order() {
        let Some(icon) = window_icon() else {
            panic!("the bundled app icon did not rasterize");
        };
        assert_eq!(icon.dimensions(), (128, 128));
        assert_eq!(icon.get_pixel(0, 0).0[3], 0);

        let center = icon.get_pixel(64, 60).0;
        assert_eq!(center[3], 255);
        assert!(
            center[2] > center[0] && center[2] > center[1],
            "expected indigo center pixel in RGBA order, got {center:?}"
        );
    }
}
