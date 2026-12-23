use std::time::{SystemTime, UNIX_EPOCH};

use super::{in_sprint, issue, issue_and_number, project, required, set_boards, status_code};
use crate::local_jira::{Call, FakeJira};
use crate::time::parse_jira_day;
use crate::world::{FAKE_EPOCH, SprintDef};

pub(super) const SETTINGS: [&str; 7] = [
    "sprint",
    "in-sprint",
    "no-board",
    "sprints-refused",
    "configuration-refused",
    "updated-ago",
    "assigned",
];

pub(super) fn apply(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    match name {
        "sprint" => stated_sprint(fake, name, arg),
        "in-sprint" => {
            let (key, id) = issue_and_number(fake, name, arg)?;
            let id = known_sprint(fake, name, id)?;
            in_sprint(fake, key, id);
            Ok(())
        }
        "no-board" => {
            set_boards(fake, project(fake, name, arg)?, Vec::new());
            Ok(())
        }
        "updated-ago" => {
            let text = required(name, arg)?;
            let (key, ago) = text
                .split_once(':')
                .ok_or_else(|| format!("{name} needs <issue>:<seconds>"))?;
            let key = issue(fake, name, Some(key))?;
            let ago: i64 = ago
                .parse()
                .map_err(|_| format!("{name}: bad seconds {ago}"))?;
            updated_ago(fake, key, ago)
        }
        "assigned" => {
            let text = required(name, arg)?;
            let (key, person) = text
                .split_once(':')
                .ok_or_else(|| format!("{name} needs <issue>:<person>"))?;
            assigned(fake, name, issue(fake, name, Some(key))?, person)
        }
        _ => refused_read(fake, name, arg),
    }
}

fn refused_read(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let (board, status) = required(name, arg)?
        .rsplit_once(':')
        .ok_or_else(|| format!("{name} needs <board>:<status>"))?;
    let status = status
        .parse()
        .map_err(|_| format!("{name}: bad status {status}"))?;
    let status = status_code(name, status)?;
    let id = fake
        .with_world(|world| world.board_id_named(board))
        .ok_or_else(|| format!("no board is named {board}"))?
        .to_string();
    let call = if name == "sprints-refused" {
        Call::Sprints
    } else {
        Call::BoardConfiguration
    };
    fake.refuse_next_on(call, &id, status);
    Ok(())
}

fn known_sprint(fake: &FakeJira, name: &str, id: u64) -> Result<u32, String> {
    u32::try_from(id)
        .ok()
        .filter(|id| fake.with_world(|world| world.sprints.iter().any(|held| held.id == *id)))
        .ok_or_else(|| format!("scenario {name}: no sprint {id} in the world"))
}

fn stated_sprint(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let parts: Vec<&str> = text.split(':').collect();
    let [id, title, state, start, end, goal] = parts.as_slice() else {
        return Err(format!(
            "{name} needs <id>:<name>:<state>:<start>:<end>:<goal>"
        ));
    };
    let id: u32 = id.parse().map_err(|_| format!("{name}: bad id {id}"))?;
    if !["active", "future", "closed"].contains(state) {
        return Err(format!("{name}: bad state {state}"));
    }
    let mut sprint = SprintDef::new(id, title, state);
    sprint.start = instant(name, start)?;
    sprint.end = instant(name, end)?;
    sprint.goal = (*goal != "-").then(|| (*goal).to_owned());
    fake.with_world(|world| world.state_sprint(sprint));
    Ok(())
}

fn instant(name: &str, day: &str) -> Result<Option<String>, String> {
    if day == "-" {
        return Ok(None);
    }
    parse_jira_day(day).ok_or_else(|| format!("{name}: bad day {day}"))?;
    Ok(Some(format!("{day}T00:30:00.000Z")))
}

fn updated_ago(fake: &FakeJira, key: &str, ago: i64) -> Result<(), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?;
    let now = i64::try_from(now.as_secs()).map_err(|error| error.to_string())?;
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.updated = now - FAKE_EPOCH - ago;
        }
    });
    Ok(())
}

fn assigned(fake: &FakeJira, name: &str, key: &str, person: &str) -> Result<(), String> {
    fake.with_world(|world| {
        let id = world
            .people
            .iter()
            .find(|(_, held)| held.display_name == person)
            .map(|(id, _)| id.clone())
            .ok_or_else(|| format!("scenario {name}: no person {person} in the world"))?;
        if let Some(issue) = world.issue_mut(key) {
            issue.assignee = Some(id);
        }
        Ok(())
    })
}
