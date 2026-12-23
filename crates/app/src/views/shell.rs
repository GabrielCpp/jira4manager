use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::Focusable as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Canvas, Context, Div, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ListOffset, ListState, ParentElement as _, Render, Role, ScrollHandle,
    Styled as _, Subscription, WeakEntity, Window, canvas, deferred, div, px,
};
use gpui_component::input::{InputEvent, InputState, Paste, TextareaState};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::commands::{self, CommandId};
use j4m_core::snapshot::ListEnd;
use j4m_core::snapshot::{
    BacklogContent, BacklogView, BoardIntent, BoardPickerView, CandidatesView, ContentControl,
    ContentView, CreateView, EditorView, FilterBarView, Lead, ListView, MainView, MessageKind,
    MoveMenuView, NewEpic, OpenedBy, Opens, PaletteContext, PaletteIntent, PaneBody, PaneView,
    PeopleView, PickerView, Pill, PillList, PillView, ProjectsView, RefusedFilterView, Screen, Tab,
    TitleControl, ViewKind,
};
use j4m_core::{CoreEvent, CoreHandle, Intent, LineSource, Snapshot, copy};

use crate::folder_picker::FolderPicker;
use crate::opener::Opener;
use crate::views::assignee_picker;
use crate::views::attach_picker::{self, AttachControls};
use crate::views::backlog;
use crate::views::backlog_menu;
use crate::views::board_bar::BarControls;
use crate::views::board_picker::{self, PickerControls};
use crate::views::body_walk::{self, Bodies, Way};
use crate::views::card_selection::{self, Step};
use crate::views::child_rows;
use crate::views::content_edit::EditorParts;
use crate::views::count_tip::{CountControls, CountTip, HoverFn};
use crate::views::create::{self, DialogControls};
use crate::views::create_fields;
use crate::views::create_inputs::CreateInputs;
use crate::views::description::Reveal;
use crate::views::detail_pane::{PaneFields, PaneFit};
use crate::views::due_focus::DueFocus;
use crate::views::end_focus;
use crate::views::epics_screen::{self, EpicsScreen};
use crate::views::header::Menu;
use crate::views::highlight_scroll::HighlightScroll;
use crate::views::inline_input::InlineInput;
use crate::views::issues_toolbar::Inputs;
use crate::views::layout::{Band, Layout};
use crate::views::option_list::{self, ListActions};
use crate::views::palette;
use crate::views::pane_focus::{self, Homes, PaneFocus, shows_whole};
use crate::views::property_edit::{self, PropertyControls};
use crate::views::refused_filter;
use crate::views::session::Form;
use crate::views::settings;
use crate::views::sidebar::Sidebar;
use crate::views::sign_out_prompt;
use crate::views::tick_picker::PickerControls as TickControls;
use crate::views::value_pills::{self, Bar, FocusTarget, LabelPress, Pending, PillControls};
use crate::views::windowed;
use crate::views::{
    board, detail_pane, epic_list, epic_pane, header, issue_list, issue_properties, send, session,
    sidebar,
};
use crate::widget::{
    button, danger_text, note, popover_list_height, region, silent_note, success_text,
};
use crate::{a11y, strings, theme};

const TOAST_BOTTOM: f32 = 18.;
const SCRIM_ID: &str = "sidebar-scrim";
const TOAST_PRIORITY: usize = 3;
const PICKER_INSET: f32 = 32.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BannerScreen {
    Main,
    SignIn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BannerLive {
    On(BannerScreen),
    Silent,
}

pub struct Shell {
    handle: Rc<CoreHandle>,
    opener: Arc<dyn Opener>,
    settings: settings::Host,
    snapshot: Snapshot,
    form: Form,
    form_revision: Option<u64>,
    token_reset: Option<u64>,
    filter: Entity<InputState>,
    filter_revision: Option<(Bar, u64)>,
    pill_search: Entity<InputState>,
    pill_search_revision: Option<(Bar, u64)>,
    people_search: Entity<InputState>,
    people_search_revision: Option<u64>,
    tick_scroll: ScrollHandle,
    palette: PaletteState,
    status_asked: u64,
    create_summary: Entity<InputState>,
    create_description: Entity<TextareaState>,
    create_revision: Option<u64>,
    create_none: bool,
    create_focus: FocusHandle,
    create_inputs: CreateInputs,
    pill_scroll: HighlightScroll,
    picker_scroll: HighlightScroll,
    menu_scroll: HighlightScroll,
    pane_reveal: Reveal,
    revealed: Option<String>,
    revealed_end: Option<String>,
    title: InlineInput<u64>,
    properties: PropertyControls,
    attach: AttachControls,
    content_editor: Entity<TextareaState>,
    editor_preview: FocusHandle,
    synced_editor: Option<SyncedEditor>,
    label_press: LabelPress,
    focus: FocusHandle,
    list_focus: FocusHandle,
    pending_focus: Pending,
    focus_due: Cell<bool>,
    group_focus: DueFocus,
    refused_focus: DueFocus,
    count_focus: FocusHandle,
    count_tip: CountTip,
    count_hover: HoverFn,
    rows: ListState,
    highlighted: Option<String>,
    reveal_due: bool,
    epics: EpicsScreen,
    drawer: sidebar::Drawer,
    bodies: Bodies,
    pane_focus: PaneFocus,
    banner_live: Option<(u64, BannerLive)>,
    sign_out_prompt: SignOutPromptState,
    _subscriptions: Vec<Subscription>,
}

struct SignOutPromptState {
    focus: FocusHandle,
    pending_focus: Cell<bool>,
    pending_return: RefCell<Option<j4m_core::snapshot::SignOutReturnTarget>>,
    return_serial: u64,
}

impl SignOutPromptState {
    fn new(cx: &mut Context<Shell>) -> Self {
        Self {
            focus: cx.focus_handle(),
            pending_focus: Cell::default(),
            pending_return: RefCell::default(),
            return_serial: 0,
        }
    }

    fn apply(&mut self, main: Option<&MainView>, prompt_was_open: bool) {
        let Some(main) = main else {
            self.pending_focus.set(false);
            *self.pending_return.borrow_mut() = None;
            return;
        };
        if main.sign_out_prompt.is_some() {
            if !prompt_was_open {
                self.pending_focus.set(true);
            }
            *self.pending_return.borrow_mut() = None;
            if let Some(ret) = &main.sign_out_return {
                self.return_serial = ret.serial;
            }
            return;
        }
        self.pending_focus.set(false);
        match &main.sign_out_return {
            Some(ret) if ret.serial != self.return_serial => {
                self.return_serial = ret.serial;
                *self.pending_return.borrow_mut() = Some(ret.target.clone());
            }
            Some(_) => {}
            None => {
                *self.pending_return.borrow_mut() = None;
            }
        }
    }

    fn blocks_background_focus(&self, main: Option<&MainView>) -> bool {
        self.pending_return.borrow().is_some()
            || main.is_some_and(|main| main.sign_out_prompt.is_some())
    }

    fn needs_focus_after_frame(&self, main: Option<&MainView>) -> bool {
        self.pending_focus.get() || self.blocks_background_focus(main)
    }
}

impl Shell {
    pub fn new(
        handle: Rc<CoreHandle>,
        opener: Arc<dyn Opener>,
        picker: Arc<dyn FolderPicker>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = Form::new(window, cx);
        let mut subscriptions = Vec::new();
        for state in [&form.site, &form.email, &form.token] {
            subscriptions.push(Self::subscribe_enter(state, &form, &handle, window, cx));
        }
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(copy::FILTER_PLACEHOLDER));
        subscriptions.push(Self::subscribe_filter(&filter, &handle, window, cx));
        let (pill_search, people_search) =
            Self::search_inputs(&handle, &mut subscriptions, window, cx);
        let palette = PaletteState::new(&handle, &mut subscriptions, window, cx);
        let (create_summary, create_description, create_inputs) =
            Self::create_fields(&handle, &mut subscriptions, window, cx);
        let title = cx.new(|cx| InputState::new(window, cx));
        subscriptions.push(Self::subscribe_title(&title, window, cx));
        let (properties, property_subscriptions) = PropertyControls::new(&handle, window, cx);
        subscriptions.extend(property_subscriptions);
        let candidate_search = Self::candidate_input(&handle, &mut subscriptions, window, cx);
        let attach = AttachControls::new(&handle, candidate_search, cx);
        let content_editor = cx.new(|cx| TextareaState::new(window, cx).auto_grow(6, 20));
        subscriptions.push(Self::subscribe_content(&content_editor, window, cx));
        let focus = cx.focus_handle();
        let list_focus = cx.focus_handle();
        let count_focus = cx.focus_handle();
        let count_hover = Self::count_hover(cx);
        window.focus(&focus, cx);
        let mut shell = Self {
            snapshot: handle.latest(),
            handle,
            opener,
            settings: settings::Host::new(picker, cx),
            form,
            form_revision: None,
            token_reset: None,
            filter,
            filter_revision: None,
            pill_search,
            pill_search_revision: None,
            people_search,
            people_search_revision: None,
            tick_scroll: ScrollHandle::new(),
            palette,
            status_asked: 0,
            create_summary,
            create_description,
            create_revision: None,
            create_none: false,
            create_focus: cx.focus_handle(),
            create_inputs,
            pill_scroll: HighlightScroll::default(),
            picker_scroll: HighlightScroll::default(),
            menu_scroll: HighlightScroll::default(),
            pane_reveal: Reveal::default(),
            revealed: None,
            revealed_end: None,
            title: InlineInput::new(title),
            properties,
            attach,
            content_editor,
            editor_preview: cx.focus_handle(),
            synced_editor: None,
            label_press: LabelPress::default(),
            focus,
            list_focus,
            pending_focus: Pending::default(),
            focus_due: Cell::default(),
            group_focus: DueFocus::default(),
            refused_focus: DueFocus::default(),
            count_focus,
            count_tip: CountTip::default(),
            count_hover,
            rows: windowed::list(),
            highlighted: None,
            reveal_due: false,
            epics: EpicsScreen::new(cx.focus_handle(), cx.focus_handle()),
            drawer: sidebar::Drawer::default(),
            bodies: Bodies::default(),
            pane_focus: PaneFocus::default(),
            banner_live: None,
            sign_out_prompt: SignOutPromptState::new(cx),
            _subscriptions: subscriptions,
        };
        shell.sync_form(window, cx);
        Self::watch(&shell.handle, window, cx);
        shell
    }

    fn create_fields(
        handle: &Rc<CoreHandle>,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Entity<TextareaState>, CreateInputs) {
        let create_summary = cx.new(|cx| InputState::new(window, cx).placeholder(strings::SUMMARY));
        let create_description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 10)
                .placeholder(strings::markdown_hint(strings::DESCRIPTION))
        });
        subscriptions.push(Self::subscribe_text(
            &create_summary,
            handle,
            window,
            cx,
            |text| Intent::SetCreateSummary { text },
        ));
        subscriptions.push(Self::subscribe_description(
            &create_description,
            handle,
            window,
            cx,
        ));
        let create_inputs = CreateInputs::new(handle, window, cx);
        (create_summary, create_description, create_inputs)
    }

    fn count_hover(cx: &mut Context<Self>) -> HoverFn {
        let weak = cx.weak_entity();
        Rc::new(move |over, _, cx| {
            weak.update(cx, |shell, cx| {
                shell.count_tip.hover(over);
                cx.notify();
            })
            .ok();
        })
    }

    fn subscribe_enter(
        state: &Entity<InputState>,
        form: &Form,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let form = form.clone();
        let handle = Rc::clone(handle);
        cx.subscribe_in(state, window, move |_, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                handle.send(form.intent(cx));
            }
        })
    }

    fn search_inputs(
        handle: &Rc<CoreHandle>,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Entity<InputState>) {
        let pill_search = cx.new(|cx| InputState::new(window, cx));
        subscriptions.push(Self::subscribe_pill_search(
            &pill_search,
            handle,
            window,
            cx,
        ));
        let people_search = cx.new(|cx| InputState::new(window, cx));
        subscriptions.push(Self::subscribe_text(
            &people_search,
            handle,
            window,
            cx,
            |text| Intent::FindPerson { text },
        ));
        (pill_search, people_search)
    }

    fn candidate_input(
        handle: &Rc<CoreHandle>,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(copy::SEARCH_PLACEHOLDER));
        subscriptions.push(Self::subscribe_text(&input, handle, window, cx, |text| {
            Intent::SetCandidateText { text }
        }));
        input
    }

    fn subscribe_filter(
        state: &Entity<InputState>,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        Self::subscribe_text(state, handle, window, cx, |text| Intent::SetFilterText {
            text,
        })
    }

    fn subscribe_text(
        state: &Entity<InputState>,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
        intent: impl Fn(String) -> Intent + 'static,
    ) -> Subscription {
        Self::subscribe_change(
            state,
            handle,
            window,
            cx,
            |state| state.value().to_string(),
            intent,
        )
    }

    fn subscribe_description(
        state: &Entity<TextareaState>,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        Self::subscribe_change(
            state,
            handle,
            window,
            cx,
            |state| state.value().to_string(),
            |text| Intent::SetCreateDescription { text },
        )
    }

    fn subscribe_change<T: gpui::EventEmitter<InputEvent> + 'static>(
        state: &Entity<T>,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
        read: impl Fn(&T) -> String + 'static,
        intent: impl Fn(String) -> Intent + 'static,
    ) -> Subscription {
        let handle = Rc::clone(handle);
        cx.subscribe_in(state, window, move |_, state, event: &InputEvent, _, cx| {
            if let InputEvent::Change = event {
                handle.send(intent(read(state.read(cx))));
            }
        })
    }

    fn subscribe_pill_search(
        state: &Entity<InputState>,
        handle: &Rc<CoreHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let handle = Rc::clone(handle);
        cx.subscribe_in(
            state,
            window,
            move |_, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => handle.send(Intent::SetPillSearch {
                    text: state.read(cx).value().to_string(),
                }),
                InputEvent::PressEnter { .. } => handle.send(Intent::ToggleHighlightedValue),
                _ => {}
            },
        )
    }

    fn subscribe_content(
        state: &Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(state, window, |shell, _, event: &InputEvent, _, _| {
            if let InputEvent::Change = event
                && let Some(open) = shell.open_editor()
                && open.view.message.is_some()
            {
                shell.handle.send(Intent::SetContentText {
                    key: open.key.to_owned(),
                    field: open.content.field.clone(),
                });
            }
        })
    }

    fn subscribe_title(
        state: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(
            state,
            window,
            |shell, state, event: &InputEvent, _, cx| match event {
                InputEvent::Change => {
                    shell.send_for_pane(|key| Intent::SetTitleText { key });
                }
                InputEvent::PressEnter { .. } => {
                    let text = state.read(cx).value().to_string();
                    shell.send_for_pane(|key| Intent::SubmitTitle { key, text });
                }
                _ => {}
            },
        )
    }

    fn open_editor(&self) -> Option<OpenEditor<'_>> {
        let pane = self.pane()?;
        let PaneBody::Shown {
            description,
            paragraphs,
            ..
        } = &pane.body
        else {
            return None;
        };
        std::iter::once(description.as_ref())
            .chain(paragraphs)
            .find_map(|content| match &content.control {
                ContentControl::Open(view) => Some(OpenEditor {
                    key: &pane.key,
                    content,
                    view,
                }),
                _ => None,
            })
    }

    pub(crate) fn pane(&self) -> Option<&PaneView> {
        match &self.snapshot.screen {
            Screen::Main(main) => main.pane.as_ref(),
            _ => None,
        }
    }

    fn send_for_pane(&self, intent: impl FnOnce(String) -> Intent) {
        if let Some(pane) = self.pane() {
            self.handle.send(intent(pane.key.clone()));
        }
    }

    fn watch(handle: &Rc<CoreHandle>, window: &mut Window, cx: &mut Context<Self>) {
        let snapshots = handle.snapshots();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(snapshot) = snapshots.recv().await {
                let applied = this.update_in(cx, |shell, window, cx| {
                    shell.apply(snapshot, window, cx);
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
        let events = handle.events();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = match event {
                    CoreEvent::OpenUrl(url) => Self::open_url(&this, url, cx).await,
                    CoreEvent::FocusFilter => this.update_in(cx, Shell::focus_filter).is_ok(),
                    CoreEvent::SwitchTheme => this.update(cx, |_, cx| theme::switch(cx)).is_ok(),
                    CoreEvent::PickFolder { serial } => this
                        .update(cx, |shell, cx| shell.pick_folder(serial, cx))
                        .is_ok(),
                };
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn pick_folder(&mut self, serial: u64, cx: &mut Context<Self>) {
        let picked = self.settings.picker.pick(cx);
        let handle = Rc::clone(&self.handle);
        cx.spawn(async move |_, _| {
            let folder = picked.await;
            handle.send(Intent::FolderPicked { serial, folder });
        })
        .detach();
    }

    async fn open_url(
        this: &WeakEntity<Shell>,
        url: String,
        cx: &mut gpui::AsyncWindowContext,
    ) -> bool {
        let Ok(opener) = this.update(cx, |shell, _| Arc::clone(&shell.opener)) else {
            return false;
        };
        let target = url.clone();
        let failed = cx
            .background_executor()
            .spawn(async move { opener.open(&target).is_err() })
            .await;
        !failed
            || this
                .update(cx, |shell, _| shell.browser_failed(&url))
                .is_ok()
    }

    fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.count_tip.dismiss();
        let filter = self.filter.read(cx).focus_handle(cx);
        window.focus(&filter, cx);
        cx.notify();
    }

    fn filters_shown(&self) -> bool {
        if self.pane_focus.covers_list() {
            return false;
        }
        self.filters().is_some_and(|filters| filters.text.enabled)
    }

    fn palette_context(&self, window: &Window) -> PaletteContext {
        let focused = a11y::focused_id(window);
        let main = main_of(&self.snapshot);
        let row = main
            .and_then(|main| main.backlog.as_ref())
            .and_then(|listed| focused_row(listed, window));
        let card = main
            .and_then(|main| main.board.as_ref())
            .zip(focused.as_deref())
            .and_then(|(held, id)| {
                let spot = board::spot(held, id)?;
                board::card_key(held, spot).map(str::to_owned)
            });
        PaletteContext {
            focused,
            row,
            card,
            filter_box: self.filters_shown(),
        }
    }

    fn sync_palette(
        &mut self,
        before: Option<PaletteOrigin>,
        prompt_blocks_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = main_of(&self.snapshot)
            .and_then(|main| main.palette.as_ref())
            .map(|view| (view.revision, view.text.clone(), view.placeholder));
        let Some((revision, text, placeholder)) = shown else {
            self.palette.revision = None;
            let Some(PaletteOrigin(origin)) =
                before.filter(|_| main_of(&self.snapshot).is_some() && !prompt_blocks_focus)
            else {
                return;
            };
            let search = self.palette.search.read(cx).focus_handle(cx);
            if search.is_focused(window) || window.focused(cx).is_none() {
                let back = origin.is_some_and(|id| a11y::focus(&id, window, cx));
                if !back {
                    window.focus(&self.list_focus, cx);
                }
            }
            return;
        };
        if self.palette.revision == Some(revision) {
            return;
        }
        self.palette.revision = Some(revision);
        self.palette.search.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_placeholder(placeholder, window, cx);
        });
        let search = self.palette.search.read(cx).focus_handle(cx);
        window.focus(&search, cx);
    }

    fn browser_failed(&self, url: &str) {
        self.handle.send(Intent::BrowserFailed {
            url: url.to_owned(),
        });
    }

    #[must_use]
    pub fn rows(&self) -> &ListState {
        &self.rows
    }

    #[must_use]
    pub fn board_across_offset(&self) -> gpui::Point<gpui::Pixels> {
        self.bodies.board.across_offset()
    }

    #[must_use]
    pub fn backlog_rows(&self) -> ListState {
        self.bodies.backlog.rows()
    }

    #[must_use]
    pub fn epic_rows(&self) -> &ListState {
        &self.epics.rows
    }

    pub fn form(&self) -> &Form {
        &self.form
    }

    #[must_use]
    pub fn filter(&self) -> &Entity<InputState> {
        &self.filter
    }

    #[must_use]
    pub fn title(&self) -> &Entity<InputState> {
        &self.title.state
    }

    #[must_use]
    pub fn property_line(&self) -> &Entity<InputState> {
        &self.properties.line.state
    }

    #[must_use]
    pub fn property_search(&self) -> &Entity<InputState> {
        &self.properties.search.state
    }

    #[must_use]
    pub fn palette_search(&self) -> &Entity<InputState> {
        &self.palette.search
    }

    #[must_use]
    pub fn content_editor(&self) -> &Entity<TextareaState> {
        &self.content_editor
    }

    #[must_use]
    pub fn create_summary(&self) -> &Entity<InputState> {
        &self.create_summary
    }

    #[must_use]
    pub fn create_description(&self) -> &Entity<TextareaState> {
        &self.create_description
    }

    #[must_use]
    pub fn create_field_input(&self, id: &str) -> Option<crate::views::create_fields::FieldInput> {
        self.create_inputs.inputs.get(id).cloned()
    }

    #[must_use]
    pub fn pill_search(&self) -> &Entity<InputState> {
        &self.pill_search
    }

    #[must_use]
    pub fn people_search(&self) -> &Entity<InputState> {
        &self.people_search
    }

    #[must_use]
    pub fn candidate_search(&self) -> &Entity<InputState> {
        &self.attach.search
    }

    fn text_box(&self) -> Option<(Bar, u64, String, bool)> {
        let (bar, filters) = self.filter_bar()?;
        let text = &filters.text;
        Some((bar, text.revision, text.text.clone(), text.enabled))
    }

    fn sync_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((source, revision, text, enabled)) = self.text_box() else {
            if self.filter.read(cx).focus_handle(cx).is_focused(window) {
                window.focus(&self.list_focus, cx);
            }
            return;
        };
        if self.filter_revision.is_some_and(|(held, _)| held != source) {
            self.count_tip.dismiss();
        }
        if self.filter_revision.is_none_or(|(held, _)| held != source) {
            let placeholder = match source {
                Bar::Board => copy::FILTER_PLACEHOLDER,
                Bar::Issues => copy::SEARCH_PLACEHOLDER,
            };
            self.filter.update(cx, |state, cx| {
                state.set_placeholder(placeholder, window, cx);
            });
        }
        if self.filter_revision != Some((source, revision)) {
            self.filter_revision = Some((source, revision));
            self.filter
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
        if !enabled && self.filter.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.list_focus, cx);
        }
    }

    fn open_title(&self) -> Option<(u64, &str)> {
        match &self.pane()?.title_control {
            TitleControl::Open { revision, text, .. } => Some((*revision, text)),
            _ => None,
        }
    }

    fn follow_title_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_title().is_some() && self.title.was_left(window, cx) {
            self.send_for_pane(|key| Intent::CancelTitleEdit { key });
        }
    }

    fn sync_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self
            .open_title()
            .map(|(revision, text)| (revision, text.to_owned()));
        self.title.sync(open, window, cx);
        if self.open_title().is_none() && self.title.focus_handle(cx).is_focused(window) {
            window.focus(&self.list_focus, cx);
        }
    }

    fn pane_list(&self) -> Option<PaneList<'_>> {
        property_edit::open_list(self.pane()).map(|view| PaneList {
            view,
            prefix: issue_properties::LIST_PREFIX,
            actions: &issue_properties::LIST_ACTIONS,
            search: &self.properties.search,
        })
    }

    fn candidates(&self) -> Option<&CandidatesView> {
        attach_picker::open_view(self.pane())
    }

    fn follow_list_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.pane_list()
            && open.search.was_left(window, cx)
            && !option_list::keeps_keyboard(open.prefix, &open.search.state, window, cx)
        {
            self.handle.send(open.actions.close.clone());
        }
    }

    fn follow_candidates_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.candidates().is_none() {
            return;
        }
        if self.attach.was_left(window) {
            self.handle.send(Intent::CloseAttachPicker);
        } else if self.attach.lost_focus(window) {
            self.attach.refocus(window, cx);
        }
    }

    fn returns_after_frame(&self, shell: &WeakEntity<Shell>) -> [Option<Canvas<()>>; 4] {
        let button = self.attach.button_focus.is_due().then(|| {
            after_prepaint(shell, |shell, window, cx| {
                let due = &mut shell.attach.button_focus;
                due.pay(&shell.focus, &shell.epics.main_focus, window, cx);
            })
        });
        let value = self.properties.value_focus.is_due().then(|| {
            after_prepaint(shell, |shell, window, cx| {
                let due = &mut shell.properties.value_focus;
                due.pay(&shell.focus, &shell.list_focus, window, cx);
            })
        });
        let group = self.group_focus.is_due().then(|| {
            after_prepaint(shell, |shell, window, cx| {
                if let Some(target) = shell.group_focus.out_of_view(window)
                    && shell.reveal_focus(&target)
                {
                    cx.notify();
                    return;
                }
                let due = &mut shell.group_focus;
                let target = due.target().map(str::to_owned);
                due.pay(&shell.focus, &shell.list_focus, window, cx);
                if let Some(target) = target
                    && a11y::focused_id(window).as_deref() == Some(target.as_str())
                {
                    shell.reveal_focus(&target);
                    cx.notify();
                }
            })
        });
        let refused = self.refused_focus.is_due().then(|| {
            after_prepaint(shell, |shell, window, cx| {
                let fallback = shell.list_focus.clone();
                shell.refused_focus.pay(&shell.focus, &fallback, window, cx);
            })
        });
        [button, value, group, refused]
    }

    fn follow_input_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = property_edit::open_input(self.pane())
            && self.properties.line.was_left(window, cx)
        {
            self.handle.send(Intent::CancelProperty {
                key: open.key.to_owned(),
                field: open.field.to_owned(),
            });
        }
    }

    fn key_routes(&self, shell: &WeakEntity<Shell>, cx: &gpui::App) -> ([Pasting; 3], Keys) {
        let filter_focus = self.filter.read(cx).focus_handle(cx);
        let title_focus = self.title.focus_handle(cx);
        let line_focus = self.properties.line.focus_handle(cx);
        let one_line = |focus: &FocusHandle, field: &Entity<InputState>| Pasting {
            focus: focus.clone(),
            field: field.clone(),
            breaks: &['\n', '\r'],
            blank: "",
        };
        let pastes = [
            Pasting {
                focus: filter_focus.clone(),
                field: self.filter.clone(),
                breaks: &['\n', '\r', '\t'],
                blank: " ",
            },
            one_line(&title_focus, &self.title.state),
            one_line(&line_focus, &self.properties.line.state),
        ];
        let inline = [
            InlineKeys {
                focus: title_focus,
                cancel: self.pane().map(|pane| Intent::CancelTitleEdit {
                    key: pane.key.clone(),
                }),
            },
            InlineKeys {
                focus: line_focus,
                cancel: property_edit::open_input(self.pane()).map(|open| Intent::CancelProperty {
                    key: open.key.to_owned(),
                    field: open.field.to_owned(),
                }),
            },
        ];
        let keys = Keys {
            handle: Rc::clone(&self.handle),
            focus: self.focus.clone(),
            list_focus: self.list_focus.clone(),
            filter_focus,
            count_focus: self.count_focus.clone(),
            epic_main: self.epics.main_focus.clone(),
            status_focus: self.properties.status_focus.clone(),
            inline,
            editor: self.open_editor().map(|open| EditorKeys {
                key: open.key.to_owned(),
                field: open.content.field.clone(),
                prefix: open.content.prefix.clone(),
                text: self.content_editor.clone(),
            }),
            shell: shell.clone(),
            pane: PaneKeys::of(main_of(&self.snapshot)),
            listing: self
                .pane_list()
                .map(|open| open.actions.close.clone())
                .or_else(|| self.candidates().map(|_| Intent::CloseAttachPicker)),
            subject: if self.epic_pane_open() {
                Subject::Epic
            } else {
                Subject::Issue
            },
            in_main: matches!(self.snapshot.screen, Screen::Main(_)),
            epics: main_of(&self.snapshot)
                .filter(|main| main.view == ViewKind::Epics)
                .map(|main| EpicKeys {
                    pane_open: main.nav.is_some(),
                    new_epic: main
                        .epics
                        .as_ref()
                        .is_some_and(|epics| epics.new_epic == NewEpic::Enabled),
                }),
            shown: Shown {
                board: main_of(&self.snapshot).is_some_and(|main| main.view == ViewKind::Board),
                sidebar: self.drawer.shown(),
                covering: self.pane_focus.covers_list(),
            },
            settings: main_of(&self.snapshot)
                .is_some_and(|main| main.settings.is_some())
                .then(|| SettingsKeys {
                    covering: self.pane_focus.covers_list(),
                }),
            clear_selection: self
                .can_clear_selection()
                .then_some(Intent::Board(BoardIntent::ClearSelection)),
            create: self.create().cloned(),
            filters_enabled: self.filters_shown(),
            tip_shown: self.count_tip.shown(),
            palette: PaletteGate {
                open: self.palette_open(),
                blocked: self.blocks_palette(),
            },
            sign_out_prompt: main_of(&self.snapshot)
                .and_then(|main| main.sign_out_prompt.as_ref().map(|prompt| prompt.deleting)),
        };
        (pastes, keys)
    }

    fn sync_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.open_editor().map(|open| {
            let synced = SyncedEditor {
                prefix: open.content.prefix.clone(),
                revision: open.view.revision,
                tab: open.view.tab,
            };
            (synced, open.view.text.clone(), open.view.opened_by)
        });
        let field = self.content_editor.read(cx).focus_handle(cx);
        let Some((synced, text, opened_by)) = open else {
            if let Some(closed) = self.synced_editor.take()
                && (field.is_focused(window) || focus_within(&closed.prefix, window))
            {
                window.focus(&self.list_focus, cx);
            }
            return;
        };
        let (revision, tab) = (synced.revision, synced.tab);
        match self.synced_editor.replace(synced) {
            Some(before) if before.revision == revision => {
                if before.tab == Tab::Preview && tab == Tab::Write {
                    window.focus(&field, cx);
                } else if tab == Tab::Preview && field.is_focused(window) {
                    window.focus(&self.editor_preview, cx);
                }
            }
            _ => {
                self.content_editor.update(cx, |state, cx| {
                    let end = text.len();
                    state.set_value(text, window, cx);
                    state.set_selected_range(end..end, cx);
                });
                if opened_by == OpenedBy::ByButton || self.focus_is_free(window, cx) {
                    window.focus(&field, cx);
                }
            }
        }
    }

    fn status_picker(&self) -> Option<&PickerView> {
        match &self.pane()?.body {
            PaneBody::Shown { picker, .. } => Some(picker),
            _ => None,
        }
    }

    fn sync_status(
        &mut self,
        prompt_blocks_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self
            .pane()
            .filter(|pane| matches!(pane.body, PaneBody::Shown { .. }))
            .map(|pane| pane.status_ask);
        if let Some(ask) = asked.filter(|ask| *ask > self.status_asked) {
            self.status_asked = ask;
            if !prompt_blocks_focus {
                window.focus(&self.properties.status_focus, cx);
            }
            return;
        }
        if prompt_blocks_focus {
            return;
        }
        let status = &self.properties.status_focus;
        if !status.contains_focused(window, cx) {
            return;
        }
        match self.status_picker() {
            None => window.focus(&self.list_focus, cx),
            Some(PickerView::Loading | PickerView::Empty(_)) => window.focus(status, cx),
            Some(_) => {}
        }
    }

    fn focus_is_free(&self, window: &Window, cx: &gpui::App) -> bool {
        window.focused(cx).is_none()
            || self.focus.is_focused(window)
            || self.list_focus.is_focused(window)
    }

    fn picker(&self) -> Option<&BoardPickerView> {
        main_of(&self.snapshot)?
            .header
            .as_ref()?
            .board_line
            .as_ref()?
            .picker
            .as_ref()
    }

    fn move_menu(&self) -> Option<&MoveMenuView> {
        main_of(&self.snapshot)?.backlog.as_ref()?.menu.as_ref()
    }

    fn open_list(&self) -> Option<(Pill, &PillList)> {
        pills_of(&self.snapshot)?
            .1
            .iter()
            .find_map(|view| view.list.as_ref().map(|list| (view.pill, list)))
    }

    fn sync_pill_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self
            .open_list()
            .map(|(_, list)| ((self.bar(), list.search.revision), list.search.text.clone()));
        follow_search(
            &self.pill_search,
            &mut self.pill_search_revision,
            wanted,
            window,
            cx,
        );
    }

    fn sync_people_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self
            .filters()
            .and_then(|filters| match &filters.assignee.list {
                PeopleView::Listed { search, .. } => Some((search.revision, search.text.clone())),
                _ => None,
            });
        follow_search(
            &self.people_search,
            &mut self.people_search_revision,
            wanted,
            window,
            cx,
        );
    }

    fn follow_list_highlights(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let value = self.open_list().and_then(|(_, list)| {
            let token = list.highlight.clone()?;
            let at = value_pills::child_index(list, &token)?;
            Some((token, at))
        });
        let property = option_list::highlight(property_edit::open_list(self.pane()));
        let create = option_list::highlight(self.create().and_then(|view| view.list.as_ref()));
        let picked = self.picker().and_then(board_picker::focused_row);
        let destination = self.move_menu().and_then(backlog_menu::highlighted_item);
        let listed = main_of(&self.snapshot)
            .and_then(|main| main.palette.as_ref())
            .and_then(|view| option_list::highlight(Some(&view.list)));
        let moved = [
            self.palette.scroll.follow(listed),
            self.menu_scroll.follow(destination),
            self.picker_scroll.follow(picked),
            self.pill_scroll.follow(value),
            self.properties.list_scroll.follow(property),
            self.create_inputs.list_scroll.follow(create),
        ];
        if moved.contains(&true) {
            cx.notify();
        }
    }

    fn lists_to_follow(&self) -> bool {
        self.open_list().is_some()
            || self.pane_list().is_some()
            || self.candidates().is_some()
            || self.create_list_field().is_some()
            || self.picker().is_some_and(|picker| picker.open)
            || self.move_menu().is_some()
            || self.palette_open()
            || [
                &self.palette.scroll,
                &self.menu_scroll,
                &self.picker_scroll,
                &self.pill_scroll,
                &self.properties.list_scroll,
                &self.create_inputs.list_scroll,
            ]
            .iter()
            .any(|scroll| scroll.is_following())
    }

    fn leave_last_frame(&mut self, window: &mut Window) {
        self.epics.child_focus.hold(window);
        let width = window.viewport_size().width;
        let main = main_of(&self.snapshot);
        let covering = main
            .filter(|main| main.pane_open())
            .map(|_| Layout::of(width, true).covering());
        let prompt_blocks_focus = self.sign_out_prompt.blocks_background_focus(main);
        self.pane_focus.resized(
            covering,
            main.is_some_and(|main| main.settings.is_some()),
            prompt_blocks_focus,
            Band::of(width),
            a11y::focused_id(window).as_deref(),
        );
        for reveal in [
            &self.pane_reveal,
            &self.properties.reveal,
            &self.epics.reveal,
        ] {
            reveal.forget();
        }
        a11y::begin_frame(window);
    }

    fn reveal_focused_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = a11y::focused_id(window);
        if focused == self.revealed {
            return;
        }
        let column = &self.properties.reveal;
        let reveals = if self.epic_pane_open() {
            [column, &self.epics.reveal]
        } else {
            [&self.pane_reveal, column]
        };
        if focused
            .as_deref()
            .is_some_and(|id| reveals.iter().any(|reveal| reveal.show(id)))
        {
            cx.notify();
        }
        self.revealed = focused;
    }

    fn child_rows_check(&self, shell: &WeakEntity<Shell>) -> Option<Canvas<()>> {
        self.epic_pane_open().then(|| {
            after_prepaint(shell, |shell, _, cx| {
                if shell.epics.child_rows.stale(&shell.epics.reveal.scroll) {
                    cx.notify();
                }
            })
        })
    }

    fn item_reveals(&self, shell: &WeakEntity<Shell>) -> [Option<Canvas<()>>; 2] {
        let main = main_of(&self.snapshot);
        let board = main
            .is_some_and(|main| main.board.is_some() || main.backlog.is_some())
            .then(|| after_prepaint(shell, Shell::reveal_focused_item));
        let end = main
            .is_some_and(|main| main.issues.is_some() || main.epics.is_some())
            .then(|| after_prepaint(shell, Shell::reveal_focused_end));
        [board, end]
    }

    fn reveal_focused_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = a11y::focused_id(window);
        if focused == self.revealed_end {
            return;
        }
        let main = main_of(&self.snapshot);
        let in_issues = focused.as_deref().and_then(|id| {
            let issues = main?.issues.as_ref()?;
            issue_list::end_index(issues, id)
        });
        let in_epics = focused.as_deref().and_then(|id| {
            let epics = main?.epics.as_ref()?;
            epic_list::end_index(epics, id)
        });
        if let Some(at) = in_issues {
            self.rows.scroll_to_reveal_item(at);
            cx.notify();
        } else if let Some(at) = in_epics {
            self.epics.rows.scroll_to_reveal_item(at);
            cx.notify();
        }
        self.revealed_end = focused;
    }

    fn reveal_focused_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(main) = main_of(&self.snapshot) {
            self.bodies.finish(main, window, cx);
            let homes = [&self.focus, &self.list_focus];
            self.bodies.follow_card(main, homes, window, cx);
            self.bodies.follow_row(main, homes, window, cx);
        }
        if self.follow_held(a11y::focused_id(window), window) {
            cx.notify();
        }
    }

    fn tab(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let main = main_of(&self.snapshot);
        if let Some(prompt) = main.and_then(|main| main.sign_out_prompt.as_ref()) {
            sign_out_prompt::tab(prompt.deleting, way, window, cx);
            return;
        }
        let trapped = main.is_some_and(|main| main.settings.is_some()) && pane_would_cover(window);
        if trapped || !main.is_some_and(|main| self.bodies.tab(main, way, window, cx)) {
            cx.propagate();
        }
    }

    fn press_on_cards(
        &mut self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(main) = main_of(&self.snapshot) else {
            return false;
        };
        let Some(held) = &main.board else {
            return false;
        };
        let Some(columns) = board::movable_columns(held) else {
            return false;
        };
        let spot = a11y::focused_id(window).and_then(|id| board::spot(held, &id));
        let on_body = self.focus.is_focused(window) || self.list_focus.is_focused(window);
        if spot.is_none() && !on_body {
            return false;
        }
        let Some(key) = CardKey::of(keystroke) else {
            return false;
        };
        match key {
            CardKey::Select(step) => {
                let target = card_selection::select(&columns, spot, step).or(spot);
                if let Some(target) = target {
                    self.bodies.board.follow().borrow_mut().take();
                    self.bodies.select(main, target, window, cx);
                }
            }
            CardKey::Move { left } => {
                let Some(spot) = spot else {
                    return false;
                };
                let to = card_selection::adjacent(columns.len(), spot.0, left);
                let moved = board::card_key(held, spot).zip(to);
                if let Some((key, column)) = moved {
                    *self.bodies.board.follow().borrow_mut() = Some(key.to_owned());
                    self.bodies.select(main, spot, window, cx);
                    self.handle.send(Intent::Board(BoardIntent::MoveCard {
                        key: key.to_owned(),
                        column,
                    }));
                }
            }
        }
        true
    }

    fn press_row_key(&self, keystroke: &gpui::Keystroke, window: &Window) -> bool {
        let held = keystroke.modifiers;
        if held.control || held.alt || held.platform || held.function {
            return false;
        }
        let listed = main_of(&self.snapshot).and_then(|main| main.backlog.as_ref());
        let Some(listed) = listed else {
            return false;
        };
        let intent = match keystroke.key.as_str() {
            "x" => focused_row(listed, window)
                .and_then(|key| commands::backlog_intent(CommandId::Select, Some(&key), false)),
            "m" if listed.selection.is_some() => {
                let to_board = listed.selection.as_ref().is_some_and(|held| held.to_board);
                self.selection_takes_keys(listed, window)
                    .then(|| {
                        if to_board {
                            Some(BoardIntent::MoveSelectionToBoard)
                        } else {
                            commands::backlog_intent(CommandId::MoveTo, None, true)
                        }
                    })
                    .flatten()
            }
            "m" => focused_row(listed, window).and_then(|key| {
                if matches!(listed.content, BacklogContent::Kanban(_)) {
                    Some(BoardIntent::MoveToBoard { key })
                } else {
                    commands::backlog_intent(CommandId::MoveTo, Some(&key), false)
                }
            }),
            _ => None,
        };
        let Some(intent) = intent else {
            return false;
        };
        self.handle.send(Intent::Board(intent));
        true
    }

    fn selection_takes_keys(&self, listed: &BacklogView, window: &Window) -> bool {
        !a11y::text_input_focused(window)
            && !a11y::focused_id(window).is_some_and(|id| pane_focus::in_pane(&id))
            && listed.menu.is_none()
            && !self.list_open()
    }

    fn can_clear_selection(&self) -> bool {
        main_of(&self.snapshot)
            .and_then(|main| main.backlog.as_ref())
            .is_some_and(|listed| listed.selection.is_some() && listed.menu.is_none())
            && !self.list_open()
            && !self.pane_open()
            && self.pane_list().is_none()
            && self.candidates().is_none()
    }

    fn list_open(&self) -> bool {
        self.open_list().is_some()
            || self.tick_list_open()
            || self.picker().is_some_and(|picker| picker.open)
    }

    fn tick_list_open(&self) -> bool {
        self.filters().is_some_and(|filters| {
            filters.types.open || filters.assignee.list != PeopleView::Closed
        })
    }

    fn follow_held(&mut self, focused: Option<String>, window: &Window) -> bool {
        let Some(main) = main_of(&self.snapshot) else {
            return false;
        };
        let keyed = window.last_input_was_keyboard();
        self.bodies
            .reveal(main, focused, keyed, pane_would_cover(window))
    }

    fn create_list_field(&self) -> Option<&str> {
        self.create()?.list.as_ref().map(|list| list.field.as_str())
    }

    fn follow_create_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.create_list_field() else {
            return;
        };
        let picker = create_fields::picker_id(field);
        let search = &self.create_inputs.search;
        if !option_list::keeps_keyboard(create_fields::LIST_PREFIX, search, window, cx)
            && a11y::focused_id(window) != Some(picker)
        {
            self.handle.send(Intent::CloseCreateList);
        }
    }

    fn reveal_create_focus(&self, window: &mut Window) {
        let Some(view) = self.create() else {
            return;
        };
        if self.create_inputs.reveal(window, view) {
            window.refresh();
        }
    }

    fn follow_value_focus(&self, window: &Window) {
        let Some((pill, list)) = self.open_list() else {
            return;
        };
        let Some(id) = a11y::focused_id(window) else {
            return;
        };
        let Some(token) = id.strip_prefix(&value_pills::value_prefix(self.bar(), pill)) else {
            return;
        };
        if list.highlight.as_deref() != Some(token) {
            self.handle.send(Intent::HighlightValue {
                token: token.to_owned(),
            });
        }
    }

    fn focus_fallback(&self, main: Option<&MainView>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(main) = main {
            let covering = Layout::of(window.viewport_size().width, main.pane_open()).covering();
            if covering && main.settings.is_some() {
                if !a11y::focus(settings::SWITCH_ID, window, cx) {
                    window.focus(&self.focus, cx);
                }
                return;
            }
            if covering && let Some(pane) = &main.pane {
                if pane.epic_parts.is_some() {
                    window.focus(&self.epics.pane_focus, cx);
                } else if !a11y::focus("pane-header", window, cx)
                    && !a11y::focus("pane-back", window, cx)
                {
                    window.focus(&self.focus, cx);
                }
                return;
            }
            let has_list = matches!(main.projects, ProjectsView::Loaded(_))
                && (main.issues.is_some()
                    || main.epics.is_some()
                    || main.board.is_some()
                    || main.backlog.is_some());
            if has_list {
                window.focus(&self.list_focus, cx);
                return;
            }
        }
        window.focus(&self.focus, cx);
    }

    fn settle_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prompt) = main_of(&self.snapshot).and_then(|main| main.sign_out_prompt.as_ref())
        {
            let opened = self.sign_out_prompt.pending_focus.replace(false);
            sign_out_prompt::hold_focus(prompt.deleting, opened, window, cx);
            return;
        } else if let Some(target) = self.sign_out_prompt.pending_return.borrow_mut().take() {
            match target {
                j4m_core::snapshot::SignOutReturnTarget::Sidebar => {
                    if !a11y::focus(sidebar::SIGN_OUT_ID, window, cx)
                        && !a11y::focus(header::MENU_ID, window, cx)
                    {
                        self.focus_fallback(main_of(&self.snapshot), window, cx);
                    }
                }
                j4m_core::snapshot::SignOutReturnTarget::Control(origin) => {
                    if !origin
                        .as_deref()
                        .is_some_and(|id| a11y::focus(id, window, cx))
                    {
                        self.focus_fallback(main_of(&self.snapshot), window, cx);
                    }
                }
            }
            return;
        }
        if let Some(id) = self.create_inputs.take_pending() {
            a11y::focus(&id, window, cx);
        } else if self.focus_due.get() {
            self.resolve_pending_focus(window, cx);
        } else if self.pending_focus.get().is_none() {
            self.follow_value_focus(window);
            self.follow_create_focus(window, cx);
            self.reveal_create_focus(window);
        }
    }

    fn resolve_pending_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_due.set(false);
        let pills = pills_of(&self.snapshot).map_or(&[][..], |(_, pills)| pills);
        let Some(target) = self
            .pending_focus
            .get()
            .filter(|&target| value_pills::drawn(target, pills))
        else {
            return;
        };
        self.pending_focus.set(None);
        let id = value_pills::target_id(self.bar(), target, pills, self.picker());
        if !a11y::focus(&id, window, cx) {
            window.focus(&self.list_focus, cx);
        }
    }

    fn homes(&self) -> Homes {
        Homes {
            root: self.focus.clone(),
            list: self.list_focus.clone(),
            epic: self.epics.pane_focus.clone(),
            dialog: self.create_focus.clone(),
        }
    }

    fn settle_epics_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = window.viewport_size().width;
        let homes = self.homes();
        if let Screen::Main(main) = &self.snapshot.screen {
            let covering = Layout::of(width, main.pane_open()).covering();
            self.epics.settle_focus(main, covering, &homes, window, cx);
        }
    }

    fn settle_drawer_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Screen::Main(main) = &self.snapshot.screen {
            self.drawer.settle_focus(main, window, cx);
        }
    }

    fn settle_pane_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let homes = self.homes();
        if let Screen::Main(main) = &self.snapshot.screen {
            let place = |control: &str, row: &str| {
                if main.board.is_some() || main.backlog.is_some() {
                    return self.bodies.place(main, control);
                }
                let at = issue_list::row_index(main.issues.as_ref()?, row)?;
                Some((self.rows.clone(), at))
            };
            let drawer = self.drawer.shown();
            self.pane_focus
                .settle(main, place, &homes, drawer, window, cx);
        }
    }

    pub(crate) fn create_view(&self) -> Option<&CreateView> {
        self.create()
    }

    pub(crate) fn send(&self, intent: Intent) {
        self.handle.send(intent);
    }

    fn create(&self) -> Option<&CreateView> {
        match &self.snapshot.screen {
            Screen::Main(main) => main.create.as_ref(),
            _ => None,
        }
    }

    fn sync_create(
        &mut self,
        before: Option<&MainView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = self.create().map(|create| create.revision);
        let none = self.create().is_some_and(|create| create.none.is_some());
        let was_none = std::mem::replace(&mut self.create_none, none);
        if revision == self.create_revision {
            if none && !was_none {
                window.focus(&self.create_focus, cx);
            }
            return;
        }
        let closed = revision.is_none();
        self.create_revision = revision;
        if closed {
            let opener = main_of(&self.snapshot)
                .filter(|main| main.view == ViewKind::Issues)
                .and_then(|main| epics_screen::returned(before, main))
                .and_then(|back| back.opener.clone());
            if !opener.is_some_and(|id| a11y::focus(&id, window, cx)) {
                window.focus(&self.list_focus, cx);
            }
            return;
        }
        self.create_summary
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.create_description
            .update(cx, |state, cx| state.set_value("", window, cx));
        let summary = self.create_summary.read(cx).focus_handle(cx);
        window.focus(&summary, cx);
    }

    fn filter_bar(&self) -> Option<(Bar, &FilterBarView)> {
        filter_bar_of(&self.snapshot)
    }

    fn filters(&self) -> Option<&FilterBarView> {
        self.filter_bar().map(|(_, filters)| filters)
    }

    fn bar(&self) -> Bar {
        self.filter_bar().map_or(Bar::Issues, |(bar, _)| bar)
    }

    fn pill_controls(&self, bar: Bar) -> PillControls<'_> {
        PillControls {
            bar,
            pending: &self.pending_focus,
            search: &self.pill_search,
            scroll: &self.pill_scroll.handle,
            label_press: &self.label_press,
        }
    }

    fn count_controls(&self, window: &Window) -> CountControls<'_> {
        CountControls {
            focus: &self.count_focus,
            focused: self.count_focus.is_focused(window),
            shown: self.count_tip.shown(),
            hover: Rc::clone(&self.count_hover),
        }
    }

    fn tick_controls(&self) -> TickControls<'_> {
        TickControls {
            pending: &self.pending_focus,
            press: &self.label_press,
            scroll: &self.tick_scroll,
        }
    }

    fn bar_controls(&self, window: &Window) -> BarControls<'_> {
        BarControls {
            inputs: Inputs {
                text: &self.filter,
                people: &self.people_search,
                pills: self.pill_controls(Bar::Board),
            },
            pickers: self.tick_controls(),
            count: self.count_controls(window),
        }
    }

    fn sync_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Screen::SignIn(view) = self.snapshot.screen.clone() else {
            return;
        };
        if self.form_revision != Some(view.form_revision) {
            self.form_revision = Some(view.form_revision);
            self.form
                .site
                .update(cx, |state, cx| state.set_value(view.site, window, cx));
            self.form
                .email
                .update(cx, |state, cx| state.set_value(view.email, window, cx));
        }
        if self.token_reset != Some(view.token_reset) {
            self.token_reset = Some(view.token_reset);
            self.form
                .token
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
    }

    fn focus_after_failed_read(&self, before: &Snapshot, held: Option<&str>) {
        if let (Some((bar, held_pills)), Some((_, now_pills))) =
            (pills_of(before), pills_of(&self.snapshot))
            && let Some(pill) = value_pills::newly_failed(held_pills, now_pills)
            && held.is_none_or(|held| value_pills::in_pill(bar, pill, held))
        {
            self.pending_focus.set(Some(FocusTarget::Retry(pill)));
        }
        if people_read_failed(before, &self.snapshot) && held.is_none_or(in_assignee_group) {
            self.pending_focus.set(Some(FocusTarget::AssigneeButton));
        }
    }

    fn clear_background_focus(&mut self) {
        self.pending_focus.set(None);
        self.focus_due.set(false);
        let _ = self.create_inputs.take_pending();
        for due in [
            &mut self.group_focus,
            &mut self.refused_focus,
            &mut self.properties.value_focus,
            &mut self.attach.button_focus,
        ] {
            due.forget();
        }
    }

    fn follow_background_focus(
        &mut self,
        before: &Snapshot,
        held: Option<&str>,
        prompt_blocks_focus: bool,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<String> {
        if prompt_blocks_focus {
            return None;
        }
        if self.pending_focus.get().is_some_and(|target| {
            value_pills::abandoned(target, pills_of(before), pills_of(&self.snapshot))
        }) {
            self.pending_focus.set(None);
        }
        let moved = held.and_then(|held| {
            end_focus::after_press(held, main_of(before)?, main_of(&self.snapshot)?)
        });
        if let Some(target) = &moved {
            self.group_focus.owe(target.clone(), window, cx);
        }
        if let Some(held) = held {
            let shown = refused_of(main_of(&self.snapshot)).is_some();
            let source = refused_of(main_of(before)).map(|line| line.source);
            if let Some(target) = refused_filter::returns_to(held, shown, source) {
                self.refused_focus.owe(target.to_owned(), window, cx);
            }
        }
        self.focus_after_failed_read(before, held);
        if let Some(held) = held
            && self
                .picker()
                .is_some_and(|picker| board_picker::lost_row(picker, held))
        {
            self.pending_focus.set(Some(FocusTarget::BoardFocused));
        }
        moved
    }

    pub fn apply(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let entering_main = matches!(snapshot.screen, Screen::Main(_))
            && !matches!(self.snapshot.screen, Screen::Main(_));
        let pane_was_open = self.pane_open();
        let list_before = self.snapshot_list();
        let held = a11y::focused_id(window);
        let palette_before = main_of(&self.snapshot)
            .and_then(|main| main.palette.as_ref())
            .map(|view| PaletteOrigin(view.origin.clone()));
        let prompt_was_open = self.sign_out_prompt_open();
        let before = std::mem::replace(&mut self.snapshot, snapshot);
        self.sign_out_prompt
            .apply(main_of(&self.snapshot), prompt_was_open);
        let prompt_blocks_focus = self
            .sign_out_prompt
            .blocks_background_focus(main_of(&self.snapshot));
        let moved =
            self.follow_background_focus(&before, held.as_deref(), prompt_blocks_focus, window, cx);
        let unowed = held.clone().filter(|_| moved.is_none());
        self.epics.apply(
            main_of(&before),
            main_of(&self.snapshot),
            unowed.clone(),
            prompt_blocks_focus,
        );
        self.drawer.follow(
            main_of(&before),
            main_of(&self.snapshot),
            prompt_blocks_focus,
        );
        self.pane_focus.apply(
            main_of(&before),
            main_of(&self.snapshot),
            unowed,
            prompt_blocks_focus,
        );
        let shown = main_of(&self.snapshot).and_then(|main| main.board.as_ref());
        let listed = main_of(&self.snapshot).and_then(|main| main.backlog.as_ref());
        if self.bodies.board.drag_left_the_board(shown)
            || self.bodies.backlog.drag_left_the_backlog(listed)
        {
            cx.stop_active_drag(window);
        }
        self.bodies
            .apply(main_of(&self.snapshot), prompt_blocks_focus, cx);
        if let Some(target) = &moved
            && let Some(main) = main_of(&self.snapshot)
            && let Some((rows, at)) = self.bodies.place(main, target)
        {
            windowed::scroll_to_item(&rows, at);
        }
        self.follow_held(held, window);
        if self.snapshot_list() != list_before {
            self.revealed = None;
        }
        let navigated = main_of(&self.snapshot)
            .and_then(|main| main.nav.as_ref())
            .is_some_and(|nav| nav.navigated);
        self.reveal_due = self.reveal_due || (!pane_was_open && self.pane_open() && !navigated);
        if entering_main {
            window.focus(&self.focus, cx);
        }
        self.sync_form(window, cx);
        self.sync_filter(window, cx);
        self.sync_pill_search(window, cx);
        self.sync_people_search(window, cx);
        self.sync_palette(palette_before, prompt_blocks_focus, window, cx);
        self.sync_create(main_of(&before), window, cx);
        self.sync_title(window, cx);
        self.sync_editor(window, cx);
        self.sync_status(prompt_blocks_focus, window, cx);
        let pane = match &self.snapshot.screen {
            Screen::Main(main) => main.pane.as_ref(),
            _ => None,
        };
        self.properties.sync(pane, &self.focus, window, cx);
        let homes = [&self.focus, &self.epics.main_focus, &self.epics.pane_focus];
        self.attach.sync(pane, &homes, window, cx);
        let view = self.create().cloned();
        self.create_inputs.sync(view.as_ref(), window, cx);
        if prompt_blocks_focus {
            self.clear_background_focus();
        } else {
            self.focus_due.set(self.pending_focus.get().is_some());
        }
        self.sync_rows(main_of(&before));
        if let Some(target) = moved {
            self.reveal_focus(&target);
        }
        self.follow_highlight();
        cx.notify();
    }

    fn reveal_focus(&self, target: &str) -> bool {
        let main = main_of(&self.snapshot);
        let in_issues = main
            .and_then(|main| main.issues.as_ref())
            .and_then(|issues| issue_list::index_of(issues, target));
        let in_epics = main
            .and_then(|main| main.epics.as_ref())
            .and_then(|epics| epic_list::index_of(epics, target));
        if let Some(at) = in_issues {
            self.rows.scroll_to_reveal_item(at);
        } else if let Some(at) = in_epics {
            self.epics.rows.scroll_to_reveal_item(at);
        } else if let Some(key) = child_rows::key_of(target)
            && let Some(at) = main
                .map(child_rows::keys)
                .and_then(|keys| keys.iter().position(|held| held == key))
        {
            self.epics.child_rows.want(key);
            self.epics.child_rows.reveal(&self.epics.reveal.scroll, at);
        } else {
            return false;
        }
        true
    }

    fn snapshot_list(&self) -> Option<(bool, usize)> {
        self.pane_list()
            .map(|open| (open.view.loading, open.view.rows.len()))
            .or_else(|| {
                self.candidates().map(|view| {
                    (
                        view.end
                            .as_ref()
                            .is_some_and(|end| matches!(end.end, ListEnd::Loading)),
                        view.rows.len(),
                    )
                })
            })
    }

    fn sync_rows(&self, before_main: Option<&MainView>) {
        let before = before_main.and_then(|main| main.issues.as_ref());
        let main = main_of(&self.snapshot);
        let issues = main.and_then(|main| main.issues.as_ref());
        self.keep_child_top(before_main, main);
        let count = issues.map_or(0, issue_list::entry_count);
        let top = self.rows.logical_scroll_top();
        windowed::sync(&self.rows, count, issue_list::ROW_HINT);
        let moved = before
            .filter(|_| windowed::scrolled(top))
            .and_then(|before| issue_list::entry_id(before, top.item_ix))
            .zip(issues)
            .and_then(|(id, issues)| issue_list::index_of(issues, &id));
        if let Some(item_ix) = moved.filter(|at| *at != top.item_ix) {
            self.rows.scroll_to(ListOffset {
                item_ix,
                offset_in_item: top.offset_in_item,
            });
        }
        let epics = main.and_then(|main| main.epics.as_ref());
        let before_epics = before_main.and_then(|main| main.epics.as_ref());
        if let Some(epics) = epics {
            let count = epic_list::entry_count(epics);
            let top = self.epics.rows.logical_scroll_top();
            windowed::sync(&self.epics.rows, count, issue_list::ROW_HINT);
            let moved = before_epics
                .filter(|_| windowed::scrolled(top))
                .and_then(|before| epic_list::entry_id(before, top.item_ix))
                .and_then(|id| epic_list::index_of(epics, &id));
            if let Some(item_ix) = moved.filter(|at| *at != top.item_ix) {
                self.epics.rows.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: top.offset_in_item,
                });
            }
        }
    }

    fn keep_child_top(&self, before: Option<&MainView>, now: Option<&MainView>) {
        let scroll = &self.epics.reveal.scroll;
        let Some((old, key)) = self
            .epics
            .child_rows
            .top_row(scroll)
            .and_then(|at| Some((at, child_rows::keys(before?).get(at)?.clone())))
        else {
            return;
        };
        let Some(new) =
            now.and_then(|main| child_rows::keys(main).iter().position(|held| *held == key))
        else {
            return;
        };
        if new != old {
            #[allow(clippy::cast_possible_wrap)]
            self.epics
                .child_rows
                .keep_top(scroll, new as isize - old as isize);
        }
    }

    fn follow_highlight(&mut self) {
        let shown = match &self.snapshot.screen {
            Screen::Main(main) => main.issues.as_ref().and_then(|issues| {
                issue_list::highlighted(issues).map(|key| {
                    let at = issue_list::row_index(issues, &key);
                    (key, at)
                })
            }),
            _ => None,
        };
        let key = shown.as_ref().map(|(key, _)| key.clone());
        if key != self.highlighted {
            if let Some((_, Some(at))) = shown {
                self.rows.scroll_to_reveal_item(at);
            }
            self.highlighted = key;
        }
    }

    fn reveal_cut_off_opener(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal_due = false;
        let Some(main) = main_of(&self.snapshot) else {
            return;
        };
        if pane_would_cover(window) {
            return;
        }
        let found = match main.view {
            ViewKind::Issues => main.issues.as_ref().and_then(|issues| {
                let key = issue_list::highlighted(issues)?;
                Some((self.rows.clone(), issue_list::row_index(issues, &key)?))
            }),
            ViewKind::Epics => main
                .epics
                .as_ref()
                .and_then(epic_list::selected)
                .map(|(_, at)| (self.epics.rows.clone(), at)),
            ViewKind::Board => a11y::focused_id(window).and_then(|id| {
                cx.notify();
                self.bodies.show_column(main, &id)
            }),
        };
        let Some((rows, at)) = found else {
            return;
        };
        if !shows_whole(&rows, at) {
            rows.scroll_to_reveal_item(at);
            cx.notify();
        }
    }

    fn message_line(&self, cx: &gpui::App) -> gpui::AnyElement {
        match &self.snapshot.message {
            Some(message) => {
                let role = match message.kind {
                    MessageKind::Confirmation => Role::Status,
                    MessageKind::Failure => Role::Alert,
                };
                let color = match message.kind {
                    MessageKind::Confirmation => success_text(cx),
                    MessageKind::Failure => danger_text(cx),
                };
                let text = note("message", role, &message.text)
                    .min_w_0()
                    .text_color(color);
                let mut line = toast(cx).child(text);
                if let Some(key) = &message.browse {
                    line = line.child(
                        button("message-open-in-browser", &message.browse_label)
                            .height(26.)
                            .on_click(send(
                                &self.handle,
                                Intent::OpenInBrowser { key: key.clone() },
                            )),
                    );
                }
                if let Some(opens) = &message.open {
                    line = line.child(
                        button("message-open", strings::OPEN)
                            .linked()
                            .height(26.)
                            .on_click(send(&self.handle, open_intent(opens))),
                    );
                }
                if message.dismiss {
                    line = line.child(
                        button("message-dismiss", strings::DISMISS)
                            .height(26.)
                            .on_click(send(&self.handle, Intent::DismissMessage)),
                    );
                }
                line.into_any_element()
            }
            None => region("message", strings::MESSAGE_SLOT, Role::Status).into_any_element(),
        }
    }

    fn pane_open(&self) -> bool {
        self.pane().is_some()
    }

    fn field_followers(&self, shell: &WeakEntity<Shell>) -> [Option<Canvas<()>>; 3] {
        let free = !self.palette_open()
            && !self
                .sign_out_prompt
                .blocks_background_focus(main_of(&self.snapshot));
        [
            self.open_title()
                .filter(|_| free)
                .map(|_| after_prepaint(shell, Shell::follow_title_focus)),
            property_edit::open_input(self.pane())
                .filter(|_| free)
                .map(|_| after_prepaint(shell, Shell::follow_input_focus)),
            self.pane_list()
                .filter(|_| free)
                .map(|_| after_prepaint(shell, Shell::follow_list_focus))
                .or_else(|| {
                    self.candidates()
                        .filter(|_| free)
                        .map(|_| after_prepaint(shell, Shell::follow_candidates_focus))
                }),
        ]
    }

    fn palette_layer(&self, cx: &gpui::App) -> Option<gpui::AnyElement> {
        main_of(&self.snapshot)
            .and_then(|main| main.palette.as_ref())
            .map(|view| {
                palette::render(
                    view,
                    &self.palette.search,
                    &self.palette.scroll.handle,
                    &self.handle,
                    cx,
                )
                .into_any_element()
            })
    }

    fn palette_open(&self) -> bool {
        main_of(&self.snapshot).is_some_and(|main| main.palette.is_some())
    }

    fn sign_out_prompt_open(&self) -> bool {
        main_of(&self.snapshot).is_some_and(|main| main.sign_out_prompt.is_some())
    }

    fn blocks_palette(&self) -> bool {
        self.create().is_some()
            || self.sign_out_prompt_open()
            || self.open_list().is_some()
            || self.tick_list_open()
            || self.picker().is_some_and(|picker| picker.open)
            || self.move_menu().is_some()
            || self.pane_list().is_some()
            || self.candidates().is_some()
    }

    fn epic_pane_open(&self) -> bool {
        self.pane().is_some_and(|pane| pane.epic_parts.is_some())
    }

    fn main_area(&self, main: &MainView, layout: &Layout, window: &Window, cx: &gpui::App) -> Div {
        let mut area = v_flex().flex_1().h_full().min_h_0();
        match &main.projects {
            ProjectsView::Failed(message) => {
                area = area.child(div().p_3().child(
                    note("projects-error", Role::Alert, message).text_color(cx.theme().danger),
                ));
            }
            ProjectsView::NoProject => {
                area = area.child(div().p_3().child(note(
                    "no-project",
                    Role::Status,
                    copy::NO_PROJECT,
                )));
            }
            ProjectsView::Loading => {
                area = area.child(div().p_3().child(note(
                    "main-loading",
                    Role::Status,
                    strings::LOADING_PROJECTS,
                )));
            }
            ProjectsView::Loaded(_) => {
                if let Some(issues) = &main.issues {
                    let controls = issue_list::Controls {
                        row_fit: layout.row_fit(),
                        rows: &self.rows,
                        list_focus: &self.list_focus,
                        pickers: self.tick_controls(),
                        inputs: Inputs {
                            text: &self.filter,
                            people: &self.people_search,
                            pills: self.pill_controls(Bar::Issues),
                        },
                        list_focused: self.list_focus.is_focused(window),
                        count: self.count_controls(window),
                    };
                    area = area.child(issue_list::render(issues, &controls, &self.handle, cx));
                }
                if let Some(epics) = &main.epics {
                    let controls = epic_list::Controls {
                        rows: &self.epics.rows,
                        list_focus: &self.list_focus,
                        list_focused: self.list_focus.is_focused(window),
                        row_fit: layout.row_fit(),
                        narrow: layout.band == Band::Narrow,
                    };
                    area = area.child(epic_list::render(epics, &controls, &self.handle, cx));
                }
                if let Some(board) = &main.board {
                    let controls = board::Controls {
                        bar: self.bar_controls(window),
                        scroll: &self.bodies.board,
                        focus: &self.list_focus,
                        focused: self.list_focus.is_focused(window),
                    };
                    area = area.child(board::render(board, &controls, &self.handle, cx));
                }
                if let Some(shown) = &main.backlog {
                    let controls = backlog::Controls {
                        bar: self.bar_controls(window),
                        scroll: &self.bodies.backlog,
                        focus: &self.list_focus,
                        focused: self.list_focus.is_focused(window),
                        list_width: layout.list_width,
                        menu: backlog_menu::MenuControls {
                            scroll: self.menu_scroll.handle.clone(),
                            max_height: popover_list_height(window),
                        },
                    };
                    area = area.child(backlog::render(shown, &controls, &self.handle, cx));
                }
            }
        }
        area
    }

    fn sidebar(
        &self,
        main: &MainView,
        chosen: Option<sidebar::Chosen>,
        cx: &gpui::App,
    ) -> impl IntoElement {
        let sign_out = if main.signing_out {
            sidebar::SignOutState::SigningOut
        } else if main
            .sign_out_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.deleting)
        {
            sidebar::SignOutState::DeletingCopy
        } else {
            sidebar::SignOutState::Ready
        };
        let view = Sidebar {
            projects: &main.projects,
            view: main.view,
            sign_out,
            settings_open: main.settings.is_some(),
            chosen,
        };
        sidebar::render(view, &self.handle, cx)
    }

    fn column(
        &self,
        main: &MainView,
        layout: &Layout,
        covering_pane: Option<gpui::AnyElement>,
        shell: &WeakEntity<Shell>,
        window: &Window,
        cx: &gpui::App,
    ) -> impl IntoElement {
        let menu = (layout.band == Band::Narrow).then(|| {
            let shell = shell.clone();
            Menu {
                open: self.drawer.shown(),
                toggle: Rc::new(move |_, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.drawer.toggle();
                            cx.notify();
                        })
                        .ok();
                }),
            }
        });
        let body = match covering_pane {
            Some(pane) => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(pane)
                .into_any_element(),
            None => self.main_area(main, layout, window, cx).into_any_element(),
        };
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .min_h_0()
            .child(header::render(
                main.header.as_ref(),
                menu,
                layout.band,
                main.epics.as_ref().map(|epics| epics.new_epic),
                &self.attach.refresh_bounds,
                &self.handle,
                cx,
            ))
            .children(self.snapshot.copy_delete_banner.as_ref().map(|banner| {
                delete_banner(&banner.text, self.banner_live_for(BannerScreen::Main), cx)
            }))
            .children(header::tab_row(
                main.header.as_ref(),
                &self.handle,
                PickerControls {
                    pending: &self.pending_focus,
                    scroll: &self.picker_scroll.handle,
                    press: &self.label_press,
                    max_height: popover_list_height(window),
                    max_width: px(layout.view_width - PICKER_INSET),
                    text: window.text_system(),
                },
                cx,
            ))
            .child(body)
    }

    fn drawer_layers(
        &self,
        main: &MainView,
        shell: &WeakEntity<Shell>,
        cx: &gpui::App,
    ) -> [gpui::AnyElement; 2] {
        let dismiss = shell.clone();
        let scrim = div()
            .id(SCRIM_ID)
            .debug_selector(|| SCRIM_ID.to_owned())
            .absolute()
            .inset_0()
            .occlude()
            .bg(cx.theme().overlay)
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                dismiss
                    .update(cx, |shell, cx| {
                        shell.drawer.dismiss(window, cx);
                        cx.notify();
                    })
                    .ok();
                cx.stop_propagation();
            });
        let shell = shell.clone();
        let chosen: sidebar::Chosen = Rc::new(move |window, cx| {
            shell
                .update(cx, |shell, cx| {
                    shell.drawer.hide();
                    window.focus(&shell.list_focus, cx);
                    cx.notify();
                })
                .ok();
        });
        let overlay = div()
            .id("sidebar-overlay")
            .debug_selector(|| "sidebar-overlay".to_owned())
            .absolute()
            .top(px(header::HEIGHT + 1.))
            .left_0()
            .bottom_0()
            .occlude()
            .bg(cx.theme().background)
            .shadow_lg()
            .child(self.sidebar(main, Some(chosen), cx));
        [scrim.into_any_element(), overlay.into_any_element()]
    }

    fn main(
        &self,
        main: &MainView,
        shell: &WeakEntity<Shell>,
        window: &Window,
        cx: &gpui::App,
    ) -> impl IntoElement {
        let layout = Layout::of(window.viewport_size().width, main.pane_open());
        let fit = PaneFit {
            back: main
                .nav
                .as_ref()
                .filter(|_| layout.covering())
                .map(|nav| nav.back.as_str()),
            width: layout.beside_width(),
            columns: layout.columns(),
        };
        let pane = main.pane.as_ref().map(|pane| {
            let fields = PaneFields {
                title: &self.title,
                editor: EditorParts {
                    field: &self.content_editor,
                    preview: &self.editor_preview,
                },
                properties: &self.properties,
            };
            match &pane.epic_parts {
                Some(parts) => {
                    let controls = epic_pane::Controls {
                        focus: &self.epics.pane_focus,
                        focused: self.epics.pane_focus.is_focused(window),
                        main_focus: &self.epics.main_focus,
                        main_focused: self.epics.main_focus.is_focused(window),
                        reveal: &self.epics.reveal,
                        attach: &self.attach,
                        fit,
                        held: self.epics.child_focus.held(),
                        child_rows: &self.epics.child_rows,
                    };
                    epic_pane::render(pane, parts, &fields, &controls, &self.handle, cx)
                        .into_any_element()
                }
                None => {
                    detail_pane::render(pane, &fields, &self.pane_reveal, fit, &self.handle, cx)
                        .into_any_element()
                }
            }
        });
        let pane = match &main.settings {
            Some(view) => Some(settings::render(
                view,
                PaneFit { back: None, ..fit },
                layout.covering(),
                &self.settings.trap,
                &self.handle,
                cx,
            )),
            None => pane,
        };
        let (covering, beside) = if layout.covering() {
            (pane, None)
        } else {
            (None, pane)
        };
        let mut layers = h_flex().relative().flex_1().min_h_0().w_full();
        if layout.sidebar_docked() {
            layers = layers.child(self.sidebar(main, None, cx));
        }
        layers = layers
            .child(self.column(main, &layout, covering, shell, window, cx))
            .children(beside);
        if let Some(create) = &main.create {
            let controls = DialogControls {
                summary: &self.create_summary,
                description: &self.create_description,
                focus: &self.create_focus,
                inputs: &self.create_inputs.inputs,
                search: &self.create_inputs.search,
                list_scroll: &self.create_inputs.list_scroll.handle,
                scroll: &self.create_inputs.scroll,
                rows: &self.create_inputs.rows,
                viewport: window.viewport_size(),
            };
            layers = layers.child(create::render(create, &controls, &self.handle, cx));
        }
        if layout.band == Band::Narrow && self.drawer.shown() {
            layers = layers.children(self.drawer_layers(main, shell, cx));
        }
        if let Some(prompt) = &main.sign_out_prompt {
            layers = layers.child(sign_out_prompt::render(
                prompt,
                &self.sign_out_prompt.focus,
                &self.handle,
                cx,
            ));
        }
        layers
    }
}

fn filter_bar_of(snapshot: &Snapshot) -> Option<(Bar, &FilterBarView)> {
    let main = main_of(snapshot)?;
    let board = main.board.as_ref().and_then(|board| board.bar.as_ref());
    let backlog = main.backlog.as_ref().and_then(|shown| shown.bar.as_ref());
    if let Some(held) = board.or(backlog) {
        return Some((Bar::Board, &held.filters));
    }
    let issues = main.issues.as_ref()?;
    Some((Bar::Issues, &issues.toolbar.filters))
}

fn refused_of(main: Option<&MainView>) -> Option<&RefusedFilterView> {
    let main = main?;
    let board = main.board.as_ref().and_then(|board| board.bar.as_ref());
    let backlog = main.backlog.as_ref().and_then(|shown| shown.bar.as_ref());
    if let Some(held) = board.or(backlog) {
        return held.refused.as_ref();
    }
    main.issues.as_ref()?.refused.as_ref()
}

fn pills_of(snapshot: &Snapshot) -> Option<(Bar, &[PillView])> {
    filter_bar_of(snapshot).map(|(bar, filters)| (bar, &filters.pills[..]))
}

fn main_of(snapshot: &Snapshot) -> Option<&MainView> {
    match &snapshot.screen {
        Screen::Main(main) => Some(main),
        _ => None,
    }
}

fn dismiss_tip(shell: &gpui::WeakEntity<Shell>, cx: &mut gpui::App) {
    shell
        .update(cx, |shell, cx| {
            shell.count_tip.dismiss();
            cx.notify();
        })
        .ok();
}

fn tab_actions<E: gpui::InteractiveElement>(root: E, cx: &mut Context<Shell>) -> E {
    root.on_action(cx.listener(|shell, _: &body_walk::Next, window, cx| {
        shell.tab(Way::Forward, window, cx);
    }))
    .on_action(cx.listener(|shell, _: &body_walk::Previous, window, cx| {
        shell.tab(Way::Back, window, cx);
    }))
}

fn after_prepaint(
    shell: &WeakEntity<Shell>,
    run: fn(&mut Shell, &mut Window, &mut Context<Shell>),
) -> Canvas<()> {
    let shell = shell.clone();
    canvas(
        move |_, window, app| {
            window.defer(app, move |window, app| {
                shell.update(app, |shell, cx| run(shell, window, cx)).ok();
            });
        },
        |_, (), _, _| {},
    )
    .size_0()
}

struct PaneList<'a> {
    view: &'a ListView,
    prefix: &'static str,
    actions: &'static ListActions,
    search: &'a InlineInput<(String, String)>,
}

struct SyncedEditor {
    prefix: String,
    revision: u64,
    tab: Tab,
}

struct OpenEditor<'a> {
    key: &'a str,
    content: &'a ContentView,
    view: &'a EditorView,
}

struct EditorKeys {
    key: String,
    field: String,
    prefix: String,
    text: Entity<TextareaState>,
}

impl EditorKeys {
    fn press(
        &self,
        handle: &CoreHandle,
        keystroke: &gpui::Keystroke,
        window: &Window,
        cx: &mut gpui::App,
    ) -> bool {
        let submit = keystroke.key == "enter"
            && (keystroke.modifiers.control || keystroke.modifiers.platform);
        let cancel = keystroke.key == "escape" && !keystroke.modifiers.modified();
        let (key, field) = (self.key.clone(), self.field.clone());
        if cancel {
            handle.send(Intent::CancelContentEdit { key, field });
        } else if submit {
            let text = self.text.read(cx).value().to_string();
            handle.send(Intent::SubmitContent { key, field, text });
        } else {
            return focus_within(&self.prefix, window);
        }
        cx.stop_propagation();
        true
    }
}

fn toast(cx: &gpui::App) -> Div {
    h_flex()
        .debug_selector(|| "message-toast".to_owned())
        .occlude()
        .min_w_0()
        .gap_2()
        .px(px(14.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_size(px(13.))
        .shadow_lg()
}

fn floating(message: gpui::AnyElement) -> impl IntoElement {
    deferred(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(TOAST_BOTTOM))
            .flex()
            .justify_center()
            .px_4()
            .child(message),
    )
    .with_priority(TOAST_PRIORITY)
}

fn open_intent(opens: &Opens) -> Intent {
    match opens {
        Opens::Issue(key) => Intent::OpenCreated { key: key.clone() },
        Opens::Epic { project, key } => Intent::OpenCreatedEpic {
            project: project.clone(),
            key: key.clone(),
        },
        Opens::Child {
            project,
            view,
            epic,
            key,
        } => Intent::OpenCreatedChild {
            project: project.clone(),
            view: *view,
            epic: epic.clone(),
            key: key.clone(),
        },
    }
}

fn focused_row(listed: &BacklogView, window: &Window) -> Option<String> {
    let focused = a11y::focused_id(window)?;
    let key = backlog::control_row(&focused)?;
    backlog::rows(listed)
        .into_iter()
        .any(|row| row.key == key)
        .then(|| key.to_owned())
}

fn focus_within(prefix: &str, window: &Window) -> bool {
    a11y::focused_id(window).is_some_and(|id| {
        id.strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('-'))
    })
}

struct Pasting {
    focus: FocusHandle,
    field: Entity<InputState>,
    breaks: &'static [char],
    blank: &'static str,
}

impl Pasting {
    fn paste(&self, window: &mut Window, cx: &mut gpui::App) {
        if !self.focus.is_focused(window) {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let line = text.replace(self.breaks, self.blank);
        self.field
            .update(cx, |state, cx| state.replace(line, window, cx));
        cx.stop_propagation();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneKeys {
    Closed,
    Unread,
    Shown,
}

impl PaneKeys {
    fn of(main: Option<&MainView>) -> Self {
        let pane = main.and_then(|main| main.pane.as_ref());
        match pane.map(|pane| &pane.body) {
            None => Self::Closed,
            Some(PaneBody::Shown { .. }) => Self::Shown,
            Some(_) => Self::Unread,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Subject {
    Issue,
    Epic,
}

#[derive(Clone, Copy)]
struct Shown {
    board: bool,
    sidebar: bool,
    covering: bool,
}

#[derive(Clone, Copy)]
struct EpicKeys {
    pane_open: bool,
    new_epic: bool,
}

struct InlineKeys {
    focus: FocusHandle,
    cancel: Option<Intent>,
}

struct PaletteOrigin(Option<String>);

struct PaletteState {
    search: Entity<InputState>,
    scroll: HighlightScroll,
    revision: Option<u64>,
}

impl PaletteState {
    fn new(
        handle: &Rc<CoreHandle>,
        subscriptions: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let search = option_list::search_box_with(
            copy::PALETTE_COMMAND_PLACEHOLDER,
            palette::ACTIONS.choose_highlighted.clone(),
            subscriptions,
            handle,
            window,
            cx,
            |shell, text| {
                Intent::Palette(PaletteIntent::Search {
                    text,
                    revision: shell.palette.revision.unwrap_or_default(),
                })
            },
        );
        Self {
            search,
            scroll: HighlightScroll::default(),
            revision: None,
        }
    }
}

#[derive(Clone, Copy)]
struct SettingsKeys {
    covering: bool,
}

struct PaletteGate {
    open: bool,
    blocked: bool,
}

struct Keys {
    handle: Rc<CoreHandle>,
    focus: FocusHandle,
    list_focus: FocusHandle,
    filter_focus: FocusHandle,
    count_focus: FocusHandle,
    epic_main: FocusHandle,
    status_focus: FocusHandle,
    inline: [InlineKeys; 2],
    editor: Option<EditorKeys>,
    shell: WeakEntity<Shell>,
    pane: PaneKeys,
    listing: Option<Intent>,
    subject: Subject,
    in_main: bool,
    epics: Option<EpicKeys>,
    shown: Shown,
    settings: Option<SettingsKeys>,
    clear_selection: Option<Intent>,
    create: Option<CreateView>,
    filters_enabled: bool,
    tip_shown: bool,
    palette: PaletteGate,
    sign_out_prompt: Option<bool>,
}

impl Keys {
    fn press(
        &self,
        keystroke: &gpui::Keystroke,
        is_held: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if !self.in_main {
            return;
        }
        if keystroke.key == "escape" && cx.has_active_drag() {
            cx.stop_active_drag(window);
            cx.stop_propagation();
            return;
        }
        if let Some(deleting) = self.sign_out_prompt {
            self.press_in_sign_out_prompt(deleting, keystroke, cx);
            return;
        }
        if self.press_palette_chord(keystroke, is_held, window, cx) {
            return;
        }
        if self.create.is_some() {
            self.press_in_dialog(keystroke, window, cx);
            return;
        }
        let modified = keystroke.modifiers.modified();
        if self.filter_focus.is_focused(window) {
            if keystroke.key == "escape" && !modified {
                window.focus(&self.list_focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        if let Some(inline) = self
            .inline
            .iter()
            .find(|inline| inline.focus.is_focused(window))
        {
            if modified {
                return;
            }
            if keystroke.key == "escape"
                && let Some(cancel) = inline.cancel.clone()
            {
                self.handle.send(cancel);
            }
            if matches!(keystroke.key.as_str(), "escape" | "enter") {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(editor) = &self.editor
            && editor.press(&self.handle, keystroke, window, cx)
        {
            return;
        }
        if self.shown.sidebar {
            if modified {
                return;
            }
            match keystroke.key.as_str() {
                "escape" => {
                    match &self.listing {
                        Some(close) => self.handle.send(close.clone()),
                        None => self.dismiss_menu(window, cx),
                    }
                    cx.stop_propagation();
                }
                "j" | "down" => self.step_sidebar(true, window, cx),
                "k" | "up" => self.step_sidebar(false, window, cx),
                _ => {}
            }
            return;
        }
        if let Some(settings) = self.settings
            && settings.covering
        {
            if keystroke.key == "escape" && !modified {
                self.close_settings(cx);
            }
            return;
        }
        if self.shown.board && self.press_on_cards(keystroke, window, cx) {
            return;
        }
        if modified {
            return;
        }
        if window
            .focused(cx)
            .is_some_and(|focused| focused.is_focused(window) && a11y::text_input_focused(window))
        {
            return;
        }
        if self.settings.is_some() && keystroke.key == "escape" && self.takes_escape(window) {
            self.close_settings(cx);
            return;
        }
        match (self.epics, self.shown.board) {
            (Some(epics), _) => self.press_in_epics(epics, keystroke, window, cx),
            (None, true) => self.press_in_board(keystroke, window, cx),
            (None, false) => self.press_on_list(keystroke, window, cx),
        }
    }

    fn press_in_sign_out_prompt(
        &self,
        deleting: bool,
        keystroke: &gpui::Keystroke,
        cx: &mut gpui::App,
    ) {
        if deleting {
            cx.stop_propagation();
            return;
        }
        let modified = keystroke.modifiers.modified();
        if keystroke.key == "escape" && !modified {
            self.handle.send(Intent::CancelSignOut);
            cx.stop_propagation();
            return;
        }
        if matches!(keystroke.key.as_str(), "enter" | "space") && !modified {
            return;
        }
        cx.stop_propagation();
    }

    fn press_palette_chord(
        &self,
        keystroke: &gpui::Keystroke,
        is_held: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        let chord = palette::chord(keystroke, cfg!(target_os = "macos"));
        if self.palette.open {
            let escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
            if chord.is_some() || escape {
                if !is_held {
                    let intent = match chord {
                        Some(mode) => PaletteIntent::Chord { mode },
                        None => PaletteIntent::Close,
                    };
                    self.handle.send(Intent::Palette(intent));
                }
                cx.stop_propagation();
            }
            return true;
        }
        let Some(mode) = chord else {
            return false;
        };
        if self.palette.blocked || cx.has_active_drag() {
            return true;
        }
        if !is_held {
            let context = self
                .shell
                .update(cx, |shell, _| shell.palette_context(window))
                .ok();
            if let Some(context) = context {
                self.handle
                    .send(Intent::Palette(PaletteIntent::Open { context, mode }));
            }
        }
        cx.stop_propagation();
        true
    }

    fn press_in_board(&self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut gpui::App) {
        match keystroke.key.as_str() {
            "escape" if self.clear_selection.is_some() && !self.closes_a_tip(window) => {
                if let Some(clear) = &self.clear_selection {
                    self.handle.send(clear.clone());
                }
                cx.stop_propagation();
            }
            "j" | "k" | "up" | "down" => {
                if self.subject == Subject::Epic && self.scroll_epic_pane(keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }
            "enter" => {}
            _ => self.press_on_list(keystroke, window, cx),
        }
    }

    fn press_on_cards(
        &self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        let handled = self
            .shell
            .update(cx, |shell, cx| {
                shell.press_on_cards(keystroke, window, cx)
                    || shell.press_row_key(keystroke, window)
            })
            .unwrap_or(false);
        if handled {
            cx.stop_propagation();
        }
        handled
    }

    fn takes_escape(&self, window: &Window) -> bool {
        let inside = a11y::focused_id(window).is_some_and(|id| id.starts_with(settings::PREFIX));
        inside || (self.clear_selection.is_none() && !self.closes_a_tip(window))
    }

    fn close_settings(&self, cx: &mut gpui::App) {
        self.handle.send(Intent::CloseSettings);
        cx.stop_propagation();
    }

    fn step_sidebar(&self, down: bool, window: &mut Window, cx: &mut gpui::App) {
        self.shell
            .update(cx, |shell, cx| {
                if let Some(main) = main_of(&shell.snapshot) {
                    sidebar::step(main, down, window, cx);
                }
            })
            .ok();
        cx.stop_propagation();
    }

    fn dismiss_menu(&self, window: &mut Window, cx: &mut gpui::App) {
        self.shell
            .update(cx, |shell, cx| {
                shell.drawer.dismiss(window, cx);
                cx.notify();
            })
            .ok();
        cx.stop_propagation();
    }

    fn press_in_epics(
        &self,
        epics: EpicKeys,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if epics.pane_open && self.scroll_epic_pane(keystroke, window, cx) {
            cx.stop_propagation();
            return;
        }
        if keystroke.key == "c"
            && epics.new_epic
            && self.listing.is_none()
            && !self.status_focus.contains_focused(window, cx)
        {
            self.handle.send(Intent::OpenEpicCreate {
                opener: a11y::focused_id(window),
            });
            cx.stop_propagation();
            return;
        }
        let shown = self.pane != PaneKeys::Closed;
        if shown && self.press_pane_keys(keystroke, window, cx) {
            return;
        }
        match keystroke.key.as_str() {
            "escape" if epics.pane_open => self.handle.send(Intent::ClosePane),
            _ => self.move_or_open(keystroke, window, cx),
        }
    }

    fn scroll_epic_pane(
        &self,
        keystroke: &gpui::Keystroke,
        window: &Window,
        cx: &mut gpui::App,
    ) -> bool {
        self.epic_main.contains_focused(window, cx)
            && self
                .shell
                .update(cx, |shell, cx| {
                    let scrolled = shell.epics.scroll_pane(&keystroke.key);
                    if scrolled {
                        cx.notify();
                    }
                    scrolled
                })
                .unwrap_or(false)
    }

    fn move_or_open(&self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut gpui::App) {
        if self.shown.covering {
            return;
        }
        match keystroke.key.as_str() {
            "j" | "down" => self.move_highlight(Intent::HighlightNext, window, cx),
            "k" | "up" => self.move_highlight(Intent::HighlightPrevious, window, cx),
            "enter" if self.focus.is_focused(window) || self.list_focus.is_focused(window) => {
                self.handle.send(Intent::OpenHighlighted);
            }
            _ => {}
        }
    }

    fn move_highlight(&self, intent: Intent, window: &mut Window, cx: &mut gpui::App) {
        if self.list_focus.contains_focused(window, cx) {
            window.focus(&self.list_focus, cx);
        }
        self.handle.send(intent);
    }

    fn press_in_dialog(
        &self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if self.choose_by_arrow(keystroke, window, cx) || self.list_key(keystroke, window) {
            cx.stop_propagation();
            return;
        }
        let submit = keystroke.key == "enter"
            && (keystroke.modifiers.control || keystroke.modifiers.platform);
        if keystroke.key == "escape" {
            self.handle.send(Intent::CloseCreate);
        } else if submit {
            self.handle.send(Intent::SubmitCreate);
        }
        if keystroke.key == "escape" || submit {
            cx.stop_propagation();
        }
    }

    fn list_key(&self, keystroke: &gpui::Keystroke, window: &Window) -> bool {
        let Some(create) = &self.create else {
            return false;
        };
        if keystroke.key == "escape" && create.list.is_some() {
            self.handle.send(Intent::CloseCreateList);
            return true;
        }
        if keystroke.key != "down" || keystroke.modifiers.modified() {
            return false;
        }
        let field = a11y::focused_id(window).and_then(|id| {
            id.strip_prefix("create-field-")
                .and_then(|rest| rest.strip_suffix("-picker"))
                .map(str::to_owned)
        });
        field.is_some_and(|id| {
            self.handle.send(Intent::OpenCreateList { id });
            true
        })
    }

    fn choose_by_arrow(
        &self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        const TYPE_PREFIX: &str = "create-type-";
        let forward = match keystroke.key.as_str() {
            "right" | "down" => true,
            "left" | "up" => false,
            _ => return false,
        };
        if keystroke.modifiers.modified() {
            return false;
        }
        let Some(create) = &self.create else {
            return false;
        };
        let Some(current) =
            a11y::focused_id(window).and_then(|id| id.strip_prefix(TYPE_PREFIX).map(str::to_owned))
        else {
            return false;
        };
        if create.busy() {
            return true;
        }
        if let Some(next) = create.neighbour(&current, forward) {
            self.handle
                .send(Intent::ChooseCreateType { id: next.clone() });
            a11y::focus(&format!("{TYPE_PREFIX}{next}"), window, cx);
        }
        true
    }

    fn press_on_list(&self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut gpui::App) {
        if self.subject == Subject::Epic && self.scroll_epic_pane(keystroke, window, cx) {
            cx.stop_propagation();
            return;
        }
        match keystroke.key.as_str() {
            "/" if self.filters_enabled => {
                self.shell
                    .update(cx, |shell, cx| shell.focus_filter(window, cx))
                    .ok();
                window.prevent_default();
                cx.stop_propagation();
            }
            "c" => {
                self.handle.send(Intent::OpenCreate);
                cx.stop_propagation();
            }
            "j" | "down" | "k" | "up" | "enter" => self.move_or_open(keystroke, window, cx),
            "escape" if self.closes_a_tip(window) => {
                dismiss_tip(&self.shell, cx);
                cx.stop_propagation();
            }
            _ => {
                self.press_pane_keys(keystroke, window, cx);
            }
        }
    }

    fn closes_a_tip(&self, window: &Window) -> bool {
        self.tip_shown && self.count_focus.is_focused(window)
    }

    fn press_pane_keys(
        &self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> bool {
        if keystroke.key == "escape"
            && let Some(close) = &self.listing
        {
            self.handle.send(close.clone());
            cx.stop_propagation();
            return true;
        }
        match keystroke.key.as_str() {
            "escape" if self.pane != PaneKeys::Closed => self.handle.send(Intent::ClosePane),
            "s" if self.pane == PaneKeys::Shown => {
                window.focus(&self.status_focus, cx);
                cx.stop_propagation();
            }
            key if self.pane != PaneKeys::Closed => {
                let Some(lead) = lead_for(key) else {
                    return false;
                };
                self.handle.send(Intent::OpenLead { lead });
                window.prevent_default();
                cx.stop_propagation();
            }
            _ => return false,
        }
        true
    }
}

enum CardKey {
    Select(Step),
    Move { left: bool },
}

impl CardKey {
    fn of(keystroke: &gpui::Keystroke) -> Option<Self> {
        let held = keystroke.modifiers;
        if held.control || held.alt || held.platform {
            return None;
        }
        Some(match (keystroke.key.as_str(), held.shift) {
            ("up", _) | ("k", false) => Self::Select(Step::Up),
            ("down", _) | ("j", false) => Self::Select(Step::Down),
            ("left" | "h", false) => Self::Select(Step::Left),
            ("right" | "l", false) => Self::Select(Step::Right),
            ("left", true) => Self::Move { left: true },
            ("right", true) => Self::Move { left: false },
            _ => return None,
        })
    }
}

fn lead_for(key: &str) -> Option<Lead> {
    match key {
        "a" => Some(Lead::Assignee),
        "p" => Some(Lead::Priority),
        "e" => Some(Lead::Epic),
        "l" => Some(Lead::Labels),
        _ => None,
    }
}

impl Shell {
    fn sync_banner_live(&mut self) {
        let screen = match &self.snapshot.screen {
            Screen::Checking => None,
            Screen::SignIn(_) => Some(BannerScreen::SignIn),
            Screen::Main(_) => Some(BannerScreen::Main),
        };
        let Some((screen, banner)) = screen.zip(self.snapshot.copy_delete_banner.as_ref()) else {
            self.banner_live = None;
            return;
        };
        let serial = banner.serial;
        match self.banner_live {
            Some((held, BannerLive::On(prev))) if held == serial && prev != screen => {
                self.banner_live = Some((serial, BannerLive::Silent));
            }
            Some((held, BannerLive::Silent)) if held == serial => {}
            Some((held, BannerLive::On(prev))) if held == serial && prev == screen => {}
            _ => {
                self.banner_live = Some((serial, BannerLive::On(screen)));
            }
        }
    }

    fn banner_live_for(&self, screen: BannerScreen) -> bool {
        matches!(self.banner_live, Some((_, BannerLive::On(on))) if on == screen)
    }

    fn render_body(
        &self,
        shell: &WeakEntity<Shell>,
        window: &Window,
        cx: &gpui::App,
    ) -> gpui::AnyElement {
        match &self.snapshot.screen {
            Screen::Checking => v_flex()
                .flex_1()
                .p_6()
                .child(note("checking", Role::Status, strings::CHECKING_SESSION))
                .into_any_element(),
            Screen::SignIn(view) => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .children(self.snapshot.copy_delete_banner.as_ref().map(|banner| {
                    delete_banner(&banner.text, self.banner_live_for(BannerScreen::SignIn), cx)
                }))
                .child(v_flex().flex_1().items_center().child(session::render(
                    view,
                    &self.form,
                    &self.handle,
                    cx,
                )))
                .into_any_element(),
            Screen::Main(main) => self.main(main, shell, window, cx).into_any_element(),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        self.leave_last_frame(window);
        self.bodies.frame_starts();
        if Band::of(width) != Band::Narrow {
            self.drawer.hide();
        }
        let covering = main_of(&self.snapshot)
            .is_some_and(|main| Layout::of(width, main.pane_open()).covering());
        let shell = cx.weak_entity();
        self.count_tip.focus(self.count_focus.is_focused(window));
        let message = self.message_line(cx);
        self.sync_banner_live();
        let body = self.render_body(&shell, window, cx);
        let focus_dropped = window.focused(cx).is_none();
        self.bodies.focus_was_dropped(focus_dropped);
        if focus_dropped {
            window.focus(&self.focus, cx);
        }
        let blocks_focus = self
            .sign_out_prompt
            .blocks_background_focus(main_of(&self.snapshot));
        let (pastes, keys) = self.key_routes(&shell, cx);
        let focus_after_frame = (self.focus_due.get()
            || self
                .sign_out_prompt
                .needs_focus_after_frame(main_of(&self.snapshot))
            || self.open_list().is_some()
            || self.create().is_some_and(|view| view.fields.is_some())
            || self.create_inputs.has_pending())
        .then(|| after_prepaint(&shell, |shell, window, cx| shell.settle_focus(window, cx)));
        let [title_after_frame, input_after_frame, list_after_frame] = self.field_followers(&shell);
        let palette_layer = self.palette_layer(cx);
        let highlight_after_frame = (!blocks_focus && self.lists_to_follow())
            .then(|| after_prepaint(&shell, Shell::follow_list_highlights));
        let returns_after_frame = if blocks_focus {
            [None, None, None, None]
        } else {
            self.returns_after_frame(&shell)
        };
        let reveal_after_frame = (!blocks_focus && self.reveal_due)
            .then(|| after_prepaint(&shell, Shell::reveal_cut_off_opener));
        let pane_reveal_after_frame = (!blocks_focus && self.pane_open())
            .then(|| after_prepaint(&shell, Shell::reveal_focused_control));
        let child_focus_after_frame =
            (!blocks_focus && self.epics.child_focus.is_due()).then(|| {
                after_prepaint(&shell, |shell, window, cx| {
                    shell.epics.child_focus.pay(window, cx);
                })
            });
        let child_rows_after_frame = (!blocks_focus)
            .then(|| self.child_rows_check(&shell))
            .flatten();
        let [board_reveal_after_frame, end_reveal_after_frame] = if blocks_focus {
            [None, None]
        } else {
            self.item_reveals(&shell)
        };
        let pane_focus_after_frame = (!blocks_focus
            && main_of(&self.snapshot).is_some_and(|main| self.pane_focus.needs_focus(main)))
        .then(|| after_prepaint(&shell, Shell::settle_pane_focus));
        let epics_focus_after_frame = (!blocks_focus
            && main_of(&self.snapshot).is_some_and(|main| self.epics.needs_focus(main, covering)))
        .then(|| after_prepaint(&shell, Shell::settle_epics_focus));
        let drawer_focus_after_frame = (!blocks_focus && self.drawer.focus_due())
            .then(|| after_prepaint(&shell, Shell::settle_drawer_focus));
        v_flex()
            .id("shell")
            .relative()
            .key_context("Shell")
            .track_focus(&self.focus)
            .capture_action(move |_: &Paste, window, cx| {
                for pasting in &pastes {
                    pasting.paste(window, cx);
                }
            })
            .on_key_down(move |event, window, cx| {
                keys.press(&event.keystroke, event.is_held, window, cx);
            })
            .map(|root| tab_actions(root, cx))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(floating(message))
            .child(body)
            .children(palette_layer)
            .children(focus_after_frame)
            .children(title_after_frame)
            .children(input_after_frame)
            .children(list_after_frame)
            .children(highlight_after_frame)
            .children(returns_after_frame.into_iter().flatten())
            .children(reveal_after_frame)
            .children(pane_reveal_after_frame)
            .children(child_focus_after_frame)
            .children(child_rows_after_frame)
            .children(pane_focus_after_frame)
            .children(epics_focus_after_frame)
            .children(drawer_focus_after_frame)
            .children(board_reveal_after_frame)
            .children(end_reveal_after_frame)
    }
}

fn pane_would_cover(window: &Window) -> bool {
    Layout::of(window.viewport_size().width, true).covering()
}

fn follow_search<R: PartialEq + Copy>(
    state: &Entity<InputState>,
    held: &mut Option<R>,
    wanted: Option<(R, String)>,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    let Some((revision, text)) = wanted else {
        *held = None;
        return;
    };
    if *held != Some(revision) {
        *held = Some(revision);
        state.update(cx, |state, cx| state.set_value(text, window, cx));
    }
}

fn people_read_failed(before: &Snapshot, now: &Snapshot) -> bool {
    let list = |snapshot| filter_bar_of(snapshot).map(|(_, filters)| &filters.assignee.list);
    list(before) == Some(&PeopleView::Loading)
        && list(now) == Some(&PeopleView::Closed)
        && refused_of(main_of(now)).is_some_and(|line| line.source == LineSource::People)
}

fn in_assignee_group(held: &str) -> bool {
    held == refused_filter::RETRY_ID || held.starts_with(assignee_picker::BUTTON_ID)
}

pub const COPY_DELETE_BANNER_ID: &str = "copy-delete-banner";

fn delete_banner(text: &str, live: bool, cx: &gpui::App) -> impl IntoElement {
    let banner = if live {
        note(COPY_DELETE_BANNER_ID, Role::Alert, text)
    } else {
        silent_note(COPY_DELETE_BANNER_ID, Role::Alert, text)
    };
    banner
        .w_full()
        .flex_none()
        .px_3()
        .py_2()
        .bg(cx.theme().secondary)
        .border_b_1()
        .border_l_2()
        .border_color(danger_text(cx))
        .text_sm()
        .text_color(cx.theme().foreground)
}
