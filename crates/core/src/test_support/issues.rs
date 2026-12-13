use jira_api::local_jira::{Call, FakeJira, Recorded};
use jira_api::scenario;

#[must_use]
pub fn jira_with_open_issues(project: &str, count: usize) -> FakeJira {
    let jira = FakeJira::mockup_world();
    scenario::with_open_issues(&jira, project, count);
    let keys: Vec<String> = (1..=count).map(|at| format!("{project}-{at}")).collect();
    move_to_review(&jira, &keys);
    jira
}

pub fn move_to_review(jira: &FakeJira, keys: &[String]) {
    jira.with_world(|world| {
        for key in keys {
            if let Some(issue) = world.issue_mut(key) {
                IN_REVIEW.clone_into(&mut issue.status);
            }
        }
    });
}

const IN_REVIEW: &str = "In Review";

#[must_use]
pub fn requests_of(jira: &FakeJira, call: Call) -> Vec<Recorded> {
    jira.requests()
        .into_iter()
        .filter(|request| request.call == call)
        .collect()
}

#[must_use]
pub fn searches(jira: &FakeJira) -> Vec<Recorded> {
    requests_of(jira, Call::SearchOpen)
}

#[must_use]
pub fn open_issue_order(jira: &FakeJira) -> Vec<String> {
    let Some(first) = searches(jira).into_iter().next() else {
        return Vec::new();
    };
    let answer = jira.with_world(|world| world.search(&first.detail, Some(5000), &[], None));
    answer
        .map(|answer| {
            answer.body["issues"]
                .as_array()
                .map(|issues| {
                    issues
                        .iter()
                        .filter_map(|issue| issue["key"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn labelled_world(first: (&str, &str), second: (&str, &str)) -> FakeJira {
    let jira = FakeJira::mockup_world();
    scenario::with_create_people(&jira);
    jira.with_world(|world| {
        for (key, label) in [first, second] {
            if let Some(issue) = world.issue_mut(key) {
                issue.labels = vec![label.to_owned()];
            }
        }
    });
    jira
}
