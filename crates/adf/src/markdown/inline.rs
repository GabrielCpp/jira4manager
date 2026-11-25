use serde_json::Value;

use crate::node::{children, kind, mention_name, own_text, text_attribute};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Paragraph,
    Setext,
    Atx,
    Task,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mark {
    Link { href: String, title: Option<String> },
    Strong,
    Em,
    Strike,
}

enum Piece<'a> {
    Text {
        text: String,
        marks: Vec<Mark>,
        code: bool,
    },
    Break,
    Mention(&'a Value),
}

fn marks_of(node: &Value) -> (Vec<Mark>, bool) {
    let mut found = Vec::new();
    let mut code = false;
    for mark in node
        .get("marks")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        match kind(mark) {
            "strong" => found.push(Mark::Strong),
            "em" => found.push(Mark::Em),
            "strike" => found.push(Mark::Strike),
            "code" => code = true,
            "link" => found.push(Mark::Link {
                href: text_attribute(mark, "href").unwrap_or_default().to_owned(),
                title: text_attribute(mark, "title").map(str::to_owned),
            }),
            _ => {}
        }
    }
    (found, code)
}

fn pieces(node: &Value, place: Place) -> Vec<Piece<'_>> {
    let mut found: Vec<Piece<'_>> = Vec::new();
    for child in children(node) {
        let piece = match kind(child) {
            "text" => {
                let (marks, code) = marks_of(child);
                Piece::Text {
                    text: own_text(child).to_owned(),
                    marks,
                    code,
                }
            }
            "hardBreak" if place == Place::Atx => Piece::Text {
                text: " ".to_owned(),
                marks: Vec::new(),
                code: false,
            },
            "hardBreak" => Piece::Break,
            "mention" => Piece::Mention(child),
            _ => continue,
        };
        if let Piece::Text { text, marks, code } = &piece
            && let Some(Piece::Text {
                text: held,
                marks: held_marks,
                code: held_code,
            }) = found.last_mut()
            && held_marks == marks
            && held_code == code
        {
            held.push_str(text);
            continue;
        }
        found.push(piece);
    }
    found
}

pub(super) fn lines(node: &Value, place: Place) -> Vec<String> {
    let found = pieces(node, place);
    if found.is_empty() {
        return Vec::new();
    }
    let mut writer = Writer::default();
    for (at, piece) in found.iter().enumerate() {
        match piece {
            Piece::Text { text, marks, code } => writer.text(text, marks, *code, &found[at..]),
            Piece::Mention(node) => writer.mention(node),
            Piece::Break => {
                let before = at.checked_sub(1).and_then(|before| found.get(before));
                let after = found.get(at + 1);
                let plain = matches!(before, Some(Piece::Text { .. } | Piece::Mention(_)))
                    && matches!(after, Some(Piece::Text { .. } | Piece::Mention(_)));
                writer.hard_break(plain, after);
            }
        }
    }
    writer.finish();
    let mut out: Vec<String> = writer.out.split('\n').map(str::to_owned).collect();
    if out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    if place == Place::Atx
        && let Some(last) = out.last_mut()
        && last.ends_with('#')
        && !last.ends_with("\\#")
    {
        last.pop();
        last.push_str("\\#");
    }
    out
}

#[derive(Default)]
struct Writer {
    out: String,
    open: Vec<(Mark, &'static str)>,
    pending: String,
    closed_after_punctuation: bool,
}

fn is_space(letter: char) -> bool {
    matches!(letter, ' ' | '\t')
}

fn entity(letter: char) -> String {
    format!("&#{};", u32::from(letter))
}

fn is_punctuation(letter: char) -> bool {
    !letter.is_alphanumeric() && !letter.is_whitespace()
}

impl Writer {
    fn at_line_start(&self) -> bool {
        self.out.is_empty() || self.out.ends_with('\n')
    }

    fn flush(&mut self, lead: &str) {
        let space = std::mem::take(&mut self.pending) + lead;
        if space.is_empty() {
            return;
        }
        self.closed_after_punctuation = false;
        let mut letters = space.chars();
        if self.at_line_start()
            && let Some(first) = letters.next()
        {
            self.out.push_str(&entity(first));
        }
        self.out.extend(letters);
    }

    fn close_until(&mut self, wanted: &[Mark]) {
        while self.open.iter().any(|(mark, _)| !wanted.contains(mark)) {
            let Some((mark, closer)) = self.open.pop() else {
                return;
            };
            let punctuated = self.out.chars().next_back().is_some_and(is_punctuation);
            match mark {
                Mark::Link { href, title } => {
                    self.out.push_str("](");
                    self.out.push_str(&destination(&href));
                    if let Some(title) = title {
                        self.out.push_str(" \"");
                        self.out.push_str(&verbatim(&title).replace('"', "\\\""));
                        self.out.push('"');
                    }
                    self.out.push(')');
                    self.closed_after_punctuation = false;
                }
                Mark::Strong | Mark::Em | Mark::Strike => {
                    self.out.push_str(closer);
                    self.closed_after_punctuation = punctuated;
                }
            }
        }
    }

    fn open_marks(&mut self, wanted: &[Mark], rest: &[Piece<'_>]) {
        let mut missing: Vec<&Mark> = wanted
            .iter()
            .filter(|mark| !self.open.iter().any(|(held, _)| held == *mark))
            .collect();
        let reach = |mark: &Mark| {
            rest.iter()
                .take_while(|piece| match piece {
                    Piece::Text { marks, .. } => marks.contains(mark),
                    Piece::Break => true,
                    Piece::Mention(_) => false,
                })
                .count()
        };
        missing.sort_by_key(|mark| (usize::MAX - reach(mark), !matches!(mark, Mark::Link { .. })));
        let mut inside_strong = None;
        for mark in missing {
            let (opener, closer) = match mark {
                Mark::Link { .. } => ("[", ""),
                Mark::Strong => ("**", "**"),
                Mark::Em if inside_strong == Some(reach(mark)) => ("_", "_"),
                Mark::Em => ("*", "*"),
                Mark::Strike => ("~~", "~~"),
            };
            inside_strong = (*mark == Mark::Strong).then(|| reach(mark));
            self.out.push_str(opener);
            self.open.push((mark.clone(), closer));
        }
    }

    fn text(&mut self, text: &str, marks: &[Mark], code: bool, rest: &[Piece<'_>]) {
        let body = text.trim_matches(is_space);
        if body.is_empty() {
            self.pending.push_str(text);
            return;
        }
        let start = text.len() - text.trim_start_matches(is_space).len();
        let (indent, tail) = text.split_at(start);
        let after = tail.strip_prefix(body).unwrap_or_default();
        self.close_until(marks);
        self.flush(indent);
        let before_delimiters = self.out.len();
        self.open_marks(marks, rest);
        let opened = self.out.len() > before_delimiters;
        let next_opens_link = matches!(
            rest.get(1),
            Some(Piece::Text { marks, .. })
                if after.is_empty() && marks.iter().any(|mark| matches!(mark, Mark::Link { .. }))
        );
        let mut written = if code {
            code_span(body)
        } else {
            escape(body, self.at_line_start(), next_opens_link)
        };
        if opened && written.chars().next().is_some_and(is_punctuation) {
            self.encode_letter_before(before_delimiters);
        }
        if self.closed_after_punctuation
            && let Some(first) = written.chars().next()
            && first.is_alphanumeric()
        {
            written.replace_range(..first.len_utf8(), &entity(first));
        }
        self.closed_after_punctuation = false;
        self.out.push_str(&written);
        after.clone_into(&mut self.pending);
    }

    fn encode_letter_before(&mut self, at: usize) {
        let Some(letter) = self.out.get(..at).and_then(|head| head.chars().next_back()) else {
            return;
        };
        if letter.is_alphanumeric() {
            self.out
                .replace_range(at - letter.len_utf8()..at, &entity(letter));
        }
    }

    fn encode_trailing_space(&mut self) {
        let mut space = std::mem::take(&mut self.pending);
        let Some(last) = space.pop() else {
            return;
        };
        let mut inner = space.chars();
        if self.at_line_start()
            && let Some(first) = inner.next()
        {
            self.out.push_str(&entity(first));
        }
        self.out.extend(inner);
        self.out.push_str(&entity(last));
    }

    fn hard_break(&mut self, plain: bool, after: Option<&Piece<'_>>) {
        match after {
            Some(Piece::Text { marks, .. }) => self.close_until(marks),
            _ => self.close_until(&[]),
        }
        self.encode_trailing_space();
        if !plain {
            self.out.push('\\');
        }
        self.out.push('\n');
        self.closed_after_punctuation = false;
    }

    fn mention(&mut self, node: &Value) {
        self.close_until(&[]);
        self.flush("");
        let id = text_attribute(node, "id").unwrap_or_default();
        let id = if id.contains([' ', '(', ')']) {
            format!("<{id}>")
        } else {
            id.to_owned()
        };
        self.out.push_str("@[");
        self.out.push_str(&escape(mention_name(node), false, false));
        self.out.push_str("](accountId:");
        self.out.push_str(&id);
        self.out.push(')');
        self.closed_after_punctuation = false;
    }

    fn finish(&mut self) {
        self.close_until(&[]);
        self.encode_trailing_space();
    }
}

fn destination(href: &str) -> String {
    let angled = href.contains(|c: char| " ()<>".contains(c) || c.is_ascii_control());
    let mut address = verbatim(href);
    if !angled {
        return address;
    }
    address = address.replace('<', "\\<").replace('>', "\\>");
    let trimmed = |c: char| c == ' ' || c.is_ascii_control();
    if let Some(last) = address.chars().next_back().filter(|c| trimmed(*c)) {
        address.pop();
        address.push_str(&entity(last));
    }
    if let Some(first) = address.chars().next().filter(|c| trimmed(*c)) {
        address.replace_range(..first.len_utf8(), &entity(first));
    }
    format!("<{address}>")
}

fn starts_entity(rest: &str) -> bool {
    let Some((body, _)) = rest.split_once(';') else {
        return false;
    };
    if let Some(number) = body.strip_prefix('#') {
        let hex = number.strip_prefix(['x', 'X']);
        return hex.map_or_else(
            || !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()),
            |hex| !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()),
        );
    }
    body.starts_with(|c: char| c.is_ascii_alphabetic())
        && body.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(super) fn verbatim(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (at, letter) in text.char_indices() {
        match letter {
            '\\' => out.push_str("\\\\"),
            '&' if starts_entity(&text[at + 1..]) => out.push_str("&amp;"),
            '\n' | '\r' => out.push_str(&entity(letter)),
            _ => out.push(letter),
        }
    }
    out
}

fn escape(text: &str, at_line_start: bool, next_opens_link: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let block = if at_line_start {
        block_marker_at(text)
    } else {
        None
    };
    let mut letters = text.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let before_link = letters
            .peek()
            .map_or(next_opens_link, |(_, next)| *next == '[');
        match letter {
            '\n' => {
                out.push_str("&#10;");
                continue;
            }
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '|' => out.push('\\'),
            '@' | '!' if before_link => out.push('\\'),
            '&' if starts_entity(&text[at + 1..]) => out.push('\\'),
            _ if block == Some(at) => out.push('\\'),
            _ => {}
        }
        out.push(letter);
    }
    out
}

fn block_marker_at(text: &str) -> Option<usize> {
    let first = text.chars().next()?;
    if matches!(first, '#' | '+' | '-' | '=') || (first == ':' && text[1..].starts_with('-')) {
        return Some(0);
    }
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    (digits > 0 && text[digits..].starts_with(['.', ')'])).then_some(digits)
}

fn code_span(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for letter in text.chars() {
        run = if letter == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{}{pad}{fence}", text.replace('\n', " "))
}
