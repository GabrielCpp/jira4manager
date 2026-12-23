use std::time::Duration;

use super::{issue_and_number, number, project, required, status_code};
use crate::local_jira::{Call, FakeGroup, FakeJira, ListFault};

pub(super) const SETTINGS: [&str; 8] = [
    "myself-refused",
    "projects-refused",
    "issue-read-refused",
    "open-page-waits",
    "projects-delay",
    "issue-read-delay",
    "offers-delay",
    "issue-edit-delay",
];

pub(super) fn apply(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    if name == "issue-read-refused" {
        let (key, value) = issue_and_number(fake, name, arg)?;
        fake.refuse_next_on(Call::ReadIssue, key, status_code(name, value)?);
        return Ok(());
    }
    if name == "open-page-waits" {
        return page_waits(fake, name, arg);
    }
    if name == "projects-delay" {
        let millis =
            u64::try_from(number(name, arg)?).map_err(|_| format!("{name}: bad millis"))?;
        fake.delay_on(Call::Projects, None, Duration::from_millis(millis));
        return Ok(());
    }
    if matches!(
        name,
        "issue-read-delay" | "offers-delay" | "issue-edit-delay"
    ) {
        let (key, millis) = issue_and_number(fake, name, arg)?;
        let call = match name {
            "issue-read-delay" => Call::ReadIssue,
            "issue-edit-delay" => Call::EditIssue,
            _ => Call::Transitions,
        };
        fake.delay_on(call, Some(key), Duration::from_millis(millis));
        return Ok(());
    }
    let call = if name == "myself-refused" {
        Call::Myself
    } else {
        Call::Projects
    };
    let value = u64::try_from(number(name, arg)?).unwrap_or(u64::MAX);
    fake.refuse_next(call, status_code(name, value)?);
    Ok(())
}

fn page_waits(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let shape = || format!("{name} needs <project>:<page>:<seconds, text or ->:<times>");
    let mut parts = required(name, arg)?.splitn(4, ':');
    let (Some(key), Some(page), Some(wait), Some(times)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(shape());
    };
    let key = project(fake, name, Some(key))?.to_owned();
    fake.list_fault(ListFault::PageWaits {
        group: FakeGroup::Open,
        project: key,
        page: page.parse().map_err(|_| shape())?,
        wait: Some(wait).filter(|text| *text != "-").map(str::to_owned),
        times: times.parse().map_err(|_| shape())?,
    });
    Ok(())
}
