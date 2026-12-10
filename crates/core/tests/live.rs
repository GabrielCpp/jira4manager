#![allow(clippy::unwrap_used)]
#![cfg(feature = "live")]

use j4m_core::JiraConnector;
use j4m_core::adapters::HttpConnector;
use j4m_core::test_support::epic_request;
use jira_api::{
    BacklogSearch, Credentials, EPIC_ROW_FIELDS, IssueType, JiraError, LoopbackHttp, PAGE_SIZE,
    SectionList, SectionQuery, Site, Token,
};
use tokio::runtime::{Builder, Runtime};

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set to run the live test"))
}

#[test]
#[ignore = "needs JIRA_SITE, JIRA_EMAIL and JIRA_TOKEN for a real Jira site"]
fn the_real_jira_answers_myself_and_lists_projects() {
    let site = Site::parse(&variable("JIRA_SITE"), LoopbackHttp::Refused).unwrap();
    let credentials = Credentials::new(
        site,
        variable("JIRA_EMAIL"),
        Token::new(variable("JIRA_TOKEN")),
    );
    let api = HttpConnector::new().connect(&credentials);
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let me = runtime.block_on(api.myself()).unwrap();
    assert_ne!(me.account_id, "");
    assert_ne!(me.display_name, "");
    let page = runtime.block_on(api.projects_page(0)).unwrap();
    let keys: Vec<&str> = page
        .values
        .iter()
        .map(|project| project.key.as_str())
        .collect();
    assert_ne!(keys, Vec::<&str>::new());
    assert!(!keys.contains(&""));
}

fn connect() -> std::sync::Arc<dyn jira_api::JiraApi> {
    let site = Site::parse(&variable("JIRA_SITE"), LoopbackHttp::Refused).unwrap();
    let credentials = Credentials::new(
        site,
        variable("JIRA_EMAIL"),
        Token::new(variable("JIRA_TOKEN")),
    );
    HttpConnector::new().connect(&credentials)
}

#[test]
#[ignore = "creates one issue on the sandbox site named by JIRA_SITE"]
fn the_sandbox_answers_the_create_questions() {
    use std::io::Write as _;

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();

    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    for kind in &types {
        writeln!(
            report,
            "{project} type {} id={} hierarchyLevel={:?} subtask={}",
            kind.name, kind.id, kind.hierarchy_level, kind.subtask
        )
        .unwrap();
    }
    let task = types
        .iter()
        .find(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
        .unwrap();
    let boards = runtime
        .block_on(api.project_boards(&project, 0))
        .unwrap()
        .values;
    writeln!(report, "{project} boards {boards:?}").unwrap();
    let statuses = runtime.block_on(api.project_statuses(&project)).unwrap();
    let first = statuses
        .iter()
        .find(|entry| entry.id == task.id)
        .and_then(|entry| entry.statuses.first())
        .unwrap();
    writeln!(
        report,
        "{project} {} first status {}",
        task.name, first.name
    )
    .unwrap();

    let created = runtime
        .block_on(api.create_issue(&jira_api::NewIssue {
            project_key: project.clone(),
            type_id: task.id.clone(),
            summary: "j4m live create check".to_owned(),
            description: adf::from_markdown("Created by the live check"),
            values: Vec::new(),
        }))
        .unwrap();
    let landed = runtime.block_on(api.read_status(&created.key)).unwrap();
    writeln!(
        report,
        "created {} landed in {}",
        created.key, landed.fields.status.name
    )
    .unwrap();
    if boards.first().is_some_and(|board| board.kind == "kanban") {
        assert_eq!(landed.fields.status.name, first.name);
    }
}

#[test]
#[ignore = "reads the create screens of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_create_screens_show_the_rank_key() {
    use std::io::Write as _;

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let mut seen = 0;
    for kind in &types {
        let fields = runtime
            .block_on(api.create_fields(&project, &kind.id))
            .unwrap();
        writeln!(
            report,
            "{project} {} holds {} fields",
            kind.name,
            fields.len()
        )
        .unwrap();
        for field in &fields {
            let custom = field.schema.custom.as_deref().unwrap_or_default();
            if field.name.eq_ignore_ascii_case("rank") || custom.to_lowercase().contains("rank") {
                seen += 1;
                writeln!(
                    report,
                    "{project} {} rank field id={} name={} schema.custom={custom}",
                    kind.name, field.field_id, field.name
                )
                .unwrap();
            }
        }
    }
    writeln!(report, "{project} rank fields seen: {seen}").unwrap();
}

#[test]
#[ignore = "reads the create screens of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_create_screens_show_the_choice_and_date_keys() {
    use std::io::Write as _;

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let mut seen = 0;
    for kind in &types {
        let fields = runtime
            .block_on(api.create_fields(&project, &kind.id))
            .unwrap();
        for field in &fields {
            let custom = field
                .schema
                .custom
                .as_deref()
                .unwrap_or_default()
                .to_lowercase();
            let wanted = field.field_id == "priority"
                || ["radio", "checkbox", "datepicker", "select"]
                    .iter()
                    .any(|part| custom.contains(part));
            if wanted {
                seen += 1;
                writeln!(
                    report,
                    "{project} {} field={} name={} schema={:?} allowed={:?} default={:?}",
                    kind.name,
                    field.field_id,
                    field.name,
                    field.schema,
                    field.allowed_values,
                    field.default_value
                )
                .unwrap();
            }
        }
    }
    writeln!(report, "{project} choice and date fields seen: {seen}").unwrap();
}

#[test]
#[ignore = "creates one issue on the sandbox site named by JIRA_SITE"]
fn the_sandbox_keeps_each_value_shape() {
    use std::io::Write as _;

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let story = types.iter().find(|kind| kind.name == "Story").unwrap();
    let screen = runtime
        .block_on(api.create_fields(&project, &story.id))
        .unwrap();
    let kind_of = |id: &str| screen.iter().find(|field| field.field_id == id);

    let mut values = Vec::new();
    if let Some(priority) = kind_of("priority") {
        let high = priority
            .allowed_values
            .iter()
            .find(|value| value.label() == "High")
            .unwrap();
        values.push(("priority".to_owned(), serde_json::json!({"id": high.id})));
    }
    if let Some(due) = kind_of("duedate") {
        values.push((due.field_id.clone(), serde_json::json!("2026-12-01")));
    }
    for field in &screen {
        let custom = field.schema.custom.as_deref().unwrap_or_default();
        if custom.ends_with(":multicheckboxes") {
            let first = field.allowed_values.first().unwrap();
            values.push((
                field.field_id.clone(),
                serde_json::json!([{"value": first.label()}]),
            ));
        }
        if custom.ends_with(":datepicker") {
            values.push((field.field_id.clone(), serde_json::json!("2026-11-30")));
        }
        if custom.ends_with("jsw-story-points") {
            values.push((field.field_id.clone(), serde_json::json!(8)));
        }
    }
    let sent: Vec<&str> = values.iter().map(|(id, _)| id.as_str()).collect();
    writeln!(report, "{project} Story sends {sent:?}").unwrap();

    let created = runtime
        .block_on(api.create_issue(&jira_api::NewIssue {
            project_key: project.clone(),
            type_id: story.id.clone(),
            summary: "j4m live value shapes".to_owned(),
            description: adf::from_markdown("# Heading\n\n- one\n- two"),
            values,
        }))
        .unwrap();
    let read = runtime.block_on(api.read_issue(&created.key)).unwrap();
    writeln!(report, "created {} and read it back", read.key).unwrap();
    assert!(read.fields.description.is_some());
}

#[test]
#[ignore = "creates four issues on the sandbox site named by JIRA_SITE"]
fn the_sandbox_makes_a_label_and_keeps_no_assignee_for_null() {
    use std::io::Write as _;

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let task = types
        .iter()
        .find(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
        .unwrap();
    let make = |summary: &str, values: Vec<(String, serde_json::Value)>| {
        runtime.block_on(api.create_issue(&jira_api::NewIssue {
            project_key: project.clone(),
            type_id: task.id.clone(),
            summary: summary.to_owned(),
            description: adf::from_markdown("Created by the live check"),
            values,
        }))
    };

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let fresh = format!("j4m-live-{stamp}");
    let all_labels = || {
        let mut found = Vec::new();
        let mut start = 0;
        loop {
            let page = runtime.block_on(api.labels_page(start)).unwrap();
            start += u32::try_from(page.values.len()).unwrap();
            let last = page.is_final(usize::try_from(jira_api::LABEL_PAGE_SIZE).unwrap());
            found.extend(page.values);
            if last {
                break found;
            }
        }
    };
    let before = all_labels();
    writeln!(report, "labels before the create: {}", before.len()).unwrap();
    assert!(!before.contains(&fresh));
    let labelled = make(
        "j4m live label",
        vec![("labels".to_owned(), serde_json::json!([fresh]))],
    )
    .unwrap();
    let row_of = |key: &str| {
        let jql = j4m_core::jql::ListQuery::of(
            j4m_core::snapshot::GroupKind::ToDo,
            &project,
            std::slice::from_ref(&task.id),
            None,
            "",
        )
        .jql();
        for _ in 0..10 {
            let mut token: Option<String> = None;
            for _ in 0..10 {
                let page = runtime
                    .block_on(api.search_jql(&jql, &jira_api::ROW_FIELDS, token.as_deref()))
                    .unwrap();
                if let Some(row) = page.issues.iter().find(|row| row.key == key) {
                    return row.clone();
                }
                token.clone_from(&page.next_page_token);
                if !page.continues() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        panic!("{key} is not in the to-do Tasks");
    };
    let read = row_of(&labelled.key);
    writeln!(report, "{} labels {:?}", read.key, read.fields.labels).unwrap();
    assert!(read.fields.labels.contains(&fresh));
    let after = all_labels();
    writeln!(
        report,
        "labels after the create: {} and {fresh} listed: {}",
        after.len(),
        after.contains(&fresh)
    )
    .unwrap();

    let spaced = make(
        "j4m live label with a space",
        vec![("labels".to_owned(), serde_json::json!(["has space"]))],
    );
    writeln!(report, "label with a space answered {spaced:?}").unwrap();

    let none = make("j4m live no assignee key", Vec::new()).unwrap();
    let null = make(
        "j4m live assignee null",
        vec![("assignee".to_owned(), serde_json::Value::Null)],
    )
    .unwrap();
    for key in [&none.key, &null.key] {
        let read = row_of(key);
        writeln!(report, "{key} assignee {:?}", read.fields.assignee).unwrap();
    }
}

#[test]
#[ignore = "creates two issues per project style on the sandbox site named by JIRA_SITE"]
fn the_sandbox_clears_a_parent_with_a_null_parent_field() {
    use std::io::Write as _;

    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let mut projects = Vec::new();
    loop {
        let start = u32::try_from(projects.len()).unwrap();
        let page = runtime.block_on(api.projects_page(start)).unwrap();
        let last = page.is_last == Some(true) || page.values.is_empty();
        projects.extend(page.values);
        if last {
            break;
        }
    }

    let mut checked: Vec<Option<String>> = Vec::new();
    for project in &projects {
        if checked.contains(&project.style) {
            continue;
        }
        let types = runtime.block_on(api.creatable_types(&project.key)).unwrap();
        let at = |level: i32| {
            types
                .iter()
                .find(|kind| kind.hierarchy_level == Some(level) && !kind.subtask)
        };
        let (Some(epic), Some(task)) = (at(1), at(0)) else {
            continue;
        };
        let make = |type_id: &str, summary: &str, values| {
            runtime
                .block_on(api.create_issue(&jira_api::NewIssue {
                    project_key: project.key.clone(),
                    type_id: type_id.to_owned(),
                    summary: summary.to_owned(),
                    description: None,
                    values,
                }))
                .unwrap()
                .key
        };
        let parent = make(&epic.id, "j4m live parent", Vec::new());
        let child = make(
            &task.id,
            "j4m live child",
            vec![("parent".to_owned(), serde_json::json!({"key": parent}))],
        );
        let parent_of = || {
            let read = runtime
                .block_on(api.read_content(&child, "parent"))
                .unwrap();
            read.fields
                .get("parent")
                .and_then(|held| held.get("key"))
                .and_then(|key| key.as_str().map(str::to_owned))
        };
        assert_eq!(parent_of(), Some(parent.clone()));
        let clear = jira_api::IssueEdit::field("parent", serde_json::Value::Null);
        let answer = runtime.block_on(api.edit_issue(&child, &clear));
        let after = parent_of();
        writeln!(
            report,
            "{} style {:?}: {child} clearing {parent} answered {answer:?}, parent now {after:?}",
            project.key, project.style
        )
        .unwrap();
        assert!(answer.is_ok());
        assert_eq!(after, None);
        checked.push(project.style.clone());
    }
    writeln!(report, "styles checked: {checked:?}").unwrap();
    assert_ne!(checked, Vec::<Option<String>>::new());
}

fn level_one_types(
    api: &std::sync::Arc<dyn jira_api::JiraApi>,
    runtime: &Runtime,
    project: &str,
    types: &[IssueType],
) -> Vec<IssueType> {
    use std::io::Write as _;

    let fallback = types.iter().any(|kind| kind.hierarchy_level.is_none());
    let levels = if fallback {
        let page = runtime.block_on(api.projects_page(0)).unwrap();
        let found = page.values.iter().find(|held| held.key == project).unwrap();
        runtime
            .block_on(api.project_issue_types(&found.id))
            .unwrap()
    } else {
        Vec::new()
    };
    let mut report = std::io::stderr();
    writeln!(report, "{project} used issuetype/project: {fallback}").unwrap();
    types
        .iter()
        .filter(|kind| {
            let level = kind.hierarchy_level.or_else(|| {
                levels
                    .iter()
                    .find(|held| held.id == kind.id)
                    .and_then(|held| held.hierarchy_level)
            });
            level == Some(1)
        })
        .cloned()
        .collect()
}

#[test]
#[ignore = "reads the epics of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_lists_the_epics_of_the_project() {
    use std::io::Write as _;

    let project = variable("JIRA_PROJECT");
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();

    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    for kind in &types {
        writeln!(
            report,
            "{project} creatable type {} id={} hierarchyLevel={:?}",
            kind.name, kind.id, kind.hierarchy_level
        )
        .unwrap();
    }
    let epic_ids: Vec<String> = level_one_types(&api, &runtime, &project, &types)
        .into_iter()
        .map(|kind| kind.id)
        .collect();
    assert_ne!(epic_ids, Vec::<String>::new());

    let open = jira_api::IssueQuery::new(&project, &epic_ids, jira_api::PortScope::OpenEpicRows);
    let epics = runtime.block_on(api.search_page(&open, None)).unwrap();
    for row in &epics.issues {
        writeln!(report, "{project} open epic {}", row.key).unwrap();
    }
    let keys: Vec<String> = epics.issues.iter().map(|row| row.key.clone()).collect();
    writeln!(
        report,
        "{project} open epics on the first page: {}",
        keys.len()
    )
    .unwrap();
    if keys.is_empty() {
        return;
    }
    let asked = &keys[..keys.len().min(100)];
    let progress = jira_api::IssueQuery::under(&project, asked, jira_api::PortScope::Progress);
    let children = runtime.block_on(api.search_page(&progress, None)).unwrap();
    for row in &children.issues {
        let parent = row.fields.parent.as_ref().map(|held| held.key.as_str());
        let category = row
            .fields
            .status
            .status_category
            .as_ref()
            .map(|held| held.key.as_str());
        writeln!(
            report,
            "{} parent={parent:?} category={category:?}",
            row.key
        )
        .unwrap();
        assert!(parent.is_some_and(|key| asked.iter().any(|asked| asked == key)));
    }
    writeln!(
        report,
        "{project} children on the first progress page: {}",
        children.issues.len()
    )
    .unwrap();
}

#[test]
#[ignore = "creates one epic in the project named by JIRA_PROJECT"]
fn the_sandbox_creates_an_epic_through_the_epic_screen() {
    use std::io::Write as _;

    let project = variable("JIRA_PROJECT");
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();

    let types = runtime.block_on(api.creatable_types(&project)).unwrap();
    let kind = level_one_types(&api, &runtime, &project, &types)
        .into_iter()
        .next()
        .unwrap();
    let screen = runtime
        .block_on(api.create_fields(&project, &kind.id))
        .unwrap();
    for field in &screen {
        writeln!(
            report,
            "{project} {} field={} name={} required={} default={} custom={:?}",
            kind.name,
            field.field_id,
            field.name,
            field.required,
            field.has_default_value,
            field.schema.custom
        )
        .unwrap();
    }
    let epic_name: Vec<(&str, bool)> = screen
        .iter()
        .filter(|field| {
            field
                .schema
                .custom
                .as_deref()
                .is_some_and(|custom| custom.ends_with(":gh-epic-label"))
        })
        .map(|field| (field.field_id.as_str(), field.required))
        .collect();
    writeln!(report, "{project} gh-epic-label fields {epic_name:?}").unwrap();

    let summary = "j4m live new epic";
    let request = epic_request(&project, kind.clone(), &screen, summary).unwrap();
    let sent: Vec<&str> = request.values.iter().map(|(id, _)| id.as_str()).collect();
    writeln!(report, "{project} {} sends {sent:?}", kind.name).unwrap();
    let created = runtime.block_on(api.create_issue(&request)).unwrap();
    let row = runtime
        .block_on(api.read_row(&created.key, &EPIC_ROW_FIELDS))
        .unwrap();
    writeln!(
        report,
        "created {} with status {}",
        row.key, row.fields.status.name
    )
    .unwrap();
    assert_eq!(row.fields.summary, summary);
}

#[test]
#[ignore = "reads the first board of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_lists_the_kanban_board() {
    use std::io::Write as _;

    let project = variable("JIRA_PROJECT");
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();

    let boards = runtime
        .block_on(api.project_boards(&project, 0))
        .unwrap()
        .values;
    writeln!(report, "{project} boards {boards:?}").unwrap();
    let board = boards.first().unwrap();
    writeln!(report, "{project} first board type {}", board.kind).unwrap();
    let configuration = runtime.block_on(api.board_configuration(board.id)).unwrap();
    for column in &configuration.columns {
        writeln!(
            report,
            "column {} statuses {:?}",
            column.name, column.status_ids
        )
        .unwrap();
    }
    writeln!(report, "sub-query {:?}", configuration.sub_query).unwrap();
    let backlog = configuration
        .columns
        .iter()
        .position(|column| column.name == "Backlog");
    let status_ids: Vec<String> = configuration
        .columns
        .iter()
        .enumerate()
        .filter(|(at, _)| Some(*at) != backlog)
        .flat_map(|(_, column)| column.status_ids.clone())
        .collect();
    assert_ne!(status_ids, Vec::<String>::new());
    let query = jira_api::BoardIssueQuery {
        list: jira_api::CardList::Board {
            board_id: board.id,
            sub_query: configuration.sub_query,
        },
        status_ids,
    };
    writeln!(report, "board jql {}", query.jql()).unwrap();
    let page = runtime
        .block_on(api.board_issues_page(&query, None))
        .unwrap();
    for row in &page.issues {
        let level = row
            .fields
            .issuetype
            .as_ref()
            .and_then(|kind| kind.hierarchy_level);
        writeln!(report, "{} hierarchyLevel={level:?}", row.key).unwrap();
    }
    writeln!(
        report,
        "{project} rows on the first board page: {}, isLast {:?}",
        page.issues.len(),
        page.is_last
    )
    .unwrap();
}

fn redact(value: &mut serde_json::Value, host: &str) {
    const ACCOUNT: &str = "5b10a2844c20165700ede21g";
    match value {
        serde_json::Value::Object(held) => {
            held.remove("avatarUrls");
            held.remove("timeZone");
            for (key, inner) in held.iter_mut() {
                let stand_in = match key.as_str() {
                    "displayName" => Some("Ana Ruiz"),
                    "emailAddress" => Some("ana.ruiz@acme-labs.test"),
                    "accountId" => Some(ACCOUNT),
                    _ => None,
                };
                match stand_in {
                    Some(text) => *inner = text.into(),
                    None => redact(inner, host),
                }
            }
        }
        serde_json::Value::Array(held) => held.iter_mut().for_each(|inner| redact(inner, host)),
        serde_json::Value::String(text) => {
            *text = text.replace(host, "acme-labs.atlassian.net");
            if let Some(at) = text.find("accountId=") {
                text.truncate(at + "accountId=".len());
                text.push_str(ACCOUNT);
            }
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {}
    }
}

#[test]
#[ignore = "reads the kanban backlog of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_reads_the_kanban_backlog() {
    use std::io::Write as _;

    let project = variable("JIRA_PROJECT");
    let site = Site::parse(&variable("JIRA_SITE"), LoopbackHttp::Refused).unwrap();
    let host = site.as_str().trim_start_matches("https://").to_owned();
    let api = connect();
    let client = jira_api::default_client();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let mut report = std::io::stderr();
    let mut show = |path: &str, parameters: &[(&str, String)]| {
        let (status, text) = runtime.block_on(async {
            let answer = client
                .get(site.url(path))
                .basic_auth(variable("JIRA_EMAIL"), Some(variable("JIRA_TOKEN")))
                .query(parameters)
                .send()
                .await
                .unwrap();
            (answer.status().as_u16(), answer.text().await.unwrap())
        });
        let mut payload: serde_json::Value = serde_json::from_str(&text).unwrap();
        redact(&mut payload, &host);
        writeln!(report, "GET {path} {parameters:?} answered {status}").unwrap();
        writeln!(report, "{payload:#}").unwrap();
    };

    let boards = runtime
        .block_on(api.project_boards(&project, 0))
        .unwrap()
        .values;
    let board = boards.first().unwrap();
    let configuration = runtime.block_on(api.board_configuration(board.id)).unwrap();
    let columns: Vec<&str> = configuration
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let backlog = configuration
        .columns
        .iter()
        .find(|column| column.name == "Backlog")
        .map(|column| column.status_ids.clone());
    let query = SectionQuery {
        list: SectionList::Kanban(board.id),
        project_key: project.clone(),
    };
    let listed = runtime.block_on(api.section_page(&query, None));
    show(
        &query.path(),
        &[
            ("fields", query.fields().join(",")),
            ("maxResults", PAGE_SIZE.to_string()),
        ],
    );
    let filter_id = configuration.filter_id.clone().unwrap();
    let filter_jql = runtime.block_on(api.filter_jql(&filter_id)).unwrap();
    show(&format!("/rest/api/3/filter/{filter_id}"), &[]);

    let keys = |page: &jira_api::SearchPage| {
        page.issues
            .iter()
            .map(|row| format!("{} {}", row.key, row.fields.status.name))
            .collect::<Vec<_>>()
    };
    let mut report = std::io::stderr();
    writeln!(
        report,
        "{project} board {} type {} columns {columns:?} Backlog statuses {backlog:?} filter {filter_id} jql {filter_jql}",
        board.id, board.kind
    )
    .unwrap();
    match listed {
        Ok(page) => writeln!(
            report,
            "{project} backlog list answered, isLast {:?}, token {}, keys {:?}",
            page.is_last,
            page.next_page_token.is_some(),
            keys(&page)
        )
        .unwrap(),
        Err(JiraError::Status { code: 400, .. } | JiraError::Plain { code: 400, .. }) => {
            let statuses = backlog
                .filter(|held| !held.is_empty())
                .unwrap_or_else(|| configuration.columns[0].status_ids.clone());
            let search = BacklogSearch::new(&filter_jql, &statuses);
            let page = runtime
                .block_on(api.backlog_search_page(&search, None))
                .unwrap();
            writeln!(
                report,
                "{project} backlog list refused with 400, search {} isLast {:?}, token {}, keys {:?}",
                search.jql,
                page.is_last,
                page.next_page_token.is_some(),
                keys(&page)
            )
            .unwrap();
        }
        Err(error) => panic!("the backlog list failed: {error:?}"),
    }
}

fn standard_task(
    runtime: &Runtime,
    api: &std::sync::Arc<dyn jira_api::JiraApi>,
    project: &str,
) -> IssueType {
    runtime
        .block_on(api.creatable_types(project))
        .unwrap()
        .into_iter()
        .find(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
        .unwrap()
}

#[test]
#[ignore = "creates one issue on the sandbox site named by JIRA_SITE"]
fn the_sandbox_finds_issues_by_text_in_the_enhanced_search() {
    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let task = standard_task(&runtime, &api, &project);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let words = format!("quillwort zephyrine{stamp}");
    let created = runtime
        .block_on(api.create_issue(&jira_api::NewIssue {
            project_key: project.clone(),
            type_id: task.id.clone(),
            summary: format!("j4m live text {words}"),
            description: adf::from_markdown("Created by the live text check"),
            values: Vec::new(),
        }))
        .unwrap();
    let jql = j4m_core::jql::ListQuery::of(
        j4m_core::snapshot::GroupKind::ToDo,
        &project,
        std::slice::from_ref(&task.id),
        None,
        &words,
    )
    .jql();

    let mut found = Vec::new();
    for _ in 0..30 {
        let page = runtime
            .block_on(api.search_jql(&jql, &jira_api::ROW_FIELDS, None))
            .unwrap();
        found = page.issues.into_iter().map(|row| row.key).collect();
        if found.contains(&created.key) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }

    assert_eq!(found, [created.key]);
}

#[test]
#[ignore = "reads the to-do count of the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_counts_the_to_do_query() {
    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let task = standard_task(&runtime, &api, &project);
    let query = j4m_core::jql::ListQuery::of(
        j4m_core::snapshot::GroupKind::ToDo,
        &project,
        std::slice::from_ref(&task.id),
        None,
        "",
    );

    let counted = runtime.block_on(api.count_issues(&query.count_jql()));
    let page = runtime
        .block_on(api.search_jql(&query.jql(), &jira_api::ROW_FIELDS, None))
        .unwrap();

    let count = counted.unwrap();
    assert!(
        count >= page.issues.len() as u64,
        "{count} < {}",
        page.issues.len()
    );
}

fn every_key(
    runtime: &Runtime,
    api: &std::sync::Arc<dyn jira_api::JiraApi>,
    jql: &str,
) -> Vec<String> {
    let mut keys = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let page = runtime
            .block_on(api.search_jql(jql, &jira_api::ROW_FIELDS, token.as_deref()))
            .unwrap();
        keys.extend(page.issues.iter().map(|row| row.key.clone()));
        if !page.continues() {
            break;
        }
        token.clone_from(&page.next_page_token);
    }
    keys.sort();
    keys
}

#[test]
#[ignore = "reads the bugs of one person in the project named by JIRA_PROJECT and writes nothing"]
fn the_sandbox_counts_one_persons_bugs_as_the_groups_add_up() {
    use j4m_core::jql::{ListQuery, ValueFilters, ValueKey};
    use j4m_core::snapshot::{GroupKind, Pill};

    let project = std::env::var("JIRA_PROJECT").unwrap_or_else(|_| "CASE1".to_owned());
    let api = connect();
    let runtime = Builder::new_multi_thread().enable_all().build().unwrap();
    let person = std::env::var("JIRA_ASSIGNEE")
        .unwrap_or_else(|_| runtime.block_on(api.myself()).unwrap().account_id);
    let bug = runtime
        .block_on(api.creatable_types(&project))
        .unwrap()
        .into_iter()
        .find(|kind| kind.hierarchy_level == Some(0) && !kind.subtask && kind.name == "Bug")
        .unwrap();
    let mut values = ValueFilters::default();
    values.toggle(
        Pill::Assignee,
        ValueKey::Person {
            account_id: person.clone(),
            name: person.clone(),
        },
    );
    let group = |kind| {
        let query = ListQuery::of(kind, &project, std::slice::from_ref(&bug.id), None, "")
            .with_picks(values.picks());
        every_key(&runtime, &api, &query.jql())
    };

    let mut open: Vec<String> = group(GroupKind::ToDo)
        .into_iter()
        .chain(group(GroupKind::InProgress))
        .collect();
    open.sort();
    let listed_open = every_key(
        &runtime,
        &api,
        &format!(
            "project = {project} AND issuetype = {} AND assignee in (\"{person}\") AND statusCategory != Done",
            bug.id
        ),
    );
    let done = group(GroupKind::Done);
    let listed_done = every_key(
        &runtime,
        &api,
        &format!(
            "project = {project} AND issuetype = {} AND assignee in (\"{person}\") AND statusCategory = Done AND updated >= -30d",
            bug.id
        ),
    );

    assert_eq!(open, listed_open);
    assert_eq!(done, listed_done);
}
