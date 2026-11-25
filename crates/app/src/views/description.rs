use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use adf::{Block, Description, DescriptionView, Inline, Link, Marks, Style};
use gpui::{
    AnyElement, App, Bounds, Div, FontStyle, FontWeight, HighlightStyle, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, StrikethroughStyle, Styled as _,
    StyledText, Toggled, UnderlineStyle, canvas, div, point, px,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use j4m_core::snapshot::{ContentControl, ContentView};
use j4m_core::{CoreHandle, Intent, copy};

use crate::views::content_editor::{self, EditorParts};
use crate::views::send;
use crate::widgets::{button, inline_link, link_text, note, region, tick_glyph};
use crate::{a11y, strings};

const HEADING_SIZES: [f32; 6] = [22., 19., 17., 15., 14., 13.];
const MARKER_WIDTH: f32 = 16.;
const BLANK_LINE: f32 = 20.;
const NOTE_MIN_WIDTH: f32 = 56.;

pub struct Palette {
    pub body: Hsla,
    pub link: Hsla,
    pub muted: Hsla,
    pub code_text: Hsla,
    pub code_ground: Hsla,
    pub chip_text: Hsla,
    pub chip_ground: Hsla,
    pub dashed: Hsla,
}

#[must_use]
pub fn palette(cx: &App) -> Palette {
    let theme = cx.theme();
    Palette {
        body: theme.foreground,
        link: link_text(cx),
        muted: theme.muted_foreground,
        code_text: theme.foreground,
        code_ground: theme.muted,
        chip_text: theme.foreground,
        chip_ground: theme.muted,
        dashed: theme.muted_foreground,
    }
}

#[derive(Clone, Default)]
pub struct Reveal {
    pub scroll: ScrollHandle,
    bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
}

impl Reveal {
    pub fn show(&self, id: &str) -> bool {
        let Some(control) = self.bounds.borrow().get(id).copied() else {
            return false;
        };
        let view = self.scroll.bounds();
        let tall = control.size.height > view.size.height;
        if tall && control.intersects(&view) {
            return false;
        }
        let shift = if tall || control.top() < view.top() {
            view.top() - control.top()
        } else if control.bottom() > view.bottom() {
            view.bottom() - control.bottom()
        } else {
            return false;
        };
        let offset = self.scroll.offset();
        self.scroll.set_offset(point(offset.x, offset.y + shift));
        true
    }

    pub(super) fn track(&self, id: String, control: impl IntoElement) -> Div {
        let bounds = Rc::clone(&self.bounds);
        div()
            .relative()
            .min_w_0()
            .max_w_full()
            .child(control)
            .child(
                canvas(
                    move |drawn, _, _| {
                        bounds.borrow_mut().insert(id, drawn);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }
}

fn framed(id: &str, label: &str, role: Role) -> Stateful<Div> {
    let selector = id.to_owned();
    region(id, label, role).debug_selector(move || selector)
}

fn shown_text(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text { text, .. } | Inline::Mention(text) | Inline::Placeholder(text) => {
                text.as_str()
            }
            Inline::HardBreak => "\n",
        })
        .collect()
}

fn needs_flow(inlines: &[Inline]) -> bool {
    inlines.iter().any(|inline| match inline {
        Inline::Placeholder(_) => true,
        Inline::Text { marks, .. } => marks.link.is_some(),
        Inline::HardBreak | Inline::Mention(_) => false,
    })
}

fn mark_style(marks: &Marks, cx: &App) -> Option<HighlightStyle> {
    if marks.is_plain() {
        return None;
    }
    let mut style = HighlightStyle::default();
    if marks.has(Style::Strong) {
        style.font_weight = Some(FontWeight::BOLD);
    }
    if marks.has(Style::Em) {
        style.font_style = Some(FontStyle::Italic);
    }
    if marks.has(Style::Strike) {
        style.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
    }
    if marks.has(Style::Code) {
        style.background_color = Some(palette(cx).code_ground);
    }
    if marks.link.is_some() {
        style.color = Some(palette(cx).link);
        style.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: None,
            wavy: false,
        });
    }
    Some(style)
}

#[derive(Default)]
struct Line {
    text: String,
    styles: Vec<(Range<usize>, HighlightStyle)>,
}

impl Line {
    fn push(&mut self, text: &str, style: Option<HighlightStyle>) {
        let from = self.text.len();
        self.text.push_str(text);
        if let Some(style) = style {
            self.styles.push((from..self.text.len(), style));
        }
    }

    fn element(self) -> StyledText {
        StyledText::new(SharedString::from(self.text)).with_highlights(self.styles)
    }
}

fn whole_line(inlines: &[Inline], cx: &App) -> Line {
    let mut line = Line::default();
    for inline in inlines {
        match inline {
            Inline::Text { text, marks } => line.push(text, mark_style(marks, cx)),
            Inline::HardBreak => line.push("\n", None),
            Inline::Mention(text) | Inline::Placeholder(text) => line.push(text, None),
        }
    }
    line
}

fn piece(text: &str, style: Option<HighlightStyle>) -> Div {
    let mut line = Line::default();
    line.push(text, style);
    div().min_w_0().max_w_full().child(line.element())
}

fn line_break(blank: bool) -> Div {
    let row = div().w_full();
    if blank { row.h(px(BLANK_LINE)) } else { row }
}

fn linked(inline: &Inline) -> Option<&Link> {
    match inline {
        Inline::Text { marks, .. } => marks.link.as_ref(),
        Inline::HardBreak | Inline::Mention(_) | Inline::Placeholder(_) => None,
    }
}

struct Draw<'a> {
    prefix: &'a str,
    key: &'a str,
    reveal: &'a Reveal,
    handle: &'a Rc<CoreHandle>,
    blocks: usize,
    placeholders: usize,
    inlines: usize,
    links: usize,
}

impl Draw<'_> {
    fn next_block(&mut self) -> String {
        let id = format!("{}-block-{}", self.prefix, self.blocks);
        self.blocks += 1;
        id
    }

    fn column(&mut self, blocks: &[Block], cx: &App) -> Div {
        let mut column = v_flex().w_full().min_w_0().gap_2();
        for block in blocks {
            column = column.child(self.block(block, cx));
        }
        column
    }

    fn block(&mut self, block: &Block, cx: &App) -> AnyElement {
        match block {
            Block::Paragraph(inlines) => {
                let id = self.next_block();
                framed(&id, &shown_text(inlines), Role::Paragraph)
                    .w_full()
                    .min_w_0()
                    .min_h(px(BLANK_LINE))
                    .child(self.inline_body(inlines, cx))
                    .into_any_element()
            }
            Block::Heading { level, inlines } => self.heading(*level, inlines, cx),
            Block::BulletList(items) => {
                self.list(strings::BULLET_LIST, items, |_| "•".to_owned(), cx)
            }
            Block::OrderedList { start, items } => {
                let start = *start;
                self.list(
                    strings::NUMBERED_LIST,
                    items,
                    |at| format!("{}.", start.saturating_add(at)),
                    cx,
                )
            }
            Block::TaskList(tasks) => self.task_list(tasks, cx),
            Block::Task { done, inlines } => self.task(*done, inlines, cx),
            Block::CodeBlock { language, text } => self.code(language.as_deref(), text, cx),
            Block::Quote(blocks) => {
                let id = self.next_block();
                framed(&id, strings::QUOTE, Role::Blockquote)
                    .w_full()
                    .min_w_0()
                    .pl_3()
                    .border_l_2()
                    .border_color(palette(cx).dashed)
                    .child(self.column(blocks, cx))
                    .into_any_element()
            }
            Block::Rule => {
                let id = self.next_block();
                framed(&id, strings::RULE, Role::Splitter)
                    .w_full()
                    .h(px(1.))
                    .bg(palette(cx).dashed)
                    .into_any_element()
            }
            Block::Placeholder(name) => self.placeholder(name, cx),
        }
    }

    fn heading(&mut self, level: u8, inlines: &[Inline], cx: &App) -> AnyElement {
        let id = self.next_block();
        let level = usize::from(level);
        let size = HEADING_SIZES
            .get(level.saturating_sub(1))
            .copied()
            .unwrap_or(HEADING_SIZES[5]);
        let node = framed(&id, &shown_text(inlines), Role::Heading).aria_level(level);
        a11y::update(&id, |node| node.level = Some(level));
        node.w_full()
            .min_w_0()
            .text_size(px(size))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.inline_body(inlines, cx))
            .into_any_element()
    }

    fn list(
        &mut self,
        label: &str,
        items: &[Vec<Block>],
        marker: impl Fn(u64) -> String,
        cx: &App,
    ) -> AnyElement {
        let id = self.next_block();
        let mut list = framed(&id, label, Role::List)
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap_1();
        for (at, item) in (0_u64..).zip(items) {
            let id = self.next_block();
            let marker = marker(at);
            let row = framed(&id, &marker, Role::ListItem)
                .flex()
                .items_start()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .min_w(px(MARKER_WIDTH))
                        .child(SharedString::from(marker)),
                );
            list = list.child(row.child(self.column(item, cx).flex_1()));
        }
        list.into_any_element()
    }

    fn task_list(&mut self, tasks: &[Block], cx: &App) -> AnyElement {
        let id = self.next_block();
        let mut list = framed(&id, strings::TASK_LIST, Role::List)
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap_1();
        for task in tasks {
            let nested = matches!(task, Block::TaskList(_));
            let drawn = self.block(task, cx);
            list = list.child(if nested {
                div()
                    .w_full()
                    .min_w_0()
                    .pl_4()
                    .child(drawn)
                    .into_any_element()
            } else {
                drawn
            });
        }
        list.into_any_element()
    }

    fn task(&mut self, done: bool, inlines: &[Inline], cx: &App) -> AnyElement {
        let id = self.next_block();
        let toggled = if done { Toggled::True } else { Toggled::False };
        let row = framed(&id, &shown_text(inlines), Role::CheckBox).aria_toggled(toggled);
        a11y::update(&id, |node| node.toggled = Some(done));
        row.flex()
            .items_start()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .min_w(px(MARKER_WIDTH))
                    .child(tick_glyph(done)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.inline_body(inlines, cx)),
            )
            .into_any_element()
    }

    fn code(&mut self, language: Option<&str>, text: &str, cx: &App) -> AnyElement {
        let id = self.next_block();
        let colours = palette(cx);
        let mut block = v_flex().w_full().min_w_0().gap_1();
        if let Some(language) = language {
            block = block.child(
                note(&format!("{id}-language"), Role::Label, language)
                    .min_w_0()
                    .text_xs()
                    .text_color(colours.muted),
            );
        }
        block
            .child(
                framed(&id, text, Role::Code)
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p_2()
                    .rounded_md()
                    .bg(colours.code_ground)
                    .text_color(colours.code_text)
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(SharedString::from(text.to_owned())),
            )
            .into_any_element()
    }

    fn placeholder(&mut self, name: &str, cx: &App) -> AnyElement {
        let id = format!("{}-placeholder-{}", self.prefix, self.placeholders);
        self.placeholders += 1;
        let text = copy::not_shown(name);
        let colours = palette(cx);
        framed(&id, &text, Role::Group)
            .flex()
            .flex_wrap()
            .items_center()
            .w_full()
            .min_w_0()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_dashed()
            .border_color(colours.dashed)
            .text_color(colours.muted)
            .child(div().flex_auto().min_w_0().child(SharedString::from(text)))
            .child(open_in_browser(
                format!("{id}-open"),
                strings::OPEN_IN_BROWSER,
                self.key,
                self.reveal,
                self.handle,
                cx,
            ))
            .into_any_element()
    }

    fn inline_body(&mut self, inlines: &[Inline], cx: &App) -> AnyElement {
        if !needs_flow(inlines) {
            return div()
                .w_full()
                .min_w_0()
                .child(whole_line(inlines, cx).element())
                .into_any_element();
        }
        let mut flow = h_flex().w_full().min_w_0().flex_wrap().items_center();
        let mut at_line_start = true;
        let mut rest = inlines;
        while let Some((first, after)) = rest.split_first() {
            if let Some(link) = linked(first) {
                let run = rest
                    .iter()
                    .take_while(|inline| linked(inline) == Some(link))
                    .count();
                let (run, after) = rest.split_at(run);
                flow = flow.child(self.link(link, run, cx));
                at_line_start = false;
                rest = after;
                continue;
            }
            match first {
                Inline::Text { text, marks } => {
                    let style = mark_style(marks, cx);
                    for (at, line) in text.split('\n').enumerate() {
                        if at > 0 {
                            flow = flow.child(line_break(at_line_start));
                            at_line_start = true;
                        }
                        for word in line.split_inclusive(' ') {
                            flow = flow.child(piece(word, style));
                            at_line_start = false;
                        }
                    }
                }
                Inline::Mention(text) => {
                    flow = flow.child(piece(text, None));
                    at_line_start = false;
                }
                Inline::HardBreak => {
                    flow = flow.child(line_break(at_line_start));
                    at_line_start = true;
                }
                Inline::Placeholder(name) => {
                    flow = flow.child(self.inline_placeholder(name, cx));
                    at_line_start = false;
                }
            }
            rest = after;
        }
        flow.into_any_element()
    }

    fn link(&mut self, link: &Link, run: &[Inline], cx: &App) -> Div {
        let id = format!("{}-link-{}", self.prefix, self.links);
        self.links += 1;
        let shown = whole_line(run, cx);
        let mut control = inline_link(&id, &shown.text, &link.href).highlights(shown.styles);
        if link.web {
            control = control.on_click(send(
                self.handle,
                Intent::OpenLink {
                    url: link.href.clone(),
                },
            ));
        }
        self.reveal.track(id, control)
    }

    fn inline_placeholder(&mut self, name: &str, cx: &App) -> AnyElement {
        let id = format!("{}-inline-{}", self.prefix, self.inlines);
        self.inlines += 1;
        let colours = palette(cx);
        framed(&id, &copy::not_shown_label(name), Role::Label)
            .min_w_0()
            .max_w_full()
            .px_1()
            .rounded_sm()
            .border_1()
            .border_dashed()
            .border_color(colours.dashed)
            .bg(colours.chip_ground)
            .text_color(colours.chip_text)
            .text_xs()
            .child(SharedString::from(name.to_owned()))
            .into_any_element()
    }
}

fn open_in_browser(
    id: String,
    label: &str,
    key: &str,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let open = button(&id, label)
        .text(strings::OPEN_IN_BROWSER)
        .ghost()
        .on_click(send(
            handle,
            Intent::OpenInBrowser {
                key: key.to_owned(),
            },
        ));
    reveal
        .track(id, div().text_color(palette(cx).body).child(open))
        .flex_none()
}

pub fn render_view(
    prefix: &str,
    view: &DescriptionView,
    empty_text: &str,
    key: &str,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> AnyElement {
    match view {
        DescriptionView::Empty => note(&format!("{prefix}-empty"), Role::Paragraph, empty_text)
            .text_color(palette(cx).muted)
            .into_any_element(),
        DescriptionView::Shown(Description { blocks, .. }) => Draw {
            prefix,
            key,
            reveal,
            handle,
            blocks: 0,
            placeholders: 0,
            inlines: 0,
            links: 0,
        }
        .column(blocks, cx)
        .into_any_element(),
    }
}

fn edit_control(
    content: &ContentView,
    add: bool,
    saving: bool,
    key: &str,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
) -> Div {
    let id = format!("{}-edit", content.prefix);
    let (shown, label) = if add {
        (copy::ADD, copy::add_label(&content.name))
    } else {
        (copy::EDIT, copy::edit_label(&content.name))
    };
    let open = button(&id, &label)
        .text(shown)
        .ghost()
        .disabled(saving)
        .on_click(send(
            handle,
            Intent::StartContentEdit {
                key: key.to_owned(),
                field: content.field.clone(),
            },
        ));
    reveal.track(id, open).flex_none()
}

fn heading_line(
    content: &ContentView,
    key: &str,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> Div {
    let prefix = &content.prefix;
    let colours = palette(cx);
    let line = h_flex()
        .flex_auto()
        .min_w_0()
        .flex_wrap()
        .items_start()
        .gap_2();
    let mut line = line.child(
        note(&format!("{prefix}-heading"), Role::Heading, &content.name)
            .flex_none()
            .max_w_full()
            .font_weight(FontWeight::SEMIBOLD),
    );
    if let Some(text) = &content.lock_note {
        line = line.child(
            note(&format!("{prefix}-lock"), Role::Note, text)
                .flex_1()
                .min_w(px(NOTE_MIN_WIDTH))
                .text_xs()
                .text_color(colours.muted),
        );
    }
    let mut heading = h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .items_start()
        .gap_2()
        .child(line);
    if content.lock_note.is_some() {
        heading = heading.child(open_in_browser(
            format!("{prefix}-lock-open"),
            &content.lock_label,
            key,
            reveal,
            handle,
            cx,
        ));
    }
    match &content.control {
        ContentControl::None | ContentControl::Open(_) => heading,
        ContentControl::Add => {
            heading.child(edit_control(content, true, false, key, reveal, handle))
        }
        ContentControl::Edit => {
            heading.child(edit_control(content, false, false, key, reveal, handle))
        }
        ContentControl::Saving { add } => heading
            .child(edit_control(content, *add, true, key, reveal, handle))
            .child(
                note(&format!("{prefix}-saving"), Role::Status, strings::SAVING)
                    .flex_none()
                    .text_xs()
                    .text_color(colours.muted),
            ),
    }
}

pub fn render_block(
    content: &ContentView,
    key: &str,
    parts: &EditorParts<'_>,
    reveal: &Reveal,
    handle: &Rc<CoreHandle>,
    cx: &App,
) -> impl IntoElement {
    let prefix = &content.prefix;
    let _scope = a11y::enter(prefix);
    let colours = palette(cx);
    let selector = prefix.clone();
    let mut block = region(prefix, &content.name, Role::Document)
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .gap_2()
        .text_color(colours.body)
        .child(heading_line(content, key, reveal, handle, cx));
    if let Some(text) = &content.reread {
        block = block.child(
            note(&format!("{prefix}-reread"), Role::Status, text)
                .text_xs()
                .text_color(colours.muted),
        );
    }
    let body = match &content.control {
        ContentControl::Open(editor) => {
            content_editor::render(content, editor, key, parts, reveal, handle, cx)
        }
        ContentControl::None
        | ContentControl::Add
        | ContentControl::Edit
        | ContentControl::Saving { .. } => render_view(
            prefix,
            &content.view,
            &content.empty_text,
            key,
            reveal,
            handle,
            cx,
        ),
    };
    block.child(body)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    fn marked(styles: &[Style], href: Option<&str>) -> Marks {
        Marks {
            styles: styles.to_vec(),
            link: href.map(|href| Link {
                href: href.to_owned(),
                web: true,
            }),
        }
    }

    #[gpui::test]
    fn each_mark_has_its_own_effect(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        cx.update(|app| {
            let colours = palette(app);
            let style = |styles: &[Style], href| mark_style(&marked(styles, href), app);
            assert_eq!(style(&[], None), None);
            let only = |change: fn(&mut HighlightStyle)| {
                let mut expected = HighlightStyle::default();
                change(&mut expected);
                Some(expected)
            };
            assert_eq!(
                style(&[Style::Strong], None),
                only(|found| found.font_weight = Some(FontWeight::BOLD))
            );
            assert_eq!(
                style(&[Style::Em], None),
                only(|found| found.font_style = Some(FontStyle::Italic))
            );
            assert_eq!(
                style(&[Style::Strike], None),
                only(|found| {
                    found.strikethrough = Some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    });
                })
            );
            let code = style(&[Style::Code], None).unwrap();
            assert_eq!(code.background_color, Some(colours.code_ground));
            let link = style(&[], Some("https://example.com")).unwrap();
            assert_eq!(link.color, Some(colours.link));
            assert!(link.underline.is_some());
            let both = style(&[Style::Strong, Style::Em], None).unwrap();
            assert_eq!(both.font_weight, Some(FontWeight::BOLD));
            assert_eq!(both.font_style, Some(FontStyle::Italic));
        });
    }

    #[gpui::test]
    fn a_line_styles_each_run_where_it_sits_and_keeps_the_break(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        cx.update(|app| {
            let text = |text: &str, marks: Marks| Inline::Text {
                text: text.to_owned(),
                marks,
            };
            let line = whole_line(
                &[
                    text("a ", marked(&[], None)),
                    text("bold", marked(&[Style::Strong], None)),
                    Inline::HardBreak,
                    text("slant", marked(&[Style::Em], None)),
                ],
                app,
            );
            assert_eq!(line.text, "a bold\nslant");
            let ranges: Vec<Range<usize>> =
                line.styles.iter().map(|(range, _)| range.clone()).collect();
            assert_eq!(ranges, [2..6, 7..12]);
            assert_eq!(line.styles[0].1.font_weight, Some(FontWeight::BOLD));
            assert_eq!(line.styles[1].1.font_style, Some(FontStyle::Italic));
        });
    }
}
