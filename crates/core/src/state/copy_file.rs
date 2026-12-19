use std::fmt::Write as _;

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
const EPIC_FOLDERS: &[Option<&str>] = &[Some(EPICS)];
const STORY_FOLDERS: &[Option<&str>] = &[Some(EPICS), None, Some(STORIES)];
const RECORD_FOLDERS: &[Option<&str>] = &[Some("backlogs"), None, None];
pub const ISSUE_FOLDERS: [&[Option<&str>]; 3] = [EPIC_FOLDERS, STORY_FOLDERS, RECORD_FOLDERS];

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

fn path_in(levels: &[Option<&str>], open: &[&str], key: &str, file: &str) -> String {
    let mut open = open.iter().copied();
    let mut names: Vec<&str> = levels
        .iter()
        .filter_map(|level| level.or_else(|| open.next()))
        .collect();
    names.extend([key, file]);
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
        Home::Epic => (
            path_in(EPIC_FOLDERS, &[], key, EPIC_FILE),
            "epic",
            Some(key),
        ),
        Home::Story { epic } => {
            if !names_a_folder(epic) {
                return None;
            }
            (
                path_in(STORY_FOLDERS, &[epic.as_str()], key, STORY_FILE),
                "story",
                Some(key),
            )
        }
        Home::Record => {
            let project = project_of(key).filter(|project| names_a_folder(project))?;
            let slug = type_slug(fields.issuetype.as_ref().map(|kind| kind.name.as_str()));
            (
                path_in(RECORD_FOLDERS, &[project, slug.as_str()], key, RECORD_FILE),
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

fn scalar(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        return serde_json::from_str(raw).ok();
    }
    let single = raw
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''));
    Some(single.map_or_else(|| raw.to_owned(), |held| held.replace("''", "'")))
}

#[must_use]
pub fn ours(text: &str, site: &str) -> bool {
    let mut lines = text.lines();
    if lines.next() != Some("---") {
        return false;
    }
    let (mut source, mut found) = (None, None);
    for line in lines {
        if line == "---" {
            return source.as_deref() == Some(SOURCE)
                && found.is_some_and(|held: String| same_site(&held, site));
        }
        if let Some(raw) = line.strip_prefix("source:") {
            source = scalar(raw);
        } else if let Some(raw) = line.strip_prefix("site:") {
            found = scalar(raw);
        }
    }
    false
}

#[must_use]
pub fn cut_short(text: &str, site: &str) -> bool {
    let fence = "---".to_owned();
    let source = format!("source: {SOURCE}");
    let site_line = format!("site: {}/", site.trim_end_matches('/'));
    let (whole, cut) = text
        .rsplit_once('\n')
        .map_or((None, text), |(whole, cut)| (Some(whole), cut));
    let mut lines = whole.into_iter().flat_map(|whole| whole.split('\n'));
    let Some(first) = lines.next() else {
        return fence.starts_with(cut);
    };
    let values = ["type: ", "id: ", "title: ", "status: ", "updated: "];
    let written = |line: &str| {
        values.iter().any(|value| line.starts_with(value))
            || line == source
            || line
                .strip_prefix("site: ")
                .is_some_and(|held| scalar(held).is_some_and(|held| same_site(&held, site)))
    };
    first == fence
        && lines.all(written)
        && (values
            .iter()
            .any(|value| value.starts_with(cut) || cut.starts_with(value))
            || source.starts_with(cut)
            || site_line.starts_with(cut)
            || fence.starts_with(cut))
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
                assert!(ours(held, SITE) || cut_short(held, SITE), "{held:?}");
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
    }
}
