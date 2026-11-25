use std::collections::BTreeSet;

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

struct Run {
    at: usize,
    delimiter: &'static str,
    opens: bool,
}

#[derive(Default)]
struct Writer {
    out: String,
    open: Vec<(Mark, &'static str)>,
    pending: String,
    runs: Vec<Run>,
}

fn entity(letter: char) -> String {
    format!("&#{};", u32::from(letter))
}

fn may_be_punctuation(letter: char) -> bool {
    let enclosed = matches!(letter, '\u{2460}'..='\u{24ff}' | '\u{1f100}'..='\u{1f1ff}');
    !letter.is_whitespace() && (!letter.is_alphanumeric() || enclosed)
}

fn may_be_letter(letter: char) -> bool {
    !letter.is_whitespace() && !letter.is_ascii_punctuation()
}

impl Writer {
    fn at_line_start(&self) -> bool {
        self.out.is_empty() || self.out.ends_with('\n')
    }

    fn flush(&mut self, lead: &str) {
        let space = std::mem::take(&mut self.pending) + lead;
        self.push_blanks(&space);
    }

    fn push_blanks(&mut self, blanks: &str) {
        for letter in blanks.chars() {
            if self.at_line_start() || matches!(letter, '\n' | '\r') {
                self.out.push_str(&entity(letter));
            } else {
                self.out.push(letter);
            }
        }
    }

    fn close_until(&mut self, wanted: &[Mark]) {
        while self.open.iter().any(|(mark, _)| !wanted.contains(mark)) {
            let Some((mark, closer)) = self.open.pop() else {
                return;
            };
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
                }
                Mark::Strong | Mark::Em | Mark::Strike => self.delimit(closer, false),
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
        for mark in missing {
            let delimiter = match mark {
                Mark::Link { .. } => "",
                Mark::Strong if self.star_is_taken() => "__",
                Mark::Strong => "**",
                Mark::Em if self.star_is_taken() => "_",
                Mark::Em => "*",
                Mark::Strike => "~~",
            };
            if delimiter.is_empty() {
                self.out.push('[');
            } else {
                self.delimit(delimiter, true);
            }
            self.open.push((mark.clone(), delimiter));
        }
    }

    fn star_is_taken(&self) -> bool {
        let held = self
            .open
            .iter()
            .any(|(_, delimiter)| delimiter.starts_with('*'));
        let just_closed = self.runs.last().is_some_and(|run| {
            !run.opens
                && run.delimiter.starts_with('*')
                && run.at + run.delimiter.len() == self.out.len()
        });
        held || just_closed
    }

    fn delimit(&mut self, delimiter: &'static str, opens: bool) {
        self.runs.push(Run {
            at: self.out.len(),
            delimiter,
            opens,
        });
        self.out.push_str(delimiter);
    }

    fn text(&mut self, text: &str, marks: &[Mark], code: bool, rest: &[Piece<'_>]) {
        let body = text.trim();
        if body.is_empty() {
            self.pending.push_str(text);
            return;
        }
        let start = text.len() - text.trim_start().len();
        let (indent, tail) = text.split_at(start);
        let after = tail.strip_prefix(body).unwrap_or_default();
        self.close_until(marks);
        self.flush(indent);
        self.open_marks(marks, rest);
        let next_opens_link = matches!(
            rest.get(1),
            Some(Piece::Text { marks, .. })
                if after.is_empty() && marks.iter().any(|mark| matches!(mark, Mark::Link { .. }))
        );
        let written = if code {
            code_span(body)
        } else {
            escape(body, self.at_line_start(), next_opens_link)
        };
        self.out.push_str(&written);
        after.clone_into(&mut self.pending);
    }

    fn encode_trailing_space(&mut self) {
        let mut space = std::mem::take(&mut self.pending);
        let Some(last) = space.pop() else {
            return;
        };
        self.push_blanks(&space);
        self.out.push_str(&entity(last));
    }

    fn hard_break(&mut self, plain: bool, after: Option<&Piece<'_>>) {
        match after {
            Some(Piece::Text { text, marks, .. }) if !text.trim().is_empty() => {
                self.close_until(marks);
            }
            _ => self.close_until(&[]),
        }
        self.encode_trailing_space();
        if !plain {
            self.out.push('\\');
        }
        self.out.push('\n');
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
    }

    fn finish(&mut self) {
        self.close_until(&[]);
        self.encode_trailing_space();
        self.let_every_run_flank();
    }

    fn let_every_run_flank(&mut self) {
        let mut encoded = BTreeSet::new();
        loop {
            let found = encoded.len();
            for run in &self.runs {
                if let Some(at) = self.in_the_way(run, &encoded) {
                    encoded.insert(at);
                }
            }
            if encoded.len() == found {
                break;
            }
        }
        for at in encoded.into_iter().rev() {
            if let Some(letter) = self.out[at..].chars().next() {
                self.out
                    .replace_range(at..at + letter.len_utf8(), &entity(letter));
            }
        }
    }

    fn in_the_way(&self, run: &Run, encoded: &BTreeSet<usize>) -> Option<usize> {
        let own = |letter: char| run.delimiter.starts_with(letter);
        let head = self.out[..run.at]
            .trim_end_matches(own)
            .trim_end_matches('~');
        let before = head.char_indices().next_back();
        let tail = self.out[run.at + run.delimiter.len()..]
            .trim_start_matches(own)
            .trim_start_matches('~');
        let after = tail
            .chars()
            .next()
            .map(|letter| (self.out.len() - tail.len(), letter));
        let (inner, outer) = if run.opens {
            (after, before)
        } else {
            (before, after)
        };
        let (at, letter) = outer.filter(|(at, _)| !encoded.contains(at))?;
        let punctuated =
            inner.is_some_and(|(at, letter)| encoded.contains(&at) || may_be_punctuation(letter));
        (may_be_letter(letter) && (punctuated || run.delimiter.starts_with('_'))).then_some(at)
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
            '\n' | '\r' => {
                out.push_str(&entity(letter));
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
    format!(
        "{fence}{pad}{}{pad}{fence}",
        text.replace(['\n', '\r'], " ")
    )
}
