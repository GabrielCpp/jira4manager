use std::fmt::Write as _;

use jira_api::IssueRow;

use crate::copy_folder::CopyFile;

const SOURCE: &str = "jira";
pub const INDEX: &str = "epics/index.md";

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

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[must_use]
pub fn epic_file(row: &IssueRow, site: &str) -> Option<CopyFile> {
    let key = row.key.as_str();
    if !names_a_folder(key) {
        return None;
    }
    let fields = &row.fields;
    Some(CopyFile {
        path: format!("epics/{key}/epic.md"),
        text: format!(
            "---\ntype: epic\nid: {key}\ntitle: {}\nstatus: {}\nsource: {SOURCE}\nsite: {site}\nupdated: {}\n---\n# {}\n",
            quoted(&fields.summary),
            quoted(&fields.status.name),
            fields.updated,
            fields.summary,
        ),
    })
}

#[must_use]
pub fn index_file(rows: &[IssueRow], site: &str) -> CopyFile {
    let mut text = format!("---\nsource: {SOURCE}\nsite: {site}\n---\n");
    for row in rows.iter().filter(|row| names_a_folder(&row.key)) {
        let key = &row.key;
        let label = format!("{key} {}", row.fields.summary)
            .replace('\\', "\\\\")
            .replace('[', "\\[")
            .replace(']', "\\]");
        let _ = writeln!(text, "- [{label}]({key}/epic.md)");
    }
    CopyFile {
        path: INDEX.to_owned(),
        text,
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

    const SITE: &str = "https://acme-labs.atlassian.net";

    fn row(key: &str, summary: &str) -> IssueRow {
        let mut row = row_with(key, summary, "To Do");
        row.fields.updated = "2026-12-01T10:00:00.000+0000".to_owned();
        row
    }

    #[test]
    fn a_file_of_the_app_stopped_anywhere_is_still_its_own() {
        let row = row("CASE-1", "Export reports \u{2014} phase 2");
        let slashed = format!("{SITE}/");
        let texts = [
            epic_file(&row, SITE).unwrap().text,
            epic_file(&row, &slashed).unwrap().text,
            index_file(std::slice::from_ref(&row), SITE).text,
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
        let file = epic_file(&row("CASE-1", "Export reports"), SITE).unwrap();

        assert_eq!(file.path, "epics/CASE-1/epic.md");
        assert_eq!(
            file.text,
            "---\ntype: epic\nid: CASE-1\ntitle: \"Export reports\"\nstatus: \"To Do\"\nsource: jira\nsite: https://acme-labs.atlassian.net\nupdated: 2026-12-01T10:00:00.000+0000\n---\n# Export reports\n"
        );
    }

    #[test]
    fn a_title_yaml_cannot_read_plain_reads_back_unchanged() {
        let summary = "Say \"hi\" #2: [notes] \\ café";

        let file = epic_file(&row("CASE-1", summary), SITE).unwrap();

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
        let index = index_file(&[row("CASE-1", summary)], SITE);
        assert_eq!(
            index.text.lines().last(),
            Some("- [CASE-1 Say \"hi\" #2: \\[notes\\] \\\\ café](CASE-1/epic.md)")
        );
    }

    #[test]
    fn the_index_lists_the_rows_in_the_order_given() {
        let index = index_file(&[row("CASE-2", "Second"), row("CASE-1", "First")], SITE);

        assert_eq!(index.path, "epics/index.md");
        assert_eq!(
            index.text,
            "---\nsource: jira\nsite: https://acme-labs.atlassian.net\n---\n- [CASE-2 Second](CASE-2/epic.md)\n- [CASE-1 First](CASE-1/epic.md)\n"
        );
    }

    #[test]
    fn a_key_that_is_no_folder_name_is_left_out() {
        assert_eq!(epic_file(&row("../x", "Out"), SITE), None);
        assert_eq!(
            index_file(&[row("../x", "Out")], SITE),
            index_file(&[], SITE)
        );
    }

    #[test]
    fn a_file_is_ours_only_with_a_closed_front_matter_of_this_site() {
        let held = epic_file(&row("CASE-1", "Export"), SITE).unwrap().text;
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
