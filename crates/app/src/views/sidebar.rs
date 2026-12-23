use std::rc::Rc;

use gpui::{App, IntoElement, ParentElement as _, Role, Styled as _, Window, div};
use gpui_component::{ActiveTheme as _, v_flex};
use j4m_core::snapshot::{MainView, ProjectsView, ViewKind};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::header::MENU_ID;
use crate::views::send;
use crate::widget::{button, danger_text, note, region, row, select};
use crate::{a11y, strings};

pub const WIDTH: f32 = 240.;

pub type Chosen = Rc<dyn Fn(&mut Window, &mut App)>;

pub const SETTINGS_ID: &str = "settings";
pub const SIGN_OUT_ID: &str = "sign-out";

#[derive(Debug, Default)]
pub struct Drawer {
    shown: bool,
    focus_due: bool,
}

fn place(main: &MainView) -> (Option<&str>, ViewKind) {
    let project = main.header.as_ref().map(|header| header.key.as_str());
    (project, main.view)
}

fn current_project(main: &MainView) -> Option<&str> {
    match &main.projects {
        ProjectsView::Loaded(entries) => entries
            .iter()
            .find(|entry| entry.current)
            .map(|entry| entry.key.as_str()),
        _ => None,
    }
}

fn first_project(main: &MainView) -> Option<&str> {
    match &main.projects {
        ProjectsView::Loaded(entries) => entries.first().map(|entry| entry.key.as_str()),
        _ => None,
    }
}

impl Drawer {
    #[must_use]
    pub fn shown(&self) -> bool {
        self.shown
    }

    #[must_use]
    pub fn focus_due(&self) -> bool {
        self.focus_due
    }

    pub fn toggle(&mut self) {
        self.shown = !self.shown;
        self.focus_due = self.shown;
    }

    pub fn show_again(&mut self) {
        self.shown = true;
        self.focus_due = false;
    }

    pub fn hide(&mut self) {
        self.shown = false;
        self.focus_due = false;
    }

    pub fn dismiss(&mut self, window: &mut Window, cx: &mut App) {
        self.hide();
        a11y::focus(MENU_ID, window, cx);
    }

    pub fn follow(
        &mut self,
        before: Option<&MainView>,
        after: Option<&MainView>,
        suppress_focus: bool,
    ) {
        let moved = match (before, after) {
            (Some(before), Some(after)) => place(before) != place(after),
            _ => true,
        };
        if moved {
            self.hide();
        }
        if suppress_focus {
            self.hide();
            return;
        }
        let (Some(before), Some(after)) = (before, after) else {
            return;
        };
        if before.settings.is_none() && after.settings.is_some() {
            self.hide();
        }
        if after.settings_return != before.settings_return {
            self.show_again();
        }
    }

    pub fn settle_focus(&mut self, main: &MainView, window: &mut Window, cx: &mut App) {
        if !std::mem::take(&mut self.focus_due) {
            return;
        }
        let entry = current_project(main).map(|key| view_id(key, main.view));
        let first = first_project(main).map(|key| format!("project-{key}"));
        let placed = entry.is_some_and(|id| a11y::focus(&id, window, cx));
        if !placed && let Some(first) = first {
            a11y::focus(&first, window, cx);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignOutState {
    Ready,
    DeletingCopy,
    SigningOut,
}

pub struct Sidebar<'a> {
    pub projects: &'a ProjectsView,
    pub view: ViewKind,
    pub sign_out: SignOutState,
    pub settings_open: bool,
    pub chosen: Option<Chosen>,
}

fn choose(
    handle: &Rc<CoreHandle>,
    chosen: Option<&Chosen>,
    intent: Intent,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let send = send(handle, intent);
    let chosen = chosen.map(Rc::clone);
    move |window, cx| {
        send(window, cx);
        if let Some(chosen) = &chosen {
            chosen(window, cx);
        }
    }
}

#[must_use]
pub fn entries(main: &MainView) -> Vec<String> {
    let ProjectsView::Loaded(projects) = &main.projects else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for project in projects {
        entries.push(format!("project-{}", project.key));
        if project.current {
            entries.extend(ViewKind::ALL.map(|kind| view_id(&project.key, kind)));
        }
    }
    entries
}

pub fn step(main: &MainView, down: bool, window: &mut Window, cx: &mut App) {
    let entries = entries(main);
    let at = a11y::focused_id(window).and_then(|id| entries.iter().position(|entry| *entry == id));
    let next = match at {
        Some(at) if down => (at + 1).min(entries.len() - 1),
        Some(at) => at.saturating_sub(1),
        None => 0,
    };
    if let Some(entry) = entries.get(next) {
        a11y::focus(entry, window, cx);
    }
}

#[must_use]
pub fn view_id(key: &str, view: ViewKind) -> String {
    let name = match view {
        ViewKind::Issues => "issues",
        ViewKind::Epics => "epics",
        ViewKind::Board => "board",
    };
    format!("project-{key}-{name}")
}

fn project_list(
    projects: &ProjectsView,
    view: ViewKind,
    chosen: Option<&Chosen>,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let mut list = select("project-list", strings::PROJECT_LIST).gap_1();
    match projects {
        ProjectsView::Loading => {
            list = list.child(note(
                "projects-loading",
                Role::Status,
                strings::LOADING_PROJECTS,
            ));
        }
        ProjectsView::Loaded(entries) => {
            for entry in entries {
                let id = format!("project-{}", entry.key);
                let label = format!("{} {}", entry.name, entry.key);
                let item = row(&id, &label)
                    .selected(entry.current)
                    .on_click(choose(
                        handle,
                        chosen,
                        Intent::SelectProject {
                            key: entry.key.clone(),
                        },
                    ))
                    .px_2()
                    .py_1()
                    .flex()
                    .gap_2()
                    .child(entry.name.clone())
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(entry.key.clone()),
                    );
                list = list.child(item);
                if entry.current {
                    for kind in ViewKind::ALL {
                        let item = row(&view_id(&entry.key, kind), kind.name())
                            .selected(kind == view)
                            .on_click(choose(handle, chosen, Intent::ShowView { view: kind }))
                            .pl_6()
                            .pr_2()
                            .py_1()
                            .child(kind.name());
                        list = list.child(item);
                    }
                }
            }
        }
        ProjectsView::Failed(message) => {
            list = list
                .child(
                    note("projects-list-error", Role::Alert, message).text_color(danger_text(cx)),
                )
                .child(
                    button("projects-retry", strings::TRY_AGAIN)
                        .on_click(send(handle, Intent::RetryProjects)),
                );
        }
        ProjectsView::NoProject => {
            list = list.child(note("projects-none", Role::Status, copy::NO_PROJECT));
        }
    }
    list
}

pub fn render(sidebar: Sidebar, handle: &Rc<CoreHandle>, cx: &App) -> impl IntoElement {
    let Sidebar {
        projects,
        view,
        sign_out,
        settings_open,
        chosen,
    } = sidebar;
    let (sign_out_label, sign_out_busy) = match sign_out {
        SignOutState::Ready => (strings::SIGN_OUT, false),
        SignOutState::DeletingCopy => (strings::SIGN_OUT, true),
        SignOutState::SigningOut => (strings::SIGNING_OUT, true),
    };
    let _scope = a11y::enter("sidebar");
    let list = project_list(projects, view, chosen.as_ref(), handle, cx);
    v_flex()
        .w(gpui::px(WIDTH))
        .flex_none()
        .h_full()
        .p_3()
        .gap_2()
        .border_r_1()
        .border_color(cx.theme().border)
        .child(div().text_sm().child(strings::PROJECTS))
        .child(region("sidebar-list", strings::PROJECTS, Role::Navigation).child(list))
        .child(div().flex_1())
        .child(
            button(SETTINGS_ID, strings::SETTINGS)
                .expanded(settings_open)
                .on_click(choose(handle, chosen.as_ref(), Intent::OpenSettings)),
        )
        .child(
            button(SIGN_OUT_ID, strings::SIGN_OUT)
                .label(sign_out_label)
                .pending(sign_out_busy)
                .disabled(sign_out_busy)
                .on_click(choose(handle, chosen.as_ref(), Intent::SignOut)),
        )
}
