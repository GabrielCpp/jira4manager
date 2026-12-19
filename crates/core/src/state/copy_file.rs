use std::fmt::Write as _;
use std::path::{Component, Path};

use adf::{named_lines, to_markdown};
use jira_api::IssueRow;
use serde_json::Value;

use crate::copy_folder::CopyFile;
use crate::state::navigation::project_of;

const SOURCE: &str = "jira";
pub const INDEX: &str = "epics/index.md";
pub const STORY_FILE: &str = "story.md";
pub const RECORD_FILE: &str = "record.md";
pub const EPIC_FILE: &str = "epic.md";
pub const EPICS: &str = "epics";
pub const STORIES: &str = "stories";
const BACKLOGS: &str = "backlogs";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Fixed(&'static str),
    Project,
    TypeSlug,
    Issue,
}

const EPIC_LAYOUT: &[Slot] = &[Slot::Fixed(EPICS), Slot::Issue];
const STORY_LAYOUT: &[Slot] = &[
    Slot::Fixed(EPICS),
    Slot::Issue,
    Slot::Fixed(STORIES),
    Slot::Issue,
];
const RECORD_LAYOUT: &[Slot] = &[
    Slot::Fixed(BACKLOGS),
    Slot::Project,
    Slot::TypeSlug,
    Slot::Issue,
];
pub const ISSUE_LAYOUTS: [&[Slot]; 3] = [EPIC_LAYOUT, STORY_LAYOUT, RECORD_LAYOUT];

fn is_project_key(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_uppercase() || first.is_ascii_digit())
        && chars
            .all(|held| held.is_uppercase() || held.is_ascii_digit() || held == '_' || held == '-')
        && name.chars().any(char::is_uppercase)
}

fn is_issue_key(name: &str) -> bool {
    let Some((project, number)) = name.rsplit_once('-') else {
        return false;
    };
    is_project_key(project)
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_type_slug(name: &str) -> bool {
    !name.is_empty() && type_slug(Some(name)) == name
}

fn matches_layout_prefix(parts: &[&str], layout: &[Slot]) -> bool {
    if parts.is_empty() || parts.len() > layout.len() {
        return false;
    }
    let mut project = None;
    for (part, slot) in parts.iter().zip(layout.iter()) {
        let matched = match slot {
            Slot::Fixed(expected) => *part == *expected,
            Slot::Project => {
                project = Some(*part);
                is_project_key(part)
            }
            Slot::TypeSlug => is_type_slug(part),
            Slot::Issue => {
                is_issue_key(part)
                    && project.is_none_or(|expected| project_of(part) == Some(expected))
            }
        };
        if !matched {
            return false;
        }
    }
    true
}

#[must_use]
pub fn is_copy_layout_dir(relative: &Path) -> bool {
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(name) => {
                let Some(name) = name.to_str() else {
                    return false;
                };
                parts.push(name);
            }
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => return false,
        }
    }
    ISSUE_LAYOUTS
        .iter()
        .any(|layout| matches_layout_prefix(&parts, layout))
}

#[must_use]
pub fn same_site(first: &str, second: &str) -> bool {
    first.trim_end_matches('/') == second.trim_end_matches('/')
}

fn names_a_folder(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|held| held.is_alphanumeric() || held == '-' || held == '_')
}

fn path_in(layout: &[Slot], open: &[&str], file: &str) -> String {
    let mut open = open.iter().copied();
    let mut names: Vec<&str> = layout
        .iter()
        .filter_map(|slot| match slot {
            Slot::Fixed(name) => Some(*name),
            Slot::Project | Slot::TypeSlug | Slot::Issue => open.next(),
        })
        .collect();
    names.push(file);
    names.join("/")
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    Epic,
    Story { epic: String },
    Record,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexLine {
    pub key: String,
    pub title: String,
}

#[must_use]
pub fn type_slug(name: Option<&str>) -> String {
    let mut slug = String::new();
    for held in name.unwrap_or_default().to_lowercase().chars() {
        if held.is_alphanumeric() {
            slug.push(held);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "issue".to_owned()
    } else {
        slug.to_owned()
    }
}

#[must_use]
pub fn description_text(doc: &Value) -> Option<String> {
    let plain = named_lines(doc).join("\n");
    if plain.trim().is_empty() {
        return None;
    }
    Some(to_markdown(Some(doc)).unwrap_or(plain))
}

#[must_use]
pub fn issue_file(
    row: &IssueRow,
    home: &Home,
    description: Option<&str>,
    site: &str,
) -> Option<CopyFile> {
    let key = row.key.as_str();
    if !names_a_folder(key) {
        return None;
    }
    let fields = &row.fields;
    let (path, kind, issue) = match home {
        Home::Epic => (path_in(EPIC_LAYOUT, &[key], EPIC_FILE), "epic", Some(key)),
        Home::Story { epic } => {
            if !names_a_folder(epic) {
                return None;
            }
            (
                path_in(STORY_LAYOUT, &[epic.as_str(), key], STORY_FILE),
                "story",
                Some(key),
            )
        }
        Home::Record => {
            let project = project_of(key).filter(|project| names_a_folder(project))?;
            let slug = type_slug(fields.issuetype.as_ref().map(|kind| kind.name.as_str()));
            (
                path_in(RECORD_LAYOUT, &[project, slug.as_str(), key], RECORD_FILE),
                "record",
                Some(key),
            )
        }
    };
    let mut text = format!(
        "---\ntype: {kind}\nid: {key}\ntitle: {}\nstatus: {}\nsource: {SOURCE}\nsite: {site}\nupdated: {}\n---\n# {}\n",
        quoted(&fields.summary),
        quoted(&fields.status.name),
        fields.updated,
        fields.summary,
    );
    if let Some(description) = description.filter(|text| !text.trim().is_empty()) {
        let _ = write!(text, "\n{}\n", description.trim_end());
    }
    let issue = issue.map(str::to_owned);
    Some(CopyFile { path, text, issue })
}

#[must_use]
pub fn index_file(lines: &[IndexLine], site: &str) -> CopyFile {
    let mut text = format!("---\nsource: {SOURCE}\nsite: {site}\n---\n");
    for line in lines.iter().filter(|line| names_a_folder(&line.key)) {
        let key = &line.key;
        let label = format!("{key} {}", line.title)
            .replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]");
        let _ = writeln!(text, "- [{label}]({key}/{EPIC_FILE})");
    }
    CopyFile {
        path: INDEX.to_owned(),
        text,
        issue: None,
    }
}

enum ParsedScalar {
    Complete(String),
    Unclosed(String),
}

fn parse_double_quoted(raw: &str) -> Option<ParsedScalar> {
    let mut escaped = false;
    for (idx, ch) in raw[1..].char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            let end = idx + 1;
            return raw[end + 1..]
                .trim()
                .is_empty()
                .then(|| serde_json::from_str::<String>(&raw[..=end]).ok())
                .flatten()
                .map(ParsedScalar::Complete);
        }
    }
    let body = if escaped { &raw[..raw.len() - 1] } else { raw };
    serde_json::from_str::<String>(&format!("{body}\""))
        .ok()
        .map(ParsedScalar::Unclosed)
}

fn parse_single_quoted(raw: &str) -> Option<ParsedScalar> {
    let mut chars = raw[1..].chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.as_str().starts_with('\'') {
                chars.next();
                out.push('\'');
            } else if chars.as_str().trim().is_empty() {
                return Some(ParsedScalar::Complete(out));
            } else {
                return None;
            }
        } else {
            out.push(ch);
        }
    }
    Some(ParsedScalar::Unclosed(out))
}

fn parse_scalar(raw: &str) -> Option<ParsedScalar> {
    let raw = raw.trim_start();
    if raw.starts_with('"') {
        parse_double_quoted(raw)
    } else if raw.starts_with('\'') {
        parse_single_quoted(raw)
    } else {
        Some(ParsedScalar::Complete(raw.trim_end().to_owned()))
    }
}

fn scalar(raw: &str) -> Option<String> {
    match parse_scalar(raw) {
        Some(ParsedScalar::Complete(value)) => Some(value),
        Some(ParsedScalar::Unclosed(_)) | None => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOwner {
    Ours,
    OtherSite,
    Foreign,
}

fn front_matter_site(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return None;
    }
    let (mut source, mut found) = (None, None);
    for line in lines {
        if line == "---" {
            return (source.as_deref() == Some(SOURCE))
                .then_some(found)
                .flatten()
                .filter(|held: &String| !held.trim().is_empty());
        }
        if let Some(raw) = line.strip_prefix("source:") {
            source = scalar(raw);
        } else if let Some(raw) = line.strip_prefix("site:") {
            found = scalar(raw);
        }
    }
    None
}

fn classify_cut_short(text: &str, site: &str) -> FileOwner {
    let fence = "---";
    let source = format!("source: {SOURCE}");
    let our_site = format!("{}/", site.trim_end_matches('/'));
    let site_line = format!("site: {our_site}");
    let (whole, cut) = text
        .rsplit_once('\n')
        .map_or((None, text), |(whole, cut)| (Some(whole), cut));
    let mut lines = whole.into_iter().flat_map(|whole| whole.split('\n'));
    let Some(first) = lines.next() else {
        return if fence.starts_with(cut) {
            FileOwner::Ours
        } else {
            FileOwner::Foreign
        };
    };
    if first != fence {
        return FileOwner::Foreign;
    }
    let values = ["type: ", "id: ", "title: ", "status: ", "updated: "];
    let mut seen_source = false;
    let mut seen_site = false;
    let mut seen_other_site = false;
    for line in lines {
        if line == source {
            seen_source = true;
            continue;
        }
        if values.iter().any(|value| line.starts_with(value)) {
            continue;
        }
        if let Some(raw) = line.strip_prefix("site: ") {
            if !seen_source {
                return FileOwner::Foreign;
            }
            let Some(held) = scalar(raw).filter(|held| !held.trim().is_empty()) else {
                return FileOwner::Foreign;
            };
            seen_site = true;
            if !same_site(&held, site) {
                seen_other_site = true;
            }
            continue;
        }
        return FileOwner::Foreign;
    }
    let owner = if seen_other_site {
        FileOwner::OtherSite
    } else {
        FileOwner::Ours
    };
    let matches_tail = values
        .iter()
        .any(|value| value.starts_with(cut) || cut.starts_with(value))
        || source.starts_with(cut)
        || (seen_source && site_line.starts_with(cut))
        || (seen_site && fence.starts_with(cut));
    if matches_tail {
        owner
    } else if seen_source && let Some(raw) = cut.strip_prefix("site: ") {
        match parse_scalar(raw) {
            Some(ParsedScalar::Complete(held)) if !held.trim().is_empty() => {
                if same_site(&held, site) {
                    owner
                } else {
                    FileOwner::OtherSite
                }
            }
            Some(ParsedScalar::Unclosed(prefix)) if !prefix.trim().is_empty() => {
                if our_site.starts_with(&prefix) || same_site(&prefix, site) {
                    owner
                } else {
                    FileOwner::OtherSite
                }
            }
            _ => FileOwner::Foreign,
        }
    } else {
        FileOwner::Foreign
    }
}

#[must_use]
pub fn classify(text: &str, site: &str) -> FileOwner {
    let Some(held) = front_matter_site(text) else {
        return FileOwner::Foreign;
    };
    if same_site(&held, site) {
        FileOwner::Ours
    } else {
        FileOwner::OtherSite
    }
}

#[must_use]
pub fn classify_part(text: &str, site: &str) -> FileOwner {
    match classify(text, site) {
        FileOwner::Foreign => classify_cut_short(text, site),
        owner => owner,
    }
}

#[must_use]
pub fn ours(text: &str, site: &str) -> bool {
    classify(text, site) == FileOwner::Ours
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::row_with;
    use jira_api::IssueType;
    use serde_json::json;

    const SITE: &str = "https://acme-labs.atlassian.net";

    fn row(key: &str, summary: &str) -> IssueRow {
        let mut row = row_with(key, summary, "To Do");
        row.fields.updated = "2026-12-01T10:00:00.000+0000".to_owned();
        row
    }

    fn typed(key: &str, summary: &str, name: Option<&str>) -> IssueRow {
        let mut row = row(key, summary);
        row.fields.issuetype = name.map(|name| IssueType {
            id: "10001".to_owned(),
            name: name.to_owned(),
            hierarchy_level: None,
            subtask: false,
        });
        row
    }

    fn line(key: &str, title: &str) -> IndexLine {
        IndexLine {
            key: key.to_owned(),
            title: title.to_owned(),
        }
    }

    fn story(epic: &str) -> Home {
        Home::Story {
            epic: epic.to_owned(),
        }
    }

    #[test]
    fn a_file_of_the_app_stopped_anywhere_is_still_its_own() {
        let row = row("CASE-1", "Export reports \u{2014} phase 2");
        let slashed = format!("{SITE}/");
        let texts = [
            issue_file(&row, &Home::Epic, None, SITE).unwrap().text,
            issue_file(&row, &Home::Epic, None, &slashed).unwrap().text,
            issue_file(&row, &story("CASE-9"), Some("Body\n\n- one\n"), SITE)
                .unwrap()
                .text,
            issue_file(&row, &Home::Record, Some("Body"), SITE)
                .unwrap()
                .text,
            index_file(&[line("CASE-1", &row.fields.summary)], SITE).text,
        ];

        for text in texts {
            for (at, _) in text.char_indices() {
                let held = &text[..at];
                assert_eq!(classify_part(held, SITE), FileOwner::Ours, "{held:?}");
            }
        }
    }

    #[test]
    fn an_epic_file_opens_with_the_artifacts_front_matter_and_its_heading() {
        let file = issue_file(&row("CASE-1", "Export reports"), &Home::Epic, None, SITE).unwrap();

        assert_eq!(file.path, "epics/CASE-1/epic.md");
        assert_eq!(
            file.text,
            "---\ntype: epic\nid: CASE-1\ntitle: \"Export reports\"\nstatus: \"To Do\"\nsource: jira\nsite: https://acme-labs.atlassian.net\nupdated: 2026-12-01T10:00:00.000+0000\n---\n# Export reports\n"
        );
    }

    #[test]
    fn each_home_has_its_path_and_its_type_line() {
        let issue = typed("CASE-7", "A step", Some("Sub-task"));

        let epic = issue_file(&issue, &Home::Epic, None, SITE).unwrap();
        let held = issue_file(&issue, &story("CASE-1"), None, SITE).unwrap();
        let record = issue_file(&issue, &Home::Record, None, SITE).unwrap();

        assert_eq!(epic.path, "epics/CASE-7/epic.md");
        assert_eq!(held.path, "epics/CASE-1/stories/CASE-7/story.md");
        assert_eq!(record.path, "backlogs/CASE/sub-task/CASE-7/record.md");
        for (file, kind) in [(epic, "epic"), (held, "story"), (record, "record")] {
            assert!(
                file.text
                    .starts_with(&format!("---\ntype: {kind}\nid: CASE-7\n")),
                "{}",
                file.text
            );
        }
    }

    #[test]
    fn a_type_name_becomes_one_folder_name() {
        for (name, slug) in [
            (Some("Sub-task"), "sub-task"),
            (Some("User  Story!"), "user-story"),
            (Some("  Bug "), "bug"),
            (Some("Tâche"), "tâche"),
            (Some("--"), "issue"),
            (Some(""), "issue"),
            (None, "issue"),
        ] {
            assert_eq!(type_slug(name), slug, "{name:?}");
        }
    }

    #[test]
    fn every_issue_file_names_its_issue_and_the_index_names_none() {
        let child = row("CASE-5", "Child");
        let of = |home| issue_file(&child, &home, None, SITE).unwrap().issue;
        let story = Home::Story {
            epic: "CASE-1".to_owned(),
        };

        assert_eq!(of(story), Some("CASE-5".to_owned()));
        assert_eq!(of(Home::Record), Some("CASE-5".to_owned()));
        assert_eq!(of(Home::Epic), Some("CASE-5".to_owned()));
        assert_eq!(index_file(&[], SITE).issue, None);
    }

    #[test]
    fn a_record_with_no_type_goes_under_issue() {
        let file = issue_file(&typed("CASE-7", "x", None), &Home::Record, None, SITE).unwrap();

        assert_eq!(file.path, "backlogs/CASE/issue/CASE-7/record.md");
    }

    #[test]
    fn a_description_follows_the_title_after_a_blank_line() {
        let held = issue_file(
            &row("CASE-1", "Export"),
            &story("CASE-9"),
            Some("Why\n\n- one\n\n"),
            SITE,
        )
        .unwrap();
        let none = issue_file(
            &row("CASE-1", "Export"),
            &story("CASE-9"),
            Some("  \n"),
            SITE,
        )
        .unwrap();

        assert!(
            held.text.ends_with("---\n# Export\n\nWhy\n\n- one\n"),
            "{}",
            held.text
        );
        assert!(none.text.ends_with("---\n# Export\n"));
    }

    #[test]
    fn a_key_that_names_no_folder_gives_no_file() {
        for (key, home) in [
            ("../x", Home::Epic),
            ("", Home::Record),
            ("CASE 1", story("CASE-9")),
            ("CASE-1", story("../up")),
            ("CASE-1", story("")),
            ("NOPROJECT", Home::Record),
            ("a/b-1", Home::Record),
        ] {
            assert_eq!(
                issue_file(&row(key, "Out"), &home, None, SITE),
                None,
                "{key}"
            );
        }
    }

    #[test]
    fn a_title_yaml_cannot_read_plain_reads_back_unchanged() {
        let summary = "Say \"hi\" #2: [notes] \\ café";

        let file = issue_file(&row("CASE-1", summary), &Home::Epic, None, SITE).unwrap();

        let title = file
            .text
            .lines()
            .find_map(|line| line.strip_prefix("title: "))
            .unwrap();
        assert_eq!(serde_json::from_str::<String>(title).unwrap(), summary);
        assert_eq!(
            file.text.lines().last(),
            Some(format!("# {summary}").as_str())
        );
        let index = index_file(&[line("CASE-1", summary)], SITE);
        assert_eq!(
            index.text.lines().last(),
            Some("- [CASE-1 Say \"hi\" #2: \\[notes\\] \\\\ café](CASE-1/epic.md)")
        );
    }

    #[test]
    fn the_index_lists_the_lines_in_the_order_given() {
        let index = index_file(&[line("CASE-2", "Second"), line("CASE-1", "First")], SITE);

        assert_eq!(index.path, "epics/index.md");
        assert_eq!(
            index.text,
            "---\nsource: jira\nsite: https://acme-labs.atlassian.net\n---\n- [CASE-2 Second](CASE-2/epic.md)\n- [CASE-1 First](CASE-1/epic.md)\n"
        );
    }

    #[test]
    fn a_key_that_is_no_folder_name_is_left_out_of_the_index() {
        assert_eq!(
            index_file(&[line("../x", "Out")], SITE),
            index_file(&[], SITE)
        );
    }

    #[test]
    fn a_description_is_markdown_or_else_plain_lines_or_nothing() {
        let rich = json!({"type": "doc", "version": 1, "content": [
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Why"}]},
            {"type": "bulletList", "content": [
                {"type": "listItem", "content": [{"type": "paragraph", "content": [
                    {"type": "text", "text": "see "},
                    {"type": "text", "text": "the page", "marks": [{"type": "link", "attrs": {"href": "https://acme-labs.atlassian.net/wiki"}}]}
                ]}]}
            ]}
        ]});
        let blank = json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "   "}]}
        ]});
        let empty = json!({"type": "doc", "version": 1, "content": []});

        let text = description_text(&rich).unwrap();

        assert!(text.contains("## Why"), "{text}");
        assert!(text.contains("the page"), "{text}");
        assert!(
            text.contains("https://acme-labs.atlassian.net/wiki"),
            "{text}"
        );
        assert_eq!(description_text(&blank), None);
        assert_eq!(description_text(&empty), None);
    }

    #[test]
    fn a_description_with_a_part_markdown_cannot_hold_falls_back_to_plain_lines() {
        let doc = json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [{"type": "text", "text": "Before"}]},
            {"type": "paragraph", "content": [{"type": "text", "text": "kept", "marks": [{"type": "textColor", "attrs": {"color": "#ff0000"}}]}]}
        ]});

        let text = description_text(&doc).unwrap();

        assert!(text.contains("Before"), "{text}");
        assert!(text.contains("kept"), "{text}");
    }

    #[test]
    fn a_description_of_only_a_card_or_an_image_is_written() {
        let only = |node: Value| json!({"type": "doc", "version": 1, "content": [node]});
        let address = "https://a.test/design";
        let card = |kind: &str| only(json!({"type": kind, "attrs": {"url": address}}));
        let image = only(json!({"type": "mediaSingle", "content": [
            {"type": "media", "attrs": {"type": "file", "id": "a1"}}
        ]}));
        let mixed = json!({"type": "doc", "version": 1, "content": [
            {"type": "paragraph", "content": [
                {"type": "text", "text": "Due "},
                {"type": "date", "attrs": {"timestamp": "1764547200000"}}
            ]},
            {"type": "blockCard", "attrs": {"url": address}},
            {"type": "panel", "content": [{"type": "mediaGroup", "content": [
                {"type": "media", "attrs": {"id": "a2"}}
            ]}]},
            {"type": "extension", "attrs": {"extensionKey": "toc"}},
            {"type": "embedCard", "attrs": {"data": {}}},
            {"type": "rule"}
        ]});

        assert_eq!(
            description_text(&card("blockCard")).as_deref(),
            Some(address)
        );
        assert_eq!(
            description_text(&card("embedCard")).as_deref(),
            Some(address)
        );
        assert_eq!(description_text(&image).as_deref(), Some("[Image]"));
        assert_eq!(
            description_text(&mixed).unwrap(),
            format!("Due [Date]\n{address}\n[Image]\n[Macro]\n[Link card]\n---")
        );
    }

    #[test]
    fn a_file_is_ours_only_with_a_closed_front_matter_of_this_site() {
        let held = issue_file(&row("CASE-1", "Export"), &Home::Epic, None, SITE)
            .unwrap()
            .text;
        let slashed = format!("---\nsource: jira\nsite: \"{SITE}/\"\n---\n");

        assert!(ours(&held, SITE));
        assert!(ours(&slashed, SITE));
        assert!(ours(&held, &format!("{SITE}/")));
        for other in [
            "a note of mine".to_owned(),
            "---\ntype: epic\n---\n".to_owned(),
            "---\nsource: jira\n---\n".to_owned(),
            format!("---\nsource: jira\nsite: {SITE}\n"),
            "---\nsource: jira\nsite: https://other.atlassian.net\n---\n".to_owned(),
        ] {
            assert!(!ours(&other, SITE), "{other:?}");
        }
        assert_eq!(
            classify(
                "---\nsource: jira\nsite: https://other.atlassian.net\n---\n",
                SITE,
            ),
            FileOwner::OtherSite
        );
        assert_eq!(classify(&held, SITE), FileOwner::Ours);
        assert_eq!(classify("a note of mine", SITE), FileOwner::Foreign);
        assert_eq!(
            classify(
                "---\nsource: jira\nsite: https://other.atlassian.net\n",
                SITE
            ),
            FileOwner::Foreign
        );
        assert_eq!(
            classify(
                "---\nsource: jira\nsite: 'https://other.atlassian.net' trailing\n---\n",
                SITE,
            ),
            FileOwner::Foreign
        );
    }

    #[test]
    fn classify_part_distinguishes_own_other_site_and_foreign_cut_short_headers() {
        for foreign_part in [
            "---\nsource: jira\nsite:\n---\n",
            "---\nsource: jira\nsite: \"\"\n---\n",
            "---\nsource: jira\nsite: \"   \"\n---\n",
            "---\nsource: jira\nsite: \nupdated: 2026",
            "---\nsite: ",
            "---\nsite: https://acme",
            "---\nsite: https://acme-labs.atlassian.net",
            "---\nsite: https://other.atlassian.net",
            "---\nsite: https://other.atlassian.net\nupdated: 2026",
            "---\nsite: https://acme-labs.atlassian.net\nupdated: 2026",
            "---\nsource: jira\nsite: \"\"",
            "---\nsource: jira\nsite: \"   \"",
            "---\nsource: jira\nsite: \"   ",
            "---\nsource: jira\nsite: ''",
            "---\nsource: jira\nsite: '   '",
            "---\nsource: jira\nsite: '   ",
            "---\nsource: jira\nsite: \"https://other.atlassian.net\" trailing",
            "---\nsource: jira\nsite: 'https://other.atlassian.net' trailing",
            "---\nsource: jira\nsite: \"https://acme-labs.atlassian.net\" trailing",
            "---\nsource: jira\nsite: 'https://acme-labs.atlassian.net' trailing",
            "---\nsource: jira\n---",
            "---\nsource: jira\n--",
            "---\ntype: epic\n---",
        ] {
            assert_eq!(
                classify_part(foreign_part, SITE),
                FileOwner::Foreign,
                "{foreign_part:?}"
            );
        }
        for own_part in [
            "---\nsource: jira\nsite: https://acme",
            "---\nsource: jira\nsite: \"https://acme",
            "---\nsource: jira\nsite: \"https://acme-labs.atlassian.net",
            "---\nsource: jira\nsite: \"https://acme-labs.atlassian.net\"",
            "---\nsource: jira\nsite: 'https://acme",
            "---\nsource: jira\nsite: 'https://acme-labs.atlassian.net",
            "---\nsource: jira\nsite: 'https://acme-labs.atlassian.net'",
            "---\nsource: jira\nsite: https://acme-labs.atlassian.net//",
            "---\nsource: jira\nsite: https://acme-labs.atlassian.net\n--",
        ] {
            assert_eq!(
                classify_part(own_part, SITE),
                FileOwner::Ours,
                "{own_part:?}"
            );
        }
        for other_part in [
            "---\nsource: jira\nsite: https://other",
            "---\nsource: jira\nsite: \"https://other",
            "---\nsource: jira\nsite: 'https://other",
            "---\nsource: jira\nsite: \"https://acme   ",
            "---\nsource: jira\nsite: https://other.atlassian.net\nupdated: 2026",
            "---\nsource: jira\nsite: https://other.atlassian.net\n--",
            "---\nsource: jira\nsite: https://other.atlassian.net\nsite: https://acme-labs.atlassian.net",
            "---\nsource: jira\nsite: https://other.atlassian.net\nsite: \"https://acme-labs.atlassian.net\"",
            "---\nsource: jira\nsite: https://other.atlassian.net\nsite: \"https://acme",
            "---\nsource: jira\nsite: https://other.atlassian.net\nsite: 'https://acme",
        ] {
            assert_eq!(
                classify_part(other_part, SITE),
                FileOwner::OtherSite,
                "{other_part:?}"
            );
        }
    }

    #[test]
    fn copy_layout_dir_matches_only_valid_app_folder_shapes() {
        for accepted in [
            "epics",
            "epics/CASE-1",
            "epics/2FA-5",
            "epics/TÂCHE-5",
            "epics/MY-TEAM-7/stories",
            "epics/CASE-1/stories/CASE-2",
            "epics/TÂCHE-1/stories/2FA-5",
            "backlogs",
            "backlogs/CASE",
            "backlogs/2FA",
            "backlogs/TÂCHE",
            "backlogs/MY-TEAM/sub-task",
            "backlogs/2FA/task/2FA-5",
            "backlogs/TÂCHE/tâche/TÂCHE-5",
            "backlogs/CASE/tâche/CASE-7",
        ] {
            assert!(is_copy_layout_dir(Path::new(accepted)), "{accepted}");
        }
        for rejected in [
            "",
            "notes",
            "epics/notes",
            "epics/my-notes",
            "epics/CASE-1/my-notes",
            "epics/foo/stories",
            "epics/foo/stories/bar",
            "epics/CASE-1/stories/my-notes",
            "epics/CASE-1/stories/CASE-2/extra",
            "backlogs/2026",
            "backlogs/personal",
            "backlogs/personal/drafts",
            "backlogs/CASE/My Notes",
            "backlogs/CASE/drafts_v2",
            "backlogs/CASE/task/OTHER-1",
            "backlogs/CASE/task/notes",
            "../epics",
            "/epics",
        ] {
            assert!(!is_copy_layout_dir(Path::new(rejected)), "{rejected}");
        }
    }
}
