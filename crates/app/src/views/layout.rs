use gpui::{
    Bounds, Pixels, SharedString, Size, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

use crate::views::sidebar;

pub const MIN_WINDOW: (f32, f32) = (640., 480.);
pub const LAUNCH_WINDOW: (f32, f32) = (1280., 800.);
pub const PANE_BESIDE_FROM: f32 = 1000.;
pub const SIDEBAR_DOCKED_FROM: f32 = 800.;
pub const LIST_MIN_WIDTH: f32 = 360.;
pub const PANE_MAX_WIDTH: f32 = 660.;
pub const PROPERTIES_BESIDE_FROM: f32 = 620.;
const TIME_FROM: f32 = 900.;
const LABELS_FROM: f32 = 800.;
const EPIC_FROM: f32 = 700.;
const KIND_FROM: f32 = 560.;
pub const BAR_MAX: f32 = 620.;
pub const BAR_INSET: f32 = 28.;
const HINT_FROM: f32 = 420.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Narrow,
    Medium,
    Wide,
}

impl Band {
    #[must_use]
    pub fn of(width: Pixels) -> Self {
        let width = f32::from(width);
        if width >= PANE_BESIDE_FROM {
            Self::Wide
        } else if width >= SIDEBAR_DOCKED_FROM {
            Self::Medium
        } else {
            Self::Narrow
        }
    }

    #[must_use]
    pub fn pane_beside(self) -> bool {
        self == Self::Wide
    }

    #[must_use]
    pub fn sidebar_docked(self) -> bool {
        self != Self::Narrow
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaneSpot {
    Closed,
    Beside { width: f32 },
    Covering { width: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Columns {
    Beside,
    Stacked,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub band: Band,
    pub pane: PaneSpot,
    pub list_width: f32,
    pub view_width: f32,
}

impl Layout {
    #[must_use]
    pub fn of(width: Pixels, pane_open: bool) -> Self {
        let band = Band::of(width);
        let width = f32::from(width);
        let view = if band.sidebar_docked() {
            (width - sidebar::WIDTH).max(0.)
        } else {
            width.max(0.)
        };
        let (pane, list_width) = match (pane_open, band.pane_beside()) {
            (false, _) => (PaneSpot::Closed, view),
            (true, true) => {
                let pane = PANE_MAX_WIDTH.min(view - LIST_MIN_WIDTH).max(0.);
                (PaneSpot::Beside { width: pane }, view - pane)
            }
            (true, false) => (PaneSpot::Covering { width: view }, view),
        };
        Self {
            band,
            pane,
            list_width,
            view_width: view,
        }
    }

    #[must_use]
    pub fn sidebar_docked(&self) -> bool {
        self.band.sidebar_docked()
    }

    #[must_use]
    pub fn covering(&self) -> bool {
        matches!(self.pane, PaneSpot::Covering { .. })
    }

    #[must_use]
    pub fn beside_width(&self) -> Option<f32> {
        match self.pane {
            PaneSpot::Beside { width } => Some(width),
            _ => None,
        }
    }

    #[must_use]
    pub fn columns(&self) -> Columns {
        match self.pane {
            PaneSpot::Beside { width } | PaneSpot::Covering { width }
                if width < PROPERTIES_BESIDE_FROM =>
            {
                Columns::Stacked
            }
            _ => Columns::Beside,
        }
    }

    #[must_use]
    pub fn row_fit(&self) -> RowFit {
        RowFit::of(self.list_width)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct RowFit {
    pub time: bool,
    pub labels: bool,
    pub percentage: bool,
    pub epic: bool,
    pub kind: bool,
    pub bar: bool,
}

impl RowFit {
    #[must_use]
    pub fn of(row_width: f32) -> Self {
        Self {
            time: row_width >= TIME_FROM,
            labels: row_width >= LABELS_FROM,
            percentage: row_width >= LABELS_FROM,
            epic: row_width >= EPIC_FROM,
            kind: row_width >= KIND_FROM,
            bar: row_width >= KIND_FROM,
        }
    }

    #[must_use]
    pub fn full() -> Self {
        Self::of(f32::MAX)
    }

    #[must_use]
    pub fn core(self) -> bool {
        !self.kind
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadFit {
    pub goal: bool,
    pub extras: bool,
}

impl HeadFit {
    #[must_use]
    pub fn of(row_width: f32) -> Self {
        Self {
            goal: row_width >= EPIC_FROM,
            extras: row_width >= KIND_FROM,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarFit {
    pub width: f32,
    pub hint: bool,
}

impl BarFit {
    #[must_use]
    pub fn of(list_width: f32) -> Self {
        let width = BAR_MAX.min(list_width - BAR_INSET).max(0.);
        Self {
            width,
            hint: width >= HINT_FROM,
        }
    }
}

#[must_use]
pub fn launch_size(work_area: Option<Size<Pixels>>) -> Size<Pixels> {
    let (width, height) = LAUNCH_WINDOW;
    let (min_width, min_height) = MIN_WINDOW;
    let (width, height) = match work_area {
        Some(area) => (
            width.min(f32::from(area.width)),
            height.min(f32::from(area.height)),
        ),
        None => (width, height),
    };
    size(px(width.max(min_width)), px(height.max(min_height)))
}

#[must_use]
pub fn window_options(bounds: Bounds<Pixels>) -> WindowOptions {
    let (min_width, min_height) = MIN_WINDOW;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(min_width), px(min_height))),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(crate::APP_NAME)),
            ..TitlebarOptions::default()
        }),
        app_id: Some(crate::APP_NAME.to_owned()),
        icon: crate::assets::window_icon(),
        ..WindowOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point, px, size};

    use super::{
        Band, BarFit, Columns, HeadFit, Layout, PaneSpot, RowFit, launch_size, window_options,
    };

    #[test]
    fn the_band_follows_the_width() {
        let bands: Vec<Band> = [639., 640., 799., 800., 999., 1000., 1440.]
            .into_iter()
            .map(|width| Band::of(px(width)))
            .collect();
        assert_eq!(
            bands,
            [
                Band::Narrow,
                Band::Narrow,
                Band::Narrow,
                Band::Medium,
                Band::Medium,
                Band::Wide,
                Band::Wide
            ]
        );
    }

    #[test]
    fn a_wide_window_puts_the_pane_beside_a_list_of_at_least_360() {
        let cases = [
            (1000., 400., 360.),
            (1260., 660., 360.),
            (1440., 660., 540.),
        ];
        for (width, pane, list) in cases {
            let layout = Layout::of(px(width), true);
            assert_eq!(layout.pane, PaneSpot::Beside { width: pane }, "{width}");
            assert!((layout.list_width - list).abs() < f32::EPSILON, "{width}");
        }
    }

    #[test]
    fn below_1000_the_pane_covers_the_view_area() {
        assert_eq!(
            Layout::of(px(999.), true).pane,
            PaneSpot::Covering { width: 759. }
        );
        assert_eq!(
            Layout::of(px(800.), true).pane,
            PaneSpot::Covering { width: 560. }
        );
        assert_eq!(
            Layout::of(px(720.), true).pane,
            PaneSpot::Covering { width: 720. }
        );
        assert!(!Layout::of(px(720.), true).sidebar_docked());
        assert!(Layout::of(px(800.), true).sidebar_docked());
    }

    #[test]
    fn a_pane_under_620_stacks_its_properties() {
        let columns = |width: f32| Layout::of(px(width), true).columns();
        assert_eq!(columns(1000.), Columns::Stacked);
        assert_eq!(columns(1260.), Columns::Beside);
        assert_eq!(columns(859.), Columns::Stacked);
        assert_eq!(columns(860.), Columns::Beside);
        assert_eq!(columns(640.), Columns::Beside);
    }

    #[test]
    fn a_row_drops_time_then_labels_then_epic_then_kind() {
        let fit = |width: f32| {
            let fit = RowFit::of(width);
            [fit.time, fit.labels, fit.epic, fit.kind]
        };
        assert_eq!(fit(900.), [true, true, true, true]);
        assert_eq!(fit(899.), [false, true, true, true]);
        assert_eq!(fit(799.), [false, false, true, true]);
        assert_eq!(fit(699.), [false, false, false, true]);
        assert_eq!(fit(559.), [false, false, false, false]);
        assert!(RowFit::of(559.).core());
        assert!(!RowFit::of(560.).core());
    }

    #[test]
    fn an_epics_row_drops_the_percentage_below_800_and_the_bar_below_560() {
        assert!(RowFit::of(800.).percentage);
        assert!(!RowFit::of(799.).percentage);
        assert!(RowFit::of(560.).bar);
        assert!(!RowFit::of(559.).bar);
    }

    #[test]
    fn the_launch_size_fits_the_work_area_and_never_goes_below_the_minimum() {
        let cases = [
            ((1920., 1040.), (1280., 800.)),
            ((1366., 728.), (1280., 728.)),
            ((1024., 728.), (1024., 728.)),
            ((600., 440.), (640., 480.)),
        ];
        for ((area_width, area_height), (width, height)) in cases {
            let area = size(px(area_width), px(area_height));
            assert_eq!(
                launch_size(Some(area)),
                size(px(width), px(height)),
                "{area_width}x{area_height}"
            );
        }
        assert_eq!(launch_size(None), size(px(1280.), px(800.)));
    }

    #[test]
    fn the_window_refuses_a_size_below_640_by_480() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.)));
        let options = window_options(bounds);
        assert_eq!(options.window_min_size, Some(size(px(640.), px(480.))));
        assert!(matches!(
            options.window_bounds,
            Some(gpui::WindowBounds::Windowed(opened)) if opened == bounds
        ));
    }

    #[test]
    fn the_window_sets_the_app_title_id_and_icon() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.)));
        let options = window_options(bounds);
        let title = options.titlebar.and_then(|bar| bar.title);
        assert_eq!(title.as_deref(), Some(crate::APP_NAME));
        assert_eq!(options.app_id.as_deref(), Some(crate::APP_NAME));
        assert_eq!(options.icon.map(|icon| icon.dimensions()), Some((128, 128)));
    }

    #[test]
    fn a_section_header_drops_the_goal_below_700_and_the_extras_below_560() {
        let fit = |width: f32| {
            let fit = HeadFit::of(width);
            [fit.goal, fit.extras]
        };
        assert_eq!(fit(700.), [true, true]);
        assert_eq!(fit(699.), [false, true]);
        assert_eq!(fit(560.), [false, true]);
        assert_eq!(fit(559.), [false, false]);
    }

    #[test]
    fn the_selection_bar_is_at_most_620_and_28_narrower_than_the_list() {
        let fit = |width: f32| {
            let fit = BarFit::of(width);
            (fit.width, fit.hint)
        };
        assert_eq!(fit(1440.), (620., true));
        assert_eq!(fit(640.), (612., true));
        assert_eq!(fit(360.), (332., false));
    }

    #[test]
    fn the_view_width_leaves_out_the_docked_sidebar() {
        assert!((Layout::of(px(1440.), false).view_width - 1200.).abs() < f32::EPSILON);
        assert!((Layout::of(px(720.), false).view_width - 720.).abs() < f32::EPSILON);
    }
}
