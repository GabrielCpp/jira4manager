use serde_json::{Value, json};

use crate::local_jira::{
    BacklogFault, BoardDef, Call, FakeGroup, FakeJira, ListFault, PageAnswer, ScreenKind,
    descriptions,
};
use crate::time::civil_from_days;
use crate::world::{
    BLANK_NAMED_ID, FAKE_EPOCH, FakeSection, FilterFault, LEADING, MANAGER_ID, MANAGER_NAME, Offer,
    PickerRead, Profile, ProjectDef, RILEY_ID, SAM_ID, TextAnswer, World, field_id,
    generated_project, plain_document,
};

mod refusals;
mod sprints;

const NAMES: &str = "open-issues=<count>, projects=<count>, browses-nothing, \
project-without-open-issues[=<project>], subtask=<project>, epic=<project>, \
done-issue=<project>, unlisted-status=<project>, sprint-unmapped, wont-do=<project>, \
priorityless-issue=<project>, rich-description=<issue>, no-description=<issue>, description-<case>=<issue>, \
duplicate-transitions=<issue>, no-transitions=<issue>, transition-screen[=<status>], \
value-mix=<project>, create-people, epic-create, child-create, epic-edit, attach, \
loose-tasks=<project>:<count>, board-rank, board-cap, multi-mix, multi-no-sprint, \
board-unreadable=<board>, board-list-fails=<project>, \
backlog-400=<board>, backlog-fail=<board>, board-filter, kanban-filter, filter-cap, alpha-to-zulu, \
omega, closed-route=<project>:<from>:<to>, required-pair-screen=<project>, blocked-column=<project>, \
move-limited=<destination>, move-fail=<destination>, \
comments=<issue>:<count>, comment-mix=<issue>, comments-refused=<issue>:<status>, comments-delay=<issue>:<millis>, lookup-delay=<issue>:<millis>, \
card-move-delay=<issue>:<millis>, card-read-delay=<issue>:<millis>, \
card-offer-delay=<issue>:<millis>, sprint-move-delay=<issue>:<millis>, \
issue-field=<issue>:<field>[!], many-labels=<count>:<page>, \
card-move-refused=<issue>:<status>, card-offer-refused=<issue>:<status>, \
issue-edit-refused=<issue>:<status>, sprint-move-refused=<issue>:<status>, create-answer-lost, \
large-project=<project>[:<open>[:<total>[:<progress>[:<recent>]]]], large-picks=<project>, whole-project=<project>, \
<group>-page-fail=<project>:<page>, <group>-limited=<project>:<seconds>, <group>-delay=<project>:<millis>, \
<group>-first-delay=<project>:<millis>, <group>-page-<signed-out|limited|empty|unreadable>=<project>:<page>, \
where <group> is open, done, open-epics, done-epics or children, \
large-epics=<project>:<open>:<done>, \
large-section=<project>:<section>:<count>, section-page-fail=<project>:<section>:<page>, \
large-candidates=<project>:<epic summary>:<count>, candidates-page-fail=<project>:<page>, \
section-matches=<project>:<section>:<word>:<count>, section-type=<project>:<section>:<type>:<count>, \
section-filter-refused=<project>:<section>:<word>:<message>, section-filter-limited=<project>:<section>:<word>, \
filter-read-fails=<board>, \
sprint=<id>:<name>:<active|future|closed>:<start day or ->:<end day or ->:<goal or ->, in-sprint=<issue>:<sprint id>, \
no-board=<project>, sprints-refused=<board>:<status>, configuration-refused=<board>:<status>, \
myself-refused=<status>, projects-refused=<status>, issue-read-refused=<issue>:<status>, projects-delay=<millis>, issue-read-delay=<issue>:<millis>, offers-delay=<issue>:<millis>, issue-edit-delay=<issue>:<millis>, \
open-page-waits=<project>:<page>:<seconds, text or ->:<times>, open-page-ends=<project>:<page>:<token or no-token>, edit-keeps-date=<issue>, \
updated-ago=<issue>:<seconds>, assigned=<issue>:<person>, \
large-epic=<project>:<summary>:<children>:<done in the first 1000>:<done in all>, \
phantom-type=<project>:<type>, filter-failed=<project>:<type>, filter-limited=<project>:<type>, \
empty-type=<project>:<type>, needs-description=<project>:<type>, no-epic-type=<project>, no-standard-type=<project>, assignable-people=<project>:<others>:<page>, \
phantom-person=<project>:<name>, people-page-fail=<project>:<page>, \
picker-values=<project>, phantom-epic=<project>:<name>, \
epics-read-fail=<project>:<times>, labels-read-fail=<project>:<times>, \
priorities-read-fail=<project>:<times>, statuses-read-fail=<project>:<times>, \
palette-search-fail=<project>:<word>, person-bugs=<project>:<person>:<count>, \
person-delay=<project>:<person>:<millis>, \
list-filter-refused=<project>:<word>:<message>";

const PRIORITY_CYCLE: [&str; 5] = ["Highest", "High", "Medium", "Low", "Lowest"];

pub fn with_open_issues(fake: &FakeJira, project: &str, count: usize) {
    fake.with_world(|world| {
        world.remove_project_issues(project);
        let initial = world.initial_status(project);
        for at in 1..=count {
            let kind = if at % 2 == 1 { "Task" } else { "Story" };
            let priority = PRIORITY_CYCLE[(at - 1) % PRIORITY_CYCLE.len()];
            world.add_issue(
                project,
                kind,
                &format!("Open issue {at}"),
                initial,
                priority,
            );
        }
    });
}

pub const BOARD_CAP_ISSUES: usize = 1250;

pub const LARGE_OPEN: usize = 5_000;
pub const LARGE_TOTAL: usize = 50_000;
pub const LARGE_MATCH: &str = "Export timeout on the claims report";
pub const LARGE_MATCH_AT: usize = 1_500;
pub const LARGE_RETRY: &str = "Export timeout retry in the gateway";
pub const LARGE_STALL: &str = "Gateway queue stalls";
const LARGE_TYPES: [&str; 3] = ["Bug", "Story", "Task"];

#[must_use]
fn oldest_open_update(world: &World, key: &str, now: i64) -> i64 {
    world
        .issues
        .iter()
        .filter(|issue| issue.project == key && issue.status != "Done")
        .map(|issue| issue.updated)
        .min()
        .unwrap_or(now)
}

pub fn large_todo(open: usize) -> usize {
    (open * 3_980 + 2_500) / 5_000
}

pub const LARGE_RECENT: usize = 2_100;
pub const LARGE_RETRY_AT: usize = 1_010;
pub const LARGE_STALL_AT: usize = 5;
const RECENT_DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LargeShape {
    pub open: usize,
    pub total: usize,
    pub progress: usize,
    pub recent: usize,
}

impl LargeShape {
    #[must_use]
    pub fn new(open: usize, total: usize) -> Self {
        Self {
            open,
            total: total.max(open),
            progress: open - large_todo(open),
            recent: LARGE_RECENT,
        }
    }

    #[must_use]
    pub fn todo(&self) -> usize {
        self.open - self.progress.min(self.open)
    }

    #[must_use]
    pub fn done_recent(&self) -> usize {
        self.recent.min(self.total - self.open)
    }
}

fn large_row(at: usize, shape: &LargeShape) -> (&'static str, &'static str, &'static str, String) {
    let numbered = format!("Large issue {}", at + 1);
    let kind = LARGE_TYPES[at % LARGE_TYPES.len()];
    let todo = shape.todo();
    if at < todo {
        let priority = PRIORITY_CYCLE[at * PRIORITY_CYCLE.len() / todo];
        if at == LARGE_MATCH_AT.min(todo) - 1 {
            return ("To Do", "Bug", priority, LARGE_MATCH.to_owned());
        }
        return ("To Do", kind, priority, numbered);
    }
    if at < shape.open {
        let inside = at - todo;
        let progress = shape.open - todo;
        let priority = PRIORITY_CYCLE[inside * PRIORITY_CYCLE.len() / progress];
        let status = if inside % 4 == 3 {
            "In Review"
        } else {
            "In Progress"
        };
        if inside == LARGE_RETRY_AT.min(progress) - 1 {
            return (status, "Task", priority, LARGE_RETRY.to_owned());
        }
        if inside == LARGE_STALL_AT.min(progress) - 1 {
            return (status, "Task", priority, LARGE_STALL.to_owned());
        }
        return (status, kind, priority, numbered);
    }
    ("Done", kind, "Medium", numbered)
}

pub fn large_project(fake: &FakeJira, key: &str, shape: LargeShape) {
    fake.with_world(|world| {
        if world.project(key).is_none() {
            let ordinal = world
                .projects
                .iter()
                .map(|def| def.ordinal + 1)
                .max()
                .unwrap_or(0)
                .max(3);
            let name = format!("Large project {key}");
            world
                .projects
                .push(ProjectDef::new(key, &name, ordinal, Profile::Case));
        }
        let recent_end = shape.open + shape.done_recent();
        for at in 0..shape.total {
            let (status, kind, priority, summary) = large_row(at, &shape);
            let step = -60 * i64::try_from(at + 1).unwrap_or_default();
            let updated = if at < recent_end {
                step
            } else {
                step - 31 * RECENT_DAY
            };
            world.put_issue(key, kind, &summary, status, priority, updated);
        }
    });
}

const EPIC_ROWS: usize = 1_000;
const ON_HOLD: &str = "On hold";

fn at_seconds(at: usize) -> i64 {
    i64::try_from(at).unwrap_or(i64::MAX)
}

pub fn large_epics(fake: &FakeJira, key: &str, open: usize, done: usize) {
    fake.with_world(|world| {
        let epics = world.epic_keys(key);
        for issue in world.issues.iter_mut().filter(|issue| {
            issue.project == key
                && issue
                    .parent
                    .as_ref()
                    .is_some_and(|parent| epics.contains(parent))
        }) {
            issue.parent = None;
        }
        world
            .issues
            .retain(|issue| !(issue.project == key && issue.issue_type == "Epic"));
        let total = at_seconds(open + done);
        let newest = world
            .issues
            .iter()
            .filter(|issue| issue.project == key)
            .map(|issue| issue.updated)
            .max();
        if newest.is_some_and(|newest| newest > -total - 1) {
            for issue in world.issues.iter_mut().filter(|issue| issue.project == key) {
                issue.updated -= total + 1;
            }
        }
        let initial = world.initial_status(key);
        for at in 1..=open {
            let summary = format!("Open epic {at}");
            world.put_issue(key, "Epic", &summary, initial, "Medium", -at_seconds(at));
        }
        for at in 1..=done {
            let summary = format!("Done epic {at}");
            let updated = -at_seconds(open + at);
            world.put_issue(key, "Epic", &summary, "Done", "Medium", updated);
        }
    });
}

#[must_use]
pub fn key_of(fake: &FakeJira, summary: &str) -> String {
    fake.with_world(|world| {
        world
            .issues
            .iter()
            .find(|issue| issue.summary == summary)
            .map(|issue| issue.key.clone())
    })
    .unwrap_or_else(|| panic!("no issue {summary}"))
}

const AUDIT_TRAIL: &str = "Audit trail";

pub fn large_candidates(fake: &FakeJira, key: &str, epic: &str, count: usize) {
    fake.with_world(|world| {
        world.remove_project_issues(key);
        let initial = world.initial_status(key);
        world.put_issue(key, "Epic", epic, initial, "Medium", -1);
        let audit = world.put_issue(key, "Epic", AUDIT_TRAIL, initial, "Medium", -2);
        for at in 0..count {
            let kind = LARGE_TYPES[at % LARGE_TYPES.len()];
            let text = format!("Candidate {}", at + 1);
            let updated = -60 - at_seconds(at);
            let child = world.put_issue(key, kind, &text, initial, "Medium", updated);
            if (at + 1).is_multiple_of(3)
                && let Some(issue) = world.issue_mut(&child)
            {
                issue.parent = Some(audit.clone());
            }
        }
    });
}

fn candidates_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let shape = format!("scenario {name} needs <project>:<epic summary>:<count>");
    let (head, last) = text.rsplit_once(':').ok_or_else(|| shape.clone())?;
    let (key, epic) = head.split_once(':').ok_or_else(|| shape.clone())?;
    if epic.is_empty() {
        return Err(shape);
    }
    let count = number(name, Some(last))?;
    let key = project(fake, name, Some(key))?;
    large_candidates(fake, key, epic, count);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpicShape {
    pub children: usize,
    pub done_first: usize,
    pub done_all: usize,
}

impl EpicShape {
    fn first(&self) -> usize {
        self.children.min(EPIC_ROWS)
    }

    fn check(&self) -> Result<(), String> {
        let first = self.first();
        let fits = self.done_first <= first
            && self.done_first <= self.done_all
            && self.done_all <= self.children
            && self.children - self.done_all >= first - self.done_first
            && (self.children > EPIC_ROWS || self.done_first == self.done_all);
        if fits {
            Ok(())
        } else {
            Err(format!(
                "no order of {} children holds {} done in its first {first} and {} in all",
                self.children, self.done_first, self.done_all
            ))
        }
    }
}

pub fn large_epic(fake: &FakeJira, key: &str, summary: &str, shape: EpicShape) {
    fake.with_world(|world| {
        let rest = shape.children - (shape.first() - shape.done_first) - shape.done_all;
        if rest > 0 {
            world.add_status(key, ON_HOLD, "new");
        }
        let newest = world
            .issues
            .iter()
            .filter(|issue| issue.project == key)
            .map(|issue| issue.updated)
            .max()
            .unwrap_or(-1);
        let initial = world.initial_status(key);
        let epic = world.put_issue(key, "Epic", summary, initial, "Medium", newest.max(-1) + 1);
        let todo = shape.first() - shape.done_first;
        for at in 0..shape.children {
            let status = if at < todo {
                initial
            } else if at < todo + shape.done_all {
                "Done"
            } else {
                ON_HOLD
            };
            let kind = LARGE_TYPES[at % LARGE_TYPES.len()];
            let text = format!("{summary} child {}", at + 1);
            let updated = -86_400 - at_seconds(at);
            let child = world.put_issue(key, kind, &text, status, "Medium", updated);
            if let Some(issue) = world.issue_mut(&child) {
                issue.parent = Some(epic.clone());
            }
        }
    });
}

fn section_of(
    fake: &FakeJira,
    name: &str,
    arg: Option<&str>,
) -> Result<(String, FakeSection, String, usize), String> {
    let text = required(name, arg)?;
    let shape = format!("scenario {name} needs <project>:<section>:<number>");
    let (head, last) = text.rsplit_once(':').ok_or_else(|| shape.clone())?;
    let (key, section) = head.split_once(':').ok_or(shape)?;
    if section.is_empty() {
        return Err(format!("scenario {name} needs a section"));
    }
    let count = number(name, Some(last))?;
    let key = project(fake, name, Some(key))?.to_owned();
    let found = fake
        .with_world(|world| world.section_named(&key, section))
        .ok_or_else(|| format!("scenario {name}: no section {section} in project {key}"))?;
    Ok((key, found, section.to_owned(), count))
}

pub fn large_section(fake: &FakeJira, key: &str, section: FakeSection, name: &str, count: usize) {
    fake.with_world(|world| world.fill_section(key, section, name, count));
}

fn section_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    if name == "filter-read-fails" {
        return filter_unreadable(fake, required(name, arg)?);
    }
    let (key, section, label, count) = section_of(fake, name, arg)?;
    if name == "large-section" {
        large_section(fake, &key, section, &label, count);
        return Ok(());
    }
    let page = u32::try_from(count).ok().filter(|page| *page > 0);
    let page = page.ok_or_else(|| format!("scenario {name}: page {count} is not a page"))?;
    fake.with_world(|world| world.add_section_fault(section, page));
    Ok(())
}

pub fn filter_unreadable(fake: &FakeJira, board: &str) -> Result<(), String> {
    fake.with_world(|world| {
        let id = world
            .board_id_named(board)
            .ok_or_else(|| format!("no board is named {board}"))?;
        world.make_filter_unreadable(id);
        Ok(())
    })
}

fn one_word(name: &str, text: &str) -> Result<String, String> {
    let mut found = crate::text::words(text);
    match (found.next(), found.next()) {
        (Some(word), None) => Ok(word),
        _ => Err(format!("scenario {name} needs one word, not {text}")),
    }
}

fn palette_search_fail(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let (key, word) = text
        .split_once(':')
        .filter(|(key, word)| !key.is_empty() && !word.is_empty())
        .ok_or_else(|| format!("scenario {name} needs <project>:<word>"))?;
    let key = project(fake, name, Some(key))?.to_owned();
    let word = one_word(name, word)?;
    fake.with_world(|world| world.add_palette_fault(&key, &word));
    Ok(())
}

fn section_filter_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let parts_wanted = match name {
        "section-filter-limited" => 3,
        _ => 4,
    };
    let shape = match name {
        "section-matches" => "<project>:<section>:<word>:<count>",
        "section-type" => "<project>:<section>:<type>:<count>",
        "section-filter-refused" => "<project>:<section>:<word>:<message>",
        _ => "<project>:<section>:<word>",
    };
    let parts: Vec<&str> = text.splitn(parts_wanted, ':').collect();
    if parts.len() != parts_wanted || parts.iter().any(|part| part.is_empty()) {
        return Err(format!("scenario {name} needs {shape}"));
    }
    let key = project(fake, name, Some(parts[0]))?.to_owned();
    let section = if parts[1] == "Candidates" {
        None
    } else {
        Some(
            fake.with_world(|world| world.section_named(&key, parts[1]))
                .ok_or_else(|| {
                    format!("scenario {name}: no section {} in project {key}", parts[1])
                })?,
        )
    };
    let word = || one_word(name, parts[2]);
    let fail = |error: String| format!("scenario {name}: {error}");
    match name {
        "section-matches" => {
            word()?;
            let count = number(name, Some(parts[3]))?;
            fake.with_world(|world| world.word_the_last_issues(&key, section, parts[2], count))
                .map_err(fail)
        }
        "section-type" => {
            let count = number(name, Some(parts[3]))?;
            fake.with_world(|world| world.type_the_last_issues(&key, section, parts[2], count))
                .map_err(fail)
        }
        "section-filter-refused" => {
            let word = word()?;
            let answer = TextAnswer::Refused(parts[3].to_owned());
            fake.with_world(|world| world.add_text_fault(&key, section, &word, answer));
            Ok(())
        }
        _ => {
            let word = word()?;
            fake.with_world(|world| {
                world.add_text_fault(&key, section, &word, TextAnswer::Limited);
            });
            Ok(())
        }
    }
}

fn is_section_setting(name: &str) -> bool {
    matches!(
        name,
        "large-epics"
            | "large-epic"
            | "large-candidates"
            | "large-section"
            | "section-page-fail"
            | "filter-read-fails"
            | "section-matches"
            | "section-type"
            | "section-filter-refused"
            | "section-filter-limited"
    )
}

fn epics_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    if name == "large-candidates" {
        return candidates_setting(fake, name, arg);
    }
    if matches!(
        name,
        "section-matches" | "section-type" | "section-filter-refused" | "section-filter-limited"
    ) {
        return section_filter_setting(fake, name, arg);
    }
    if !name.starts_with("large-epic") {
        return section_setting(fake, name, arg);
    }
    let text = required(name, arg)?;
    let parts: Vec<&str> = text.split(':').collect();
    let wanted = if name == "large-epics" { 3 } else { 5 };
    if parts.len() != wanted {
        let shape = if name == "large-epics" {
            "<project>:<open>:<done>"
        } else {
            "<project>:<summary>:<children>:<done in the first 1000>:<done in all>"
        };
        return Err(format!("scenario {name} needs {shape}"));
    }
    let key = project(fake, name, Some(parts[0]))?;
    let count = |at: usize| number(name, Some(parts[at]));
    if name == "large-epics" {
        large_epics(fake, key, count(1)?, count(2)?);
        return Ok(());
    }
    if parts[1].is_empty() {
        return Err(format!("scenario {name} needs a summary"));
    }
    let shape = EpicShape {
        children: count(2)?,
        done_first: count(3)?,
        done_all: count(4)?,
    };
    shape
        .check()
        .map_err(|why| format!("scenario {name}: {why}"))?;
    large_epic(fake, key, parts[1], shape);
    Ok(())
}

pub fn large_picks(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        let intake = world.put_issue(key, "Epic", "Intake form v3", "To Do", "Medium", -60);
        let audit = world.put_issue(key, "Epic", "Audit trail", "To Do", "Medium", -120);
        let issues = world
            .issues
            .iter_mut()
            .filter(|issue| issue.project == key && issue.issue_type != "Epic");
        for (at, issue) in issues.enumerate() {
            issue.parent = match at % 7 {
                0 => Some(intake.clone()),
                1 => Some(audit.clone()),
                _ => None,
            };
            issue.assignee = match at % 4 {
                0 => Some(MANAGER_ID.to_owned()),
                1 => Some(RILEY_ID.to_owned()),
                _ => None,
            };
            issue.labels = match at % 5 {
                0 => vec!["ui".to_owned()],
                1 => vec!["ui".to_owned(), "urgent".to_owned()],
                2 => vec!["urgent".to_owned()],
                _ => Vec::new(),
            };
        }
    });
}

pub const LARGE_BUG_NUMBER: u32 = 812;
pub const LARGE_FOLLOW_UP_NUMBER: u32 = 2_610;
pub const CAROL_ACCOUNT: &str = "carol-diaz";
pub const CAROL_NAME: &str = "Carol Diaz";
pub const CAROL_OPEN: &str = "Reconcile the claims ledger";
pub const CAROL_DONE: &str = "Close the 2025 claims ledger";
const LARGE_SUMMARY: &str = "Large issue";

pub fn assignable_people(
    fake: &FakeJira,
    key: &str,
    others: usize,
    page: usize,
) -> Result<(), String> {
    fake.with_world(|world| {
        let bug = world
            .issues
            .iter()
            .find(|issue| issue.project == key && issue.summary == LARGE_MATCH)
            .map(|issue| issue.key.clone())
            .ok_or_else(|| format!("scenario assignable-people: give large-project={key} first"))?;
        if others == 0 || page == 0 {
            return Err("scenario assignable-people needs an others and a page above 0".to_owned());
        }
        if !world.people.contains_key(MANAGER_ID) {
            world.add_person(MANAGER_ID, MANAGER_NAME);
        }
        let mut accounts = vec![MANAGER_ID.to_owned()];
        for member in 1..others {
            let account = format!("member-{member:03}");
            world.add_person(&account, &format!("Member {member:03}"));
            accounts.push(account);
        }
        world.add_person(CAROL_ACCOUNT, CAROL_NAME);
        accounts.push(CAROL_ACCOUNT.to_owned());
        world.list_assignable(key, accounts, page);

        for issue in world.issues.iter_mut().filter(|issue| issue.project == key) {
            issue.assignee = None;
            if issue.summary != LARGE_MATCH && !issue.summary.starts_with(LARGE_SUMMARY) {
                issue.summary = format!("{LARGE_SUMMARY} {}", issue.id);
            }
        }
        if let Some(issue) = world.issue_mut(&bug) {
            issue.assignee = Some(MANAGER_ID.to_owned());
        }
        let bug_number = format!("{key}-{LARGE_BUG_NUMBER}");
        world.renumber(&bug, &bug_number);

        let now = world.now();
        let kind = if world
            .issues
            .iter()
            .any(|issue| issue.project == key && issue.issue_type == "Story")
        {
            "Story"
        } else {
            "Task"
        };
        let follow_up = world.put_issue(
            key,
            kind,
            &format!("Follow-up to {bug_number}: raise the export row limit"),
            "To Do",
            "Highest",
            now - 30,
        );
        world.renumber(&follow_up, &format!("{key}-{LARGE_FOLLOW_UP_NUMBER}"));

        let oldest_open = oldest_open_update(world, key, now);
        for (summary, status, priority, updated) in [
            (CAROL_OPEN, "To Do", "Lowest", oldest_open - 60),
            (CAROL_DONE, "Done", "Medium", now - 45),
        ] {
            let carol = world.put_issue(key, "Task", summary, status, priority, updated);
            if let Some(issue) = world.issue_mut(&carol) {
                issue.assignee = Some(CAROL_ACCOUNT.to_owned());
            }
        }
        Ok(())
    })
}

fn account_of(person: &str) -> String {
    person.to_lowercase().replace(' ', "-")
}

pub fn person_bugs(fake: &FakeJira, key: &str, person: &str, count: usize) -> Result<(), String> {
    let account = account_of(person);
    fake.with_world(|world| {
        let free: Vec<usize> = world
            .issues
            .iter()
            .enumerate()
            .filter(|(_, issue)| {
                issue.project == key
                    && issue.issue_type == "Bug"
                    && issue.assignee.is_none()
                    && issue.status != "Done"
            })
            .map(|(at, _)| at)
            .collect();
        if count == 0 || free.len() < count {
            return Err(format!(
                "scenario person-bugs: {key} holds {} open bugs no one has, and {count} are asked",
                free.len()
            ));
        }
        world.add_person(&account, person);
        world.assign_also(key, &account);
        for nth in 0..count {
            let at = free[nth * free.len() / count];
            world.issues[at].assignee = Some(account.clone());
        }
        Ok(())
    })
}

fn list_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let shape = match name {
        "person-bugs" => "<project>:<person>:<count>",
        "person-delay" => "<project>:<person>:<millis>",
        _ => "<project>:<word>:<message>",
    };
    let parts: Vec<&str> = required(name, arg)?.splitn(3, ':').collect();
    let [key, value, last] = parts[..] else {
        return Err(format!("scenario {name} needs {shape}"));
    };
    if value.is_empty() || last.is_empty() {
        return Err(format!("scenario {name} needs {shape}"));
    }
    let key = project(fake, name, Some(key))?;
    if name == "person-bugs" {
        return person_bugs(fake, key, value, number(name, Some(last))?);
    }
    if name == "person-delay" {
        let millis = last
            .parse()
            .map_err(|_| format!("scenario {name} needs {shape}"))?;
        let account = account_of(value);
        return fake.with_world(|world| {
            if !world.people.contains_key(&account) {
                return Err(format!("scenario {name}: no one is named {value}"));
            }
            world.delay_lists_of(&account, millis);
            Ok(())
        });
    }
    let word = one_word(name, value)?;
    fake.with_world(|world| world.refuse_list_once(key, &word, last));
    Ok(())
}

pub const PHANTOM_EPIC_NUMBER: u32 = 9_099;

struct PickerRow {
    number: u32,
    kind: &'static str,
    summary: &'static str,
    status: &'static str,
    parent: Option<u32>,
    priority: &'static str,
    labels: &'static [&'static str],
}

const fn picker_row(
    number: u32,
    kind: &'static str,
    summary: &'static str,
    status: &'static str,
    parent: Option<u32>,
    priority: &'static str,
    labels: &'static [&'static str],
) -> PickerRow {
    PickerRow {
        number,
        kind,
        summary,
        status,
        parent,
        priority,
        labels,
    }
}

const PICKER_ROWS: [PickerRow; 9] = [
    picker_row(
        9_001,
        "Epic",
        "Intake form v3",
        "To Do",
        None,
        "Medium",
        &[],
    ),
    picker_row(
        9_002,
        "Epic",
        "Claims ledger cleanup",
        "To Do",
        None,
        "Medium",
        &[],
    ),
    picker_row(
        9_003,
        "Epic",
        "Billing export",
        "To Do",
        None,
        "Medium",
        &[],
    ),
    picker_row(
        9_004,
        "Epic",
        "Abandoned import",
        "Done",
        None,
        "Medium",
        &[],
    ),
    picker_row(
        9_005,
        "Epic",
        "Archive cleanup",
        "To Do",
        None,
        "Medium",
        &[],
    ),
    picker_row(
        9_011,
        "Task",
        "Revise the intake form fields",
        "To Do",
        Some(9_001),
        "Lowest",
        &["urgent", "customer-facing"],
    ),
    picker_row(
        9_012,
        "Bug",
        "Fix the ledger rounding",
        "Blocked",
        Some(9_002),
        "Lowest",
        &["urgent"],
    ),
    picker_row(
        9_013,
        "Task",
        "Import the 2019 case files",
        "Done",
        Some(9_004),
        "Medium",
        &["legacy"],
    ),
    picker_row(
        9_014,
        "Story",
        "Export invoices as CSV",
        "To Do",
        Some(9_003),
        "Lowest",
        &["customer-facing"],
    ),
];

pub fn picker_values(fake: &FakeJira, key: &str) -> Result<(), String> {
    fake.with_world(|world| {
        if !world
            .issues
            .iter()
            .any(|issue| issue.project == key && issue.summary == LARGE_MATCH)
        {
            return Err(format!(
                "scenario picker-values: give large-project={key} first"
            ));
        }
        let epics = world.epic_keys(key);
        for epic in epics {
            world.forget_issue(&epic);
        }
        for issue in &mut world.issues {
            issue.labels.clear();
            if issue.project == key {
                issue.parent = None;
            }
        }
        world.add_status(key, "Blocked", "indeterminate");
        world.add_status(key, "Won't do", "done");
        world.offer_every_priority();

        let now = world.now();
        let oldest_open = oldest_open_update(world, key, now);
        for (at, row) in PICKER_ROWS.iter().enumerate() {
            let step = i64::try_from(at + 1).unwrap_or_default();
            let updated = if row.status == "Done" && row.kind != "Epic" {
                now - 50
            } else {
                oldest_open - 60 * step
            };
            let made = world.put_issue(
                key,
                row.kind,
                row.summary,
                row.status,
                row.priority,
                updated,
            );
            let wanted = format!("{key}-{}", row.number);
            world.renumber(&made, &wanted);
            let parent = row.parent.map(|number| format!("{key}-{number}"));
            if let Some(issue) = world.issue_mut(&wanted) {
                issue.parent = parent;
                issue.labels = row.labels.iter().map(|label| (*label).to_owned()).collect();
            }
        }
        Ok(())
    })
}

pub fn phantom_epic(fake: &FakeJira, key: &str, name: &str) {
    fake.with_world(|world| world.add_phantom_epic(key, name, PHANTOM_EPIC_NUMBER));
}

pub fn picker_read_fails(fake: &FakeJira, read: PickerRead, key: &str, times: usize) {
    fake.with_world(|world| world.add_read_fault(read, key, times));
}

fn picker_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let (key, rest) = match text.split_once(':') {
        Some((key, rest)) => (key, Some(rest)),
        None => (text, None),
    };
    let key = project(fake, name, Some(key))?;
    let wanted = || rest.ok_or_else(|| format!("scenario {name} needs <project>:<value>"));
    match name {
        "picker-values" => picker_values(fake, key),
        "phantom-epic" => {
            phantom_epic(fake, key, wanted()?);
            Ok(())
        }
        _ => {
            let read = match name {
                "epics-read-fail" => PickerRead::Epics,
                "labels-read-fail" => PickerRead::Labels,
                "priorities-read-fail" => PickerRead::Priorities,
                _ => PickerRead::Statuses,
            };
            picker_read_fails(fake, read, key, number(name, Some(wanted()?))?);
            Ok(())
        }
    }
}

pub fn phantom_person(fake: &FakeJira, key: &str, name: &str) {
    fake.with_world(|world| world.add_phantom_person(key, name));
}

pub fn people_page_fails(fake: &FakeJira, key: &str, page: u32) {
    fake.with_world(|world| world.add_people_fault(key, page));
}

fn people_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let mut parts = text.split(':');
    let key = parts.next().filter(|key| !key.is_empty());
    let key = key.ok_or_else(|| format!("{name} needs <project>:<value>"))?;
    let key = project(fake, name, Some(key))?;
    let mut next = || {
        parts
            .next()
            .ok_or_else(|| format!("{name} needs more after {key}"))
    };
    match name {
        "assignable-people" => {
            let others = number(name, Some(next()?))?;
            let page = number(name, Some(next()?))?;
            assignable_people(fake, key, others, page)
        }
        "phantom-person" => {
            phantom_person(fake, key, next()?);
            Ok(())
        }
        _ => {
            let page = number(name, Some(next()?))?;
            let page = u32::try_from(page).map_err(|_| format!("{name}: bad page {page}"))?;
            people_page_fails(fake, key, page);
            Ok(())
        }
    }
}

const WHOLE_OPEN: usize = 300;
const WHOLE_TOTAL: usize = 330;
const WHOLE_PROGRESS: usize = 40;

pub fn whole_project(fake: &FakeJira, key: &str) {
    let mut shape = LargeShape::new(WHOLE_OPEN, WHOLE_TOTAL);
    shape.progress = WHOLE_PROGRESS;
    large_project(fake, key, shape);
    large_picks(fake, key);
    fake.with_world(|world| {
        let mut wanted = [3_usize, 9, 4];
        for issue in world.issues.iter_mut().filter(|issue| issue.project == key) {
            let slot = match (issue.status.as_str(), issue.issue_type.as_str()) {
                ("In Progress" | "In Review", "Task") => 0,
                ("To Do", "Task") => 1,
                ("To Do", "Story") => 2,
                _ => continue,
            };
            if wanted[slot] > 0 {
                wanted[slot] -= 1;
                issue.assignee = Some(SAM_ID.to_owned());
            }
        }
    });
}

const LARGE_SHAPE: &str = "<project>[:<open>[:<total>[:<progress>[:<recent>]]]]";

fn large_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let mut parts = text.split(':');
    let key = parts.next().filter(|key| !key.is_empty());
    let key = key.ok_or_else(|| format!("{name} needs {LARGE_SHAPE}"))?;
    let mut next = |fallback: usize| parts.next().map_or(Ok(fallback), |n| number(name, Some(n)));
    let open = next(LARGE_OPEN)?;
    let total = next(LARGE_TOTAL)?;
    let mut shape = LargeShape::new(open, total);
    shape.progress = next(shape.progress)?.min(open);
    shape.recent = next(shape.recent)?;
    if parts.next().is_some() {
        return Err(format!("{name} needs {LARGE_SHAPE}"));
    }
    large_project(fake, key, shape);
    Ok(())
}

const PAGE_ANSWERS: [(&str, PageAnswer); 5] = [
    ("page-fail", PageAnswer::Failed),
    ("page-signed-out", PageAnswer::SignedOut),
    ("page-limited", PageAnswer::Limited),
    ("page-empty", PageAnswer::Empty),
    ("page-unreadable", PageAnswer::Unreadable),
];

fn group_parts(name: &str) -> Option<(FakeGroup, &'static str)> {
    PAGE_ANSWERS
        .iter()
        .map(|(kind, _)| *kind)
        .chain(["limited", "first-delay", "delay"])
        .find_map(|kind| {
            let head = name.strip_suffix(kind)?.strip_suffix('-')?;
            let group = match head {
                "open" => FakeGroup::Open,
                "done" => FakeGroup::Done,
                "open-epics" => FakeGroup::OpenEpics,
                "done-epics" => FakeGroup::DoneEpics,
                "children" => FakeGroup::Children,
                "candidates" if kind == "page-fail" => FakeGroup::Candidates,
                _ => return None,
            };
            Some((group, kind))
        })
}

fn is_group_setting(name: &str) -> bool {
    group_parts(name).is_some()
}

fn group_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let (group, kind) = group_parts(name).ok_or_else(|| format!("unknown scenario {name}"))?;
    let text = required(name, arg)?;
    let (key, value) = text
        .split_once(':')
        .map_or((text, None), |(key, value)| (key, Some(value)));
    let project = key.to_owned();
    let page_answer = PAGE_ANSWERS
        .iter()
        .find(|(held, _)| *held == kind)
        .map(|(_, answer)| *answer);
    let what = match kind {
        _ if page_answer.is_some() => "page",
        "delay" | "first-delay" => "millis",
        _ => "seconds",
    };
    if key.is_empty() || value.is_none() {
        return Err(format!("{name} needs <project>:<{what}>"));
    }
    let amount = value
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|_| format!("scenario {name}={text} needs a number after the colon"))
        })
        .transpose()?
        .unwrap_or(0);
    known(
        name,
        "project",
        key,
        fake.with_world(|world| world.project(key).is_some()),
    )?;
    if page_answer.is_some() && amount == 0 {
        return Err(format!("scenario {name}: page 0 is not a page"));
    }
    let fault = match (page_answer, kind) {
        (Some(answer), _) => ListFault::PageAnswers {
            group,
            project,
            page: u32::try_from(amount).map_err(|_| format!("{name}: bad page {amount}"))?,
            answer,
        },
        (None, "first-delay") => ListFault::FirstDelayed {
            group,
            project,
            millis: amount,
            spent: false,
        },
        (None, "delay") => ListFault::Delayed {
            group,
            project,
            millis: amount,
        },
        _ => ListFault::Limited {
            group,
            project,
            seconds: amount,
            times: None,
        },
    };
    fake.list_fault(fault);
    Ok(())
}

fn type_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let (key, type_name) = text
        .split_once(':')
        .filter(|(key, type_name)| !key.is_empty() && !type_name.is_empty())
        .ok_or_else(|| format!("{name} needs <project>:<type name>"))?;
    let key = project(fake, name, Some(key))?;
    fake.with_world(|world| {
        let held = world.type_id_of(key, type_name);
        if name == "phantom-type" {
            if held.is_some() {
                return Err(format!(
                    "scenario {name}: {key} already has a type {type_name}"
                ));
            }
            world.add_phantom_type(key, type_name);
            return Ok(());
        }
        let type_id =
            held.ok_or_else(|| format!("scenario {name}: no type {type_name} in project {key}"))?;
        let project = key.to_owned();
        match name {
            "filter-failed" => world.add_filter_fault(FilterFault::Failed { project, type_id }),
            "filter-limited" => world.add_filter_fault(FilterFault::Limited { project, type_id }),
            "needs-description" => world.require_on_edit(key, type_name, "description"),
            _ => world.remove_type(key, type_name),
        }
        Ok(())
    })
}

fn issue_field(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let text = required(name, arg)?;
    let (key, field) = text
        .split_once(':')
        .ok_or_else(|| format!("{name} needs <issue>:<field>[!]"))?;
    let (field, needed) = match field.strip_suffix('!') {
        Some(field) => (field, true),
        None => (field, false),
    };
    if fake.with_world(|world| world.put_on_screen(key, field, needed)) {
        Ok(())
    } else {
        Err(format!("scenario {name}: no field {field} for issue {key}"))
    }
}

fn many_labels(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let (count, page) = required(name, arg)?
        .split_once(':')
        .ok_or_else(|| format!("{name} needs <count>:<page>"))?;
    let (count, page) = (number(name, Some(count))?, number(name, Some(page))?);
    if page == 0 {
        return Err(format!("{name}: a page holds at least one label"));
    }
    fake.with_world(|world| world.hold_many_labels(count, page));
    Ok(())
}

pub fn board_rank(fake: &FakeJira) {
    fake.with_world(|world| {
        if let Some(first) = world.issue_mut("CASE1-1") {
            "To Do".clone_into(&mut first.status);
            first.priority = Some("Low".to_owned());
        }
        world.add_issue(
            "CASE1",
            "Story",
            "Show the case timeline to the client",
            "To Do",
            "Highest",
        );
        world.add_issue(
            "CASE1",
            "Bug",
            "Fix the upload on a slow link",
            "To Do",
            "Medium",
        );
    });
}

pub fn board_cap(fake: &FakeJira) {
    ops_tasks(fake, BOARD_CAP_ISSUES);
}

pub const CASE_BOARD_SCRUM_COLUMNS: [(&str, &[&str]); 4] = [
    ("To Do", &["To Do"]),
    ("In Progress", &["In Progress"]),
    ("In Review", &["In Review"]),
    ("Done", &["Done"]),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SprintMix {
    pub epic: String,
    pub keys: Vec<String>,
}

#[must_use]
pub fn fake_year() -> i64 {
    civil_from_days(FAKE_EPOCH.div_euclid(86_400)).0
}

#[must_use]
pub fn utc_noon(year: i64, month: i64, day: i64) -> String {
    format!("{year:04}-{month:02}-{day:02}T12:00:00.000Z")
}

pub fn in_sprint(fake: &FakeJira, key: &str, sprint: u32) {
    let payload = json!({ "issues": [key] });
    fake.with_world(|world| drop(world.move_to_sprint(&sprint.to_string(), &payload)));
}

pub fn set_sprint(fake: &FakeJira, id: u32, state: &str, end: Option<&str>) {
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(id) {
            state.clone_into(&mut sprint.state);
            sprint.end = end.map(str::to_owned);
        }
    });
}

pub fn sprint_mix(fake: &FakeJira, end: Option<&str>) -> SprintMix {
    set_sprint(fake, 14, "active", end);
    let epic = add_issue(fake, "CASE", "Epic", "Intake v2", "To Do");
    let rows = [
        (
            "Story",
            "Reassign a case from the review queue",
            "To Do",
            "Low",
        ),
        (
            "Bug",
            "Double-clicking Submit creates two cases",
            "To Do",
            "Highest",
        ),
        ("Task", "Write the rollout checklist", "To Do", "Medium"),
        (
            "Story",
            "Record who changed a case status and when",
            "In Progress",
            "Medium",
        ),
        ("Task", "Upgrade the PDF renderer", "Done", "Medium"),
        (
            "Story",
            "Show the case timeline to the client",
            "To Do",
            "Medium",
        ),
        (
            "Task",
            "Retention policy for audit records",
            "To Do",
            "Medium",
        ),
    ];
    let keys = fake.with_world(|world| {
        let keys: Vec<String> = rows
            .iter()
            .map(|(kind, summary, status, priority)| {
                world.add_issue("CASE", kind, summary, status, priority)
            })
            .collect();
        if let Some(first) = world.issue_mut(&keys[0]) {
            first.parent = Some(epic.clone());
            first.labels = vec!["intake".to_owned(), "audit".to_owned()];
            first.assignee = Some(MANAGER_ID.to_owned());
        }
        keys
    });
    for key in &keys[..5] {
        in_sprint(fake, key, 14);
    }
    in_sprint(fake, &keys[5], 15);
    SprintMix { epic, keys }
}

pub fn team_managed_sprint(fake: &FakeJira) -> SprintMix {
    let mix = sprint_mix(fake, Some(&utc_noon(fake_year(), 11, 28)));
    set_boards(
        fake,
        "CASE",
        vec![BoardDef::new(
            1,
            "CASE board",
            "simple",
            &CASE_BOARD_SCRUM_COLUMNS,
        )],
    );
    let stray = add_issue(fake, "CASE1", "Task", "Another project's task", "To Do");
    in_sprint(fake, &stray, 14);
    mix
}

#[must_use]
pub fn sprint_mix_world() -> (FakeJira, SprintMix) {
    let fake = FakeJira::mockup_world();
    let mix = sprint_mix(&fake, Some(&utc_noon(fake_year(), 11, 28)));
    (fake, mix)
}

pub fn close_first_sprint(fake: &FakeJira) {
    set_sprint(fake, 14, "closed", Some(&utc_noon(fake_year(), 11, 28)));
}

pub fn start_second_sprint(fake: &FakeJira) -> String {
    close_first_sprint(fake);
    set_sprint(fake, 15, "active", Some(&utc_noon(fake_year(), 12, 12)));
    let key = add_issue(fake, "CASE", "Task", "Next sprint", "In Progress");
    in_sprint(fake, &key, 15);
    key
}

pub fn sprint_unmapped(fake: &FakeJira) -> String {
    fake.with_world(|world| world.add_status("CASE", "Blocked", "indeterminate"));
    set_boards(
        fake,
        "CASE",
        vec![BoardDef::new(
            1,
            "CASE board",
            "scrum",
            &CASE_BOARD_SCRUM_COLUMNS,
        )],
    );
    let key = add_issue(fake, "CASE", "Task", "Waiting on the vendor", "Blocked");
    in_sprint(fake, &key, 14);
    key
}

pub fn sprint_cap(fake: &FakeJira, count: usize) -> Vec<String> {
    section_cap(fake, count, Some(14))
}

pub fn section_cap(fake: &FakeJira, count: usize, sprint: Option<u32>) -> Vec<String> {
    (1..=count)
        .map(|at| {
            let key = add_issue(fake, "CASE", "Task", &format!("Sprint task {at}"), "To Do");
            if let Some(sprint) = sprint {
                in_sprint(fake, &key, sprint);
            }
            key
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklogMix {
    pub epic: String,
    pub keys: Vec<String>,
    pub working: String,
    pub subtask: String,
    pub retired: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BacklogDates {
    StartOnly,
    Years,
    Neither,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BacklogShape {
    NoActive,
    NoFuture,
    Neither,
}

pub fn date_sprint(fake: &FakeJira, id: u32, start: Option<String>, end: Option<String>) {
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(id) {
            sprint.start = start;
            sprint.end = end;
        }
    });
}

pub fn sprint_state(fake: &FakeJira, id: u32, state: &str) {
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(id) {
            state.clone_into(&mut sprint.state);
        }
    });
}

pub fn goal_sprint(fake: &FakeJira, id: u32, goal: Option<&str>) {
    fake.with_world(|world| {
        if let Some(sprint) = world.sprint_mut(id) {
            sprint.goal = goal.map(str::to_owned);
        }
    });
}

pub fn label_issue(fake: &FakeJira, key: &str, labels: &[&str]) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.labels = labels.iter().map(|label| (*label).to_owned()).collect();
        }
    });
}

fn unplan(fake: &FakeJira, keys: &[String]) {
    let payload = json!({ "issues": keys });
    fake.with_world(|world| drop(world.move_to_backlog(&payload)));
}

#[must_use]
pub fn backlog_mix(fake: &FakeJira) -> BacklogMix {
    fake.with_world(|world| world.remove_project_issues("CASE"));
    let year = fake_year();
    let mix = sprint_mix(fake, None);
    date_sprint(
        fake,
        14,
        Some(utc_noon(year, 11, 14)),
        Some(utc_noon(year, 11, 28)),
    );
    date_sprint(
        fake,
        15,
        Some(utc_noon(year, 11, 30)),
        Some(utc_noon(year, 12, 12)),
    );
    let working = add_issue(
        fake,
        "CASE",
        "Bug",
        "The queue count lags a refresh",
        "In Progress",
    );
    in_sprint(fake, &working, 15);
    let subtask = add_issue(
        fake,
        "CASE",
        "Sub-task",
        "Draft the claimant query",
        "To Do",
    );
    let retired = add_issue(fake, "CASE", "Task", "Retire the fax intake", "Done");
    fake.with_world(|world| {
        let now = world.now();
        if let Some(issue) = world.issue_mut(&subtask) {
            issue.parent = Some(mix.keys[2].clone());
        }
        let seeded = [(&mix.keys[0], -3 * 86_400), (&mix.keys[1], now - 30)];
        for (key, updated) in seeded {
            if let Some(issue) = world.issue_mut(key) {
                issue.updated = updated;
            }
        }
    });
    BacklogMix {
        epic: mix.epic,
        keys: mix.keys,
        working,
        subtask,
        retired,
    }
}

pub fn backlog_dates(fake: &FakeJira, dates: BacklogDates) {
    let year = fake_year();
    match dates {
        BacklogDates::StartOnly => {
            date_sprint(fake, 14, Some(utc_noon(year, 11, 14)), None);
            date_sprint(fake, 15, None, Some(utc_noon(year, 12, 12)));
        }
        BacklogDates::Years => {
            date_sprint(
                fake,
                15,
                Some(utc_noon(year, 12, 28)),
                Some(utc_noon(year + 1, 1, 8)),
            );
            date_sprint(
                fake,
                16,
                Some(utc_noon(year + 1, 1, 11)),
                Some(utc_noon(year + 1, 1, 22)),
            );
        }
        BacklogDates::Neither => date_sprint(fake, 14, None, None),
    }
}

pub fn empty_backlog(fake: &FakeJira, mix: &BacklogMix) {
    in_sprint(fake, &mix.keys[6], 15);
    fake.with_world(|world| world.rank_before(&mix.keys[6], &mix.subtask));
}

pub fn backlog_shape(fake: &FakeJira, mix: &BacklogMix, shape: BacklogShape) {
    let mut future = vec![mix.keys[5].clone(), mix.working.clone()];
    let (unplanned, closed) = match shape {
        BacklogShape::NoActive => (mix.keys[..5].to_vec(), vec![14]),
        BacklogShape::NoFuture => (future, vec![15, 16]),
        BacklogShape::Neither => {
            future.extend(mix.keys[..5].iter().cloned());
            (future, vec![14, 15, 16])
        }
    };
    unplan(fake, &unplanned);
    for sprint in closed {
        sprint_state(fake, sprint, "closed");
    }
}

pub fn two_active(fake: &FakeJira) {
    sprint_state(fake, 16, "active");
}

pub fn swap_sprints(fake: &FakeJira, mix: &BacklogMix) {
    backlog_shape(fake, mix, BacklogShape::NoActive);
    sprint_state(fake, 15, "active");
}

pub fn done_future(fake: &FakeJira, mix: &BacklogMix) {
    set_status(fake, &mix.working, "Done");
}

pub fn single_active(fake: &FakeJira, mix: &BacklogMix) {
    unplan(
        fake,
        &[
            mix.keys[0].clone(),
            mix.keys[1].clone(),
            mix.keys[2].clone(),
            mix.keys[4].clone(),
        ],
    );
}

const BUG_RUN: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterMix {
    pub backlog: BacklogMix,
    pub audit: String,
}

#[must_use]
pub fn filter_mix(fake: &FakeJira) -> FilterMix {
    let backlog = backlog_mix(fake);
    let audit = add_issue(fake, "CASE", "Epic", "Audit v2", "To Do");
    label_issue(fake, &backlog.working, &["urgent"]);
    FilterMix { backlog, audit }
}

#[must_use]
pub fn filter_world() -> (FakeJira, FilterMix) {
    let fake = FakeJira::mockup_world();
    let mix = filter_mix(&fake);
    (fake, mix)
}

#[must_use]
pub fn kanban_filter_world() -> (FakeJira, KanbanFilterMix) {
    let fake = FakeJira::mockup_world();
    let mix = kanban_filter_mix(&fake);
    (fake, mix)
}

fn retype(world: &mut World, key: &str, type_name: &str) {
    if let Some(issue) = world.issue_mut(key) {
        type_name.clone_into(&mut issue.issue_type);
    }
}

pub fn bug_run(fake: &FakeJira, keys: &[String]) {
    fake.with_world(|world| {
        for key in keys.iter().take(BUG_RUN) {
            retype(world, key, "Bug");
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanFilterMix {
    pub board: [String; 4],
    pub backlog: [String; 3],
}

#[must_use]
pub fn kanban_filter_mix(fake: &FakeJira) -> KanbanFilterMix {
    board_rank(fake);
    let rank = kanban_rank(fake);
    let board = [
        "CASE1-1".to_owned(),
        "CASE1-2".to_owned(),
        "CASE1-3".to_owned(),
        rank.started.clone(),
    ];
    let backlog = [rank.low, rank.highest, rank.medium];
    let bugs = [&board[1], &backlog[1]];
    fake.with_world(|world| {
        for key in board.iter().chain(&backlog) {
            let kind = if bugs.contains(&key) { "Bug" } else { "Task" };
            retype(world, key, kind);
        }
    });
    for key in [&board[2], &backlog[2]] {
        label_issue(fake, key, &["intake"]);
    }
    KanbanFilterMix { board, backlog }
}

pub fn filter_cap(fake: &FakeJira) {
    let sprint = cap_issues(fake, BOARD_CAP_ISSUES, Some(14));
    bug_run(fake, &sprint);
    kanban_cap(fake);
    let waiting = fake.with_world(|world| waiting_keys(world));
    bug_run(fake, &waiting);
}

#[must_use]
pub fn backlog_cap(fake: &FakeJira, count: usize) -> Vec<String> {
    let _ = backlog_mix(fake);
    fake.with_world(|world| world.remove_project_issues("CASE"));
    cap_issues(fake, count, Some(15))
}

#[must_use]
pub fn unplanned_cap(fake: &FakeJira, count: usize) -> Vec<String> {
    let _ = backlog_mix(fake);
    fake.with_world(|world| world.remove_project_issues("CASE"));
    cap_issues(fake, count, None)
}

#[must_use]
pub fn capped_destination(fake: &FakeJira, count: usize) -> (String, Vec<String>) {
    let mix = backlog_mix(fake);
    let moved = mix.keys[6].clone();
    fake.with_world(|world| {
        let others = mix
            .keys
            .iter()
            .chain([&mix.working, &mix.subtask, &mix.retired]);
        for key in others.filter(|key| **key != moved) {
            world.forget_issue(key);
        }
    });
    let capped = cap_issues(fake, count, Some(15));
    fake.with_world(|world| world.rank_before(&moved, ""));
    (moved, capped)
}

#[must_use]
pub fn cap_issues(fake: &FakeJira, count: usize, sprint: Option<u32>) -> Vec<String> {
    fake.with_world(|world| world.number_after("CASE", 1000));
    section_cap(fake, count, sprint)
}

pub fn ops_tasks(fake: &FakeJira, total: usize) {
    for at in 2..=total {
        add_issue(
            fake,
            "OPS",
            "Task",
            &format!("Operations task {at}"),
            "To Do",
        );
    }
}

pub fn add_issue(
    fake: &FakeJira,
    project: &str,
    kind: &str,
    summary: &str,
    status: &str,
) -> String {
    fake.with_world(|world| world.add_issue(project, kind, summary, status, "Medium"))
}

pub fn set_status(fake: &FakeJira, key: &str, status: &str) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            status.clone_into(&mut issue.status);
        }
    });
}

pub fn set_boards(fake: &FakeJira, project: &str, boards: Vec<BoardDef>) {
    fake.with_world(|world| world.set_boards(project, boards));
}

pub fn closed_route(fake: &FakeJira, project: &str, from: &str, to: &str) {
    fake.with_world(|world| world.close_route(project, from, to));
}

pub fn required_pair_screen(fake: &FakeJira, project: &str) {
    fake.with_world(|world| world.screen_into_done(project, ScreenKind::RequiredPair));
}

pub fn blocked_column(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        let board = world.project(project).and_then(BoardDef::derived);
        world.add_status(project, "Blocked", "indeterminate");
        world.make_unreachable(project, "Blocked");
        let Some(mut board) = board else {
            return;
        };
        if let Some((_, statuses)) = board
            .columns
            .iter_mut()
            .find(|(name, _)| name == "In Progress")
        {
            statuses.insert(0, "Blocked".to_owned());
        }
        world.set_boards(project, vec![board]);
    });
}

pub fn card_move_rank(fake: &FakeJira) -> [String; 3] {
    fake.with_world(|world| {
        world.remove_project_issues("CASE1");
        [
            ("Task", "Check colour contrast on buttons", "To Do"),
            (
                "Story",
                "Show the case timeline to the client",
                "In Progress",
            ),
            ("Task", "Name every icon button", "To Do"),
        ]
        .map(|(kind, summary, status)| world.add_issue("CASE1", kind, summary, status, "Medium"))
    })
}

fn workflows(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    match name {
        "required-pair-screen" => required_pair_screen(fake, project(fake, name, arg)?),
        "blocked-column" => blocked_column(fake, project(fake, name, arg)?),
        _ => {
            let parts: Vec<&str> = required(name, arg)?.split(':').collect();
            let [key, from, to] = parts.as_slice() else {
                return Err(format!("{name} needs <project>:<from>:<to>"));
            };
            closed_route(fake, project(fake, name, Some(*key))?, from, to);
        }
    }
    Ok(())
}

pub fn multi_no_sprint(fake: &FakeJira) {
    fake.with_world(|world| {
        let sprint = world
            .sprints
            .iter_mut()
            .find(|sprint| sprint.name == "MULTI Sprint 1");
        if let Some(sprint) = sprint {
            "closed".clone_into(&mut sprint.state);
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiMix {
    pub queued: String,
    pub ready: String,
    pub doing: String,
    pub shipped: String,
    pub loose: String,
}

#[must_use]
pub fn squad_world() -> (FakeJira, MultiMix) {
    let fake = FakeJira::mockup_world();
    let mix = multi_mix(&fake);
    (fake, mix)
}

#[must_use]
pub fn listed_boards(fake: &FakeJira, ids: &[u32]) -> Vec<BoardDef> {
    fake.with_world(|world| ids.iter().filter_map(|id| world.board_def(*id)).collect())
}

pub fn add_namesake_flow_board(fake: &FakeJira) {
    let mut boards = listed_boards(fake, &[4, 5, 6]);
    boards.push(BoardDef::new(
        7,
        "MULTI flow",
        "kanban",
        &[("Closed", &["Done"])],
    ));
    set_boards(fake, "MULTI", boards);
}

#[must_use]
pub fn multi_mix(fake: &FakeJira) -> MultiMix {
    let task = |summary: &str, status: &str| add_issue(fake, "MULTI", "Task", summary, status);
    let mix = MultiMix {
        queued: task("Retention policy for audit records", "Backlog"),
        ready: task("Check colour contrast on buttons", "To Do"),
        doing: task("Record who changed a case status", "In Progress"),
        shipped: task("Upgrade the PDF renderer", "Done"),
        loose: task("Rotate the signing keys", "In Progress"),
    };
    let sprint = fake.with_world(|world| {
        world
            .sprints
            .iter()
            .find(|sprint| sprint.name == "MULTI Sprint 1")
            .map(|sprint| sprint.id)
    });
    if let Some(sprint) = sprint {
        for key in [&mix.ready, &mix.doing, &mix.shipped] {
            in_sprint(fake, key, sprint);
        }
    }
    mix
}

pub fn board_unreadable(fake: &FakeJira, board: &str, unreadable: bool) -> Result<(), String> {
    fake.with_world(|world| {
        let id = world
            .board_id_named(board)
            .ok_or_else(|| format!("no board is named {board}"))?;
        world.make_board_unreadable(id, unreadable);
        Ok(())
    })
}

pub fn board_list_fails(fake: &FakeJira, project: &str, failing: bool) {
    fake.with_world(|world| world.fail_board_list(project, failing));
}

pub fn fault_backlog(
    fake: &FakeJira,
    board: &str,
    fault: Option<BacklogFault>,
) -> Result<(), String> {
    fake.with_world(|world| {
        let id = world
            .board_id_named(board)
            .ok_or_else(|| format!("no board is named {board}"))?;
        world.set_backlog_fault(id, fault);
        Ok(())
    })
}

const WAITING: &str = "Backlog";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanRank {
    pub low: String,
    pub highest: String,
    pub medium: String,
    pub started: String,
}

fn waiting_keys(world: &World) -> Vec<String> {
    world
        .issues
        .iter()
        .filter(|issue| issue.project == "CASE1" && issue.status == WAITING)
        .map(|issue| issue.key.clone())
        .collect()
}

fn empty_waiting(world: &mut World) {
    for key in waiting_keys(world) {
        world.forget_issue(&key);
    }
}

pub fn kanban_empty(fake: &FakeJira) {
    fake.with_world(empty_waiting);
}

pub fn kanban_rank(fake: &FakeJira) -> KanbanRank {
    fake.with_world(|world| {
        empty_waiting(world);
        world.number_after("CASE1", 50);
        let mut add = |kind, summary, status, priority| {
            world.add_issue("CASE1", kind, summary, status, priority)
        };
        KanbanRank {
            low: add("Task", "Check colour contrast on buttons", WAITING, "Low"),
            highest: add(
                "Story",
                "Show the case timeline to the client",
                WAITING,
                "Highest",
            ),
            medium: add("Bug", "Fix the upload on a slow link", WAITING, "Medium"),
            started: add("Task", "Name every icon button", "To Do", "Medium"),
        }
    })
}

pub const KANBAN_CAP_ISSUES: usize = 1250;

pub fn kanban_cap(fake: &FakeJira) {
    fake.with_world(|world| {
        empty_waiting(world);
        world.number_after("CASE1", 100);
        for at in 1..=KANBAN_CAP_ISSUES {
            let summary = format!("Waiting issue {at}");
            world.add_issue("CASE1", "Task", &summary, WAITING, "Medium");
        }
    });
}

pub const KANBAN_AGES: [i64; 9] = [0, 59, 60, 3_599, 3_600, 86_399, 86_400, 400 * 86_400, -10];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanbanShapes {
    pub simple: u32,
    pub iced: u32,
    pub bare: u32,
    pub epic: String,
    pub subtask: String,
    pub frozen: String,
    pub aged: Vec<(String, i64)>,
}

pub fn kanban_shapes(fake: &FakeJira) -> KanbanShapes {
    let (simple, iced, bare) = (31, 32, 33);
    fake.with_world(|world| {
        empty_waiting(world);
        world.add_status("CASE1", "Icebox", "new");
        let board = |id, name, kind, waiting: &[&str]| {
            let columns: [(&str, &[&str]); 4] = [
                (WAITING, waiting),
                ("To Do", &["To Do"]),
                ("In Progress", &["In Progress"]),
                ("Done", &["Done"]),
            ];
            BoardDef::new(id, name, kind, &columns)
        };
        world.set_boards(
            "CASE1",
            vec![
                board(2, "CASE1 board", "kanban", &[WAITING]),
                board(simple, "CASE1 simple", "simple", &[WAITING]),
                board(iced, "CASE1 icebox", "kanban", &[WAITING, "Icebox"]),
                board(bare, "CASE1 bare", "kanban", &[]),
            ],
        );
        let mut add =
            |kind, summary: &str, status| world.add_issue("CASE1", kind, summary, status, "Medium");
        let epic = add("Epic", "Portal accessibility", WAITING);
        let subtask = add("Sub-task", "Label the upload field", WAITING);
        let frozen = add("Task", "Revisit the print layout", "Icebox");
        let aged: Vec<(String, i64)> = KANBAN_AGES
            .iter()
            .map(|age| (add("Task", &format!("Changed {age} s ago"), WAITING), *age))
            .collect();
        let now = world.now();
        for (key, age) in &aged {
            if let Some(issue) = world.issue_mut(key) {
                issue.updated = now - age;
            }
        }
        KanbanShapes {
            simple,
            iced,
            bare,
            epic,
            subtask,
            frozen,
            aged,
        }
    })
}

pub fn rich_card(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.assignee = Some(MANAGER_ID.to_owned());
            issue.priority = Some("Highest".to_owned());
            issue.labels = vec!["ux".to_owned(), "web".to_owned()];
        }
    });
}

pub fn with_projects(fake: &FakeJira, count: usize) {
    fake.with_world(|world| {
        world.issues.clear();
        world.projects = (1..=count).map(generated_project).collect();
    });
}

#[must_use]
pub fn alpha_to_zulu_world() -> FakeJira {
    let fake = FakeJira::mockup_world();
    alpha_to_zulu(&fake);
    fake
}

pub fn alpha_to_zulu(fake: &FakeJira) {
    fake.with_world(|world| {
        world.issues.clear();
        let mut projects = vec![ProjectDef::new("ALPHA", "Alpha Desk", 1, Profile::Ops)];
        projects.extend((1..=199).map(generated_project));
        projects.push(ProjectDef::new("ZULU", "Zulu Unit", 2, Profile::Ops));
        world.projects = projects;
        for key in ["ALPHA", "ZULU"] {
            let initial = world.initial_status(key);
            world.add_issue(key, "Task", "Open issue", initial, "Medium");
            world.add_issue(key, "Task", "Second open issue", initial, "Medium");
        }
    });
}

pub fn omega(fake: &FakeJira) {
    fake.with_world(|world| {
        world.issues.clear();
        world.projects = vec![ProjectDef::new("OMEGA", "Omega Ops", 1, Profile::Ops)];
        let initial = world.initial_status("OMEGA");
        world.add_issue("OMEGA", "Task", "Omega issue", initial, "Medium");
    });
}

pub fn browses_nothing(fake: &FakeJira) {
    fake.with_world(|world| {
        world.projects.clear();
        world.issues.clear();
    });
}

pub fn with_project_without_open_issues(fake: &FakeJira) {
    with_no_open_issues_in(fake, "CASE");
}

pub fn with_no_open_issues_in(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        world
            .issues
            .retain(|i| i.project != project || i.status == "Done");
        if world.issues.iter().all(|i| i.project != project) {
            world.add_issue(project, "Task", "Remove the legacy exporter", "Done", "Low");
        }
    });
}

pub fn with_duplicate_transitions(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        let offers = [("21", "In Progress"), ("31", "In Progress"), ("41", "Done")]
            .iter()
            .map(|(id, target)| Offer {
                id: (*id).to_owned(),
                target: (*target).to_owned(),
            })
            .collect();
        world.offers.insert(key.to_owned(), offers);
    });
}

pub fn with_no_transitions(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        world.offers.insert(key.to_owned(), Vec::new());
    });
}

pub fn with_rich_field(fake: &FakeJira, key: &str, field_id: &str, document: &Value) {
    fake.with_world(|world| world.seed_field(key, field_id, document));
}

pub fn with_rich_description(fake: &FakeJira, key: &str, document: Value) {
    fake.with_world(move |world| world.seed_field(key, "description", &document));
}

pub fn with_no_description(fake: &FakeJira, key: &str) {
    fake.with_world(|world| {
        if let Some(issue) = world.issue_mut(key) {
            issue.description = None;
        }
    });
}

pub fn with_transition_screen(fake: &FakeJira) {
    fake.transition_screen("Done");
}

pub fn with_subtask(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        world.subtasks = true;
        let parent = world
            .issues
            .iter()
            .find(|i| i.project == project && i.issue_type != "Sub-task")
            .map(|i| i.key.clone());
        let initial = world.initial_status(project);
        let key = world.add_issue(project, "Sub-task", "Write the checklist", initial, "High");
        if let Some(issue) = world.issue_mut(&key) {
            issue.parent = parent;
        }
    });
}

pub fn with_epic(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        let initial = world.initial_status(project);
        world.add_issue(project, "Epic", "Case intake overhaul", initial, "Medium");
    });
}

pub fn with_unlisted_status(fake: &FakeJira, project: &str, status: &str) {
    fake.with_world(|world| {
        world.add_status(project, status, "indeterminate");
        world.hide_status(project, status);
        world.add_issue(project, "Task", "Waiting on a vendor", status, "Medium");
    });
}

pub fn with_wont_do(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        world.add_status(project, "Won't do", "done");
        world.add_issue(project, "Task", "Drop the legacy export", "Won't do", "Low");
    });
}

pub fn with_priorityless_issue(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        let initial = world.initial_status(project);
        let key = world.add_issue(project, "Task", "Triage the inbox", initial, "Medium");
        if let Some(issue) = world.issue_mut(&key) {
            issue.priority = None;
        }
    });
}

#[derive(Clone, Copy)]
struct MixRow {
    kind: &'static str,
    summary: &'static str,
    status: Option<&'static str>,
    priority: Option<&'static str>,
    labels: &'static [&'static str],
    assignee: Option<&'static str>,
    epic: Option<usize>,
}

const fn mix(
    kind: &'static str,
    summary: &'static str,
    priority: Option<&'static str>,
    labels: &'static [&'static str],
    assignee: Option<&'static str>,
    epic: Option<usize>,
) -> MixRow {
    MixRow {
        kind,
        summary,
        status: None,
        priority,
        labels,
        assignee,
        epic,
    }
}

const fn mix_in(status: &'static str, row: MixRow) -> MixRow {
    MixRow {
        status: Some(status),
        ..row
    }
}

const VALUE_MIX: [MixRow; 9] = [
    mix(
        "Task",
        "Wire the intake form",
        Some("Highest"),
        &["backend", "urgent"],
        Some("acc-dana-1"),
        Some(0),
    ),
    mix(
        "Story",
        "Draft the welcome mail",
        Some("High"),
        &["backend"],
        Some("acc-dana-2"),
        Some(0),
    ),
    mix(
        "Bug",
        "Fix the broken export",
        Some("Medium"),
        &["a\"b\\c"],
        Some("acc-omar"),
        Some(1),
    ),
    mix(
        "Task",
        "Review the vendor list",
        Some("Low"),
        &["urgent"],
        None,
        None,
    ),
    mix(
        "Task",
        "Archive the old board",
        Some("Lowest"),
        &[],
        Some("acc-dana-1"),
        Some(2),
    ),
    mix(
        "Bug",
        "Triage without a priority",
        None,
        &["backend"],
        None,
        None,
    ),
    mix_in(
        "In Progress",
        mix(
            "Task",
            "Plan the retro",
            Some("Medium"),
            &[],
            Some("acc-omar"),
            None,
        ),
    ),
    mix_in(
        "In Progress",
        mix(
            "Story",
            "Plan the offsite",
            Some("High"),
            &["urgent"],
            Some("acc-dana-2"),
            None,
        ),
    ),
    mix_in(
        "Done",
        mix(
            "Task",
            "Close the books",
            Some("High"),
            &["backend"],
            None,
            None,
        ),
    ),
];

pub fn with_value_mix(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        let initial = world.initial_status(project);
        world.add_person("acc-dana-1", "Dana Lee");
        world.add_person("acc-dana-2", "Dana Lee");
        world.add_person("acc-omar", "Omar Haddad");
        let epics = [
            world.add_issue(project, "Epic", "Alpha launch", initial, "Medium"),
            world.add_issue(project, "Epic", "", initial, "Medium"),
            world.add_issue(project, "Epic", "Retired rollout", "Done", "Low"),
        ];
        for row in VALUE_MIX {
            let key = world.add_issue(
                project,
                row.kind,
                row.summary,
                row.status.unwrap_or(initial),
                row.priority.unwrap_or("Medium"),
            );
            if let Some(issue) = world.issue_mut(&key) {
                issue.priority = row.priority.map(str::to_owned);
                issue.labels = row.labels.iter().map(|label| (*label).to_owned()).collect();
                issue.assignee = row.assignee.map(str::to_owned);
                issue.parent = row.epic.map(|at| epics[at].clone());
            }
        }
    });
}

pub fn with_create_people(fake: &FakeJira) {
    fake.with_world(|world| {
        world.add_person_with_email("acc-dana-1", "Dana Lee", Some("dana.lee@example.com"));
        world.add_person("acc-dana-2", "Dana Lee");
        world.add_person_with_email("acc-omar", "Omar Haddad", Some("omar@example.com"));
    });
}

pub fn with_done_issue(fake: &FakeJira, project: &str) {
    fake.with_world(|world| {
        world.add_issue(project, "Task", "Retire the old intake form", "Done", "Low");
    });
}

fn text(value: &str) -> Value {
    json!({"type": "text", "text": value})
}

fn marked(value: &str, mark: &Value) -> Value {
    json!({"type": "text", "text": value, "marks": [mark]})
}

fn paragraph(content: &[Value]) -> Value {
    json!({"type": "paragraph", "content": content})
}

fn item(content: &[Value]) -> Value {
    json!({"type": "listItem", "content": content})
}

fn heading(level: u8) -> Value {
    json!({
        "type": "heading",
        "attrs": {"level": level},
        "content": [text(&format!("Heading level {level}"))],
    })
}

#[must_use]
pub fn rich_document() -> Value {
    let mut content: Vec<Value> = (1..=6).map(heading).collect();
    content.extend([
        paragraph(&[
            text("Plain words, "),
            marked("bold", &json!({"type": "strong"})),
            text(", "),
            marked("italic", &json!({"type": "em"})),
            text(", "),
            marked("code", &json!({"type": "code"})),
            text(", "),
            marked("struck", &json!({"type": "strike"})),
            text(" and "),
            marked(
                "a link",
                &json!({"type": "link", "attrs": {"href": "https://example.test/target"}}),
            ),
            json!({"type": "hardBreak"}),
            text("after the break"),
        ]),
        json!({
            "type": "bulletList",
            "content": [
                item(&[
                    paragraph(&[text("Bullet one")]),
                    paragraph(&[text("Second paragraph of bullet one")]),
                    json!({
                        "type": "orderedList",
                        "content": [item(&[paragraph(&[text("Nested ordered")])])],
                    }),
                ]),
                item(&[paragraph(&[text("Bullet two")])]),
            ],
        }),
        json!({
            "type": "orderedList",
            "content": [
                item(&[paragraph(&[text("Step one")])]),
                item(&[paragraph(&[text("Step two")])]),
            ],
        }),
        json!({"type": "codeBlock", "content": [text("let answer = 42;")]}),
        paragraph(&[
            text("Before "),
            json!({"type": "mention", "attrs": {"id": MANAGER_ID, "text": "@Ana Ruiz"}}),
            text(" middle "),
            json!({"type": "emoji", "attrs": {"shortName": ":smile:"}}),
            text(" and "),
            json!({"type": "inlineCard", "attrs": {"url": "https://example.test/card"}}),
            text(" then "),
            json!({"type": "status", "attrs": {"text": "Ready", "color": "green"}}),
            text(" on "),
            json!({"type": "date", "attrs": {"timestamp": "1700000000000"}}),
            text(" after"),
        ]),
        json!({"type": "table", "content": []}),
        json!({
            "type": "panel",
            "attrs": {"panelType": "info"},
            "content": [paragraph(&[text("Panel text")])],
        }),
        json!({
            "type": "blockquote",
            "content": [paragraph(&[text("Quoted text")])],
        }),
        json!({
            "type": "mediaSingle",
            "content": [{"type": "media", "attrs": {"id": "1", "type": "file"}}],
        }),
        json!({"type": "rule"}),
        paragraph(&[text("The last paragraph still shows")]),
    ]);
    json!({"type": "doc", "version": 1, "content": content})
}

fn required<'a>(name: &str, arg: Option<&'a str>) -> Result<&'a str, String> {
    arg.ok_or_else(|| format!("scenario {name} needs an argument, as {name}=<value>"))
}

fn bare(name: &str, arg: Option<&str>) -> Result<(), String> {
    match arg {
        None => Ok(()),
        Some(_) => Err(format!("scenario {name} takes no argument")),
    }
}

fn number(name: &str, arg: Option<&str>) -> Result<usize, String> {
    let text = required(name, arg)?;
    text.parse()
        .map_err(|_| format!("scenario {name}={text} needs a number"))
}

fn known<'a>(name: &str, what: &str, key: &'a str, found: bool) -> Result<&'a str, String> {
    if found {
        Ok(key)
    } else {
        Err(format!("scenario {name}: no {what} {key} in the world"))
    }
}

fn project<'a>(fake: &FakeJira, name: &str, arg: Option<&'a str>) -> Result<&'a str, String> {
    let key = required(name, arg)?;
    known(
        name,
        "project",
        key,
        fake.with_world(|world| world.project(key).is_some()),
    )
}

fn issue<'a>(fake: &FakeJira, name: &str, arg: Option<&'a str>) -> Result<&'a str, String> {
    let key = required(name, arg)?;
    known(
        name,
        "issue",
        key,
        fake.with_world(|world| world.issue(key).is_some()),
    )
}

const SAGA: &str = "Saga";
const DONE: &str = "Done";

#[derive(Debug, Clone)]
pub struct CaseEpics {
    pub with_children: String,
    pub childless: String,
    pub to_do: String,
    pub in_progress: String,
    pub in_review: String,
    pub done: [String; 2],
    pub children: [String; 3],
    pub standard: [String; 4],
    pub other_project_epic: String,
    pub foreign_child: String,
}

fn child(world: &mut World, project: &str, parent: &str, summary: &str, status: &str) -> String {
    let key = world.add_issue(project, "Task", summary, status, "Medium");
    if let Some(issue) = world.issue_mut(&key) {
        issue.parent = Some(parent.to_owned());
    }
    key
}

fn epic(world: &mut World, project: &str, summary: &str, status: &str) -> String {
    world.add_issue(project, "Epic", summary, status, "Medium")
}

#[must_use]
pub fn epics_in_case(fake: &FakeJira) -> CaseEpics {
    fake.with_world(|world| {
        world.subtasks = true;
        world.remove_project_issues("CASE");
        world.remove_project_issues("OPS");
        let done = [
            epic(world, "CASE", "Fax retirement", DONE),
            epic(world, "CASE", "Paper archive", DONE),
        ];
        let to_do = epic(world, "CASE", "Review queue", "To Do");
        let in_progress = epic(world, "CASE", "Claims intake", "In Progress");
        let in_review = epic(world, "CASE", "Audit trail", "In Review");
        let childless = epic(world, "CASE", "Attachments", "To Do");
        let with_children = epic(world, "CASE", "Intake form v3", "In Progress");
        let children = [
            child(world, "CASE", &with_children, "Look up a claimant", "To Do"),
            child(
                world,
                "CASE",
                &with_children,
                "Write the checklist",
                "In Progress",
            ),
            child(world, "CASE", &with_children, "Retire the fax intake", DONE),
        ];
        let standard = [
            world.add_issue("CASE", "Bug", "Login fails on Safari", "To Do", "High"),
            world.add_issue("CASE", "Story", "Show the audit trail", "To Do", "Medium"),
            world.add_issue("CASE", "Task", "Archive closed cases", "To Do", "Low"),
            child(world, "CASE", &children[0], "Draft a sub step", "To Do"),
        ];
        if let Some(issue) = world.issue_mut(&standard[3]) {
            "Sub-task".clone_into(&mut issue.issue_type);
        }
        let other_project_epic = epic(world, "OPS", "Database failover", "To Do");
        let foreign_child = child(
            world,
            "OPS",
            &with_children,
            "Rotate the intake keys",
            "To Do",
        );
        CaseEpics {
            with_children,
            childless,
            to_do,
            in_progress,
            in_review,
            done,
            children,
            standard,
            other_project_epic,
            foreign_child,
        }
    })
}

#[must_use]
pub fn epic_with_children(fake: &FakeJira, project: &str, count: usize) -> String {
    fake.with_world(|world| {
        let initial = world.initial_status(project);
        let parent = epic(world, project, "Bulk migration", initial);
        for at in 1..=count {
            let status = if at % 4 == 0 { DONE } else { initial };
            child(world, project, &parent, &format!("Child {at}"), status);
        }
        parent
    })
}

#[must_use]
pub fn open_epics(fake: &FakeJira, project: &str, count: usize) -> Vec<String> {
    fake.with_world(|world| {
        world.remove_project_issues(project);
        let initial = world.initial_status(project);
        (1..=count)
            .map(|at| {
                let parent = epic(world, project, &format!("Epic {at}"), initial);
                let status = if at % 2 == 0 { DONE } else { initial };
                child(world, project, &parent, &format!("Work for {at}"), status);
                parent
            })
            .collect()
    })
}

#[derive(Debug, Clone)]
pub struct SagaEpics {
    pub open: String,
    pub done: String,
    pub with_children: String,
    pub story: String,
}

#[must_use]
pub fn saga_project(fake: &FakeJira) -> SagaEpics {
    fake.with_world(|world| {
        world.name_level_one("CASE1", SAGA);
        world.remove_project_issues("CASE1");
        let done = epic(world, "CASE1", "Legacy portal", DONE);
        let open = epic(world, "CASE1", "Status page", "To Do");
        let with_children = epic(world, "CASE1", "Portal sign-in", "In Progress");
        child(world, "CASE1", &with_children, "Reset a password", "To Do");
        child(
            world,
            "CASE1",
            &with_children,
            "Remember a device",
            "In Progress",
        );
        child(world, "CASE1", &with_children, "Time out", DONE);
        let story = world.add_issue("CASE1", "Story", "Reassign a case", "To Do", "Medium");
        SagaEpics {
            open,
            done,
            with_children,
            story,
        }
    })
}

#[derive(Debug, Clone)]
pub struct NavigationProject {
    pub no_epic: String,
    pub with_children: String,
    pub children: Vec<String>,
    pub done_epic: String,
    pub done_epic_child: String,
    pub childless: String,
    pub long_epic: String,
    pub long_epic_child: String,
}

#[derive(Debug, Clone)]
pub struct NavigationKeys {
    pub case: NavigationProject,
    pub case1: NavigationProject,
    pub foreign_child: String,
}

struct Delivered {
    no_epic: String,
    with_children: String,
    done_epic: String,
    childless: String,
}

fn navigation_project(world: &mut World, project: &str, delivered: Delivered) -> NavigationProject {
    let Delivered {
        no_epic,
        with_children,
        done_epic,
        childless,
    } = delivered;
    let children = world
        .issues
        .iter()
        .filter(|issue| issue.parent.as_deref() == Some(with_children.as_str()))
        .filter(|issue| issue.project == project)
        .map(|issue| issue.key.clone())
        .collect();
    let done_epic_child = child(world, project, &done_epic, "Close the old queue", "To Do");
    let long = format!("{:.<255}", "Consolidate every intake channel ");
    let long_epic = epic(world, project, &long, "To Do");
    let long_epic_child = child(world, project, &long_epic, "Map the channels", "To Do");
    NavigationProject {
        no_epic,
        with_children,
        children,
        done_epic,
        done_epic_child,
        childless,
        long_epic,
        long_epic_child,
    }
}

#[must_use]
pub fn navigation_records(fake: &FakeJira) -> NavigationKeys {
    let case = epics_in_case(fake);
    let saga = saga_project(fake);
    let [done, _] = case.done;
    let [bug, ..] = case.standard;
    fake.with_world(|world| NavigationKeys {
        case: navigation_project(
            world,
            "CASE",
            Delivered {
                no_epic: bug,
                with_children: case.with_children,
                done_epic: done,
                childless: case.childless,
            },
        ),
        case1: navigation_project(
            world,
            "CASE1",
            Delivered {
                no_epic: saga.story,
                with_children: saga.with_children,
                done_epic: saga.done,
                childless: saga.open,
            },
        ),
        foreign_child: case.foreign_child,
    })
}

pub fn refuse_epic_read(fake: &FakeJira, key: &str, status: u16, times: usize) {
    for _ in 0..times {
        fake.refuse_next_on(Call::ReadIssue, key, status);
    }
}

pub fn refuse_child_read(fake: &FakeJira, key: &str, times: usize) {
    refuse_epic_read(fake, key, 500, times);
}

#[must_use]
pub fn parent_of(fake: &FakeJira, key: &str) -> Option<String> {
    fake.with_world(|world| world.issue(key).and_then(|issue| issue.parent.clone()))
}

pub fn forget_issue(fake: &FakeJira, key: &str) {
    fake.with_world(|world| world.forget_issue(key));
}

pub fn no_epic_type(fake: &FakeJira, project: &str) {
    fake.with_world(|world| world.withhold_level_one(project));
}

pub fn no_standard_type(fake: &FakeJira, project: &str) {
    fake.with_world(|world| world.withhold_standard(project));
}

pub fn unlevelled_types(fake: &FakeJira, project: &str) {
    fake.with_world(|world| world.unlevel_creatable(project));
}

#[derive(Debug, Clone)]
pub struct EpicCreateRecords {
    pub epic_name_field: String,
    pub affected_service_field: String,
}

const REQUIRED_EPIC_NAME: &str = "cf[Epic Name]!";
const REQUIRED_AFFECTED_SERVICE: &str = "cf[Affected service]!";

pub fn epic_create_records(fake: &FakeJira) -> EpicCreateRecords {
    let epic_name = REQUIRED_EPIC_NAME.trim_end_matches('!');
    let affected_service = REQUIRED_AFFECTED_SERVICE.trim_end_matches('!');
    fake.with_world(|world| {
        let projects = [
            ("EPN", "Epic Name Required", 3),
            ("EPO", "Epic Name Optional", 4),
            ("EPD", "Epic Without Description", 5),
            ("EPR", "Epic With Required Field", 6),
        ];
        for (key, name, ordinal) in projects {
            world
                .projects
                .push(ProjectDef::new(key, name, ordinal, Profile::Case));
        }
        let case_fields = Profile::Case.screen("Epic");
        let with = |first: &[&'static str], then: &[&'static str]| -> Vec<&'static str> {
            LEADING.iter().chain(first).chain(then).copied().collect()
        };
        world.set_screen("EPN", "Epic", &with(&[REQUIRED_EPIC_NAME], case_fields));
        world.set_screen("EPO", "Epic", &with(&[epic_name], case_fields));
        let no_description: Vec<&'static str> =
            LEADING[..3].iter().chain(case_fields).copied().collect();
        world.set_screen("EPD", "Epic", &no_description);
        world.set_screen(
            "EPR",
            "Epic",
            &with(&[], &["duedate!", "priority", "labels"]),
        );
        let ops_fields = Profile::Ops.screen("Epic");
        world.set_screen(
            "OPS",
            "Epic",
            &with(ops_fields, &[REQUIRED_AFFECTED_SERVICE]),
        );
    });
    EpicCreateRecords {
        epic_name_field: field_id(epic_name),
        affected_service_field: field_id(affected_service),
    }
}

#[derive(Debug, Clone)]
pub struct ChildCreateRecords {
    pub partly_epic: String,
    pub nowhere_epic: String,
    pub required_epic: String,
}

pub fn child_create_records(fake: &FakeJira) -> ChildCreateRecords {
    fake.with_world(|world| {
        let projects = [
            ("CHP", "Parent On Some Types", 7),
            ("CHN", "Parent On No Type", 8),
            ("CHR", "Parent Required", 9),
        ];
        for (key, name, ordinal) in projects {
            world
                .projects
                .push(ProjectDef::new(key, name, ordinal, Profile::Case));
        }
        let screen = |type_name: &str| {
            LEADING
                .iter()
                .chain(Profile::Case.screen(type_name))
                .copied()
        };
        let without_parent = |type_name: &str| -> Vec<&'static str> {
            screen(type_name)
                .filter(|entry| *entry != "parent")
                .collect()
        };
        world.set_screen("CHP", "Bug", &without_parent("Bug"));
        for type_name in ["Bug", "Story", "Task"] {
            world.set_screen("CHN", type_name, &without_parent(type_name));
        }
        let required: Vec<&'static str> = screen("Story")
            .map(|entry| if entry == "parent" { "parent!" } else { entry })
            .collect();
        world.set_screen("CHR", "Story", &required);
    });
    ChildCreateRecords {
        partly_epic: epic_with_children(fake, "CHP", 0),
        nowhere_epic: epic_with_children(fake, "CHN", 0),
        required_epic: epic_with_children(fake, "CHR", 0),
    }
}

pub fn saga_named(fake: &FakeJira) {
    fake.with_world(|world| world.name_level_one("CASE1", SAGA));
}

#[derive(Debug, Clone)]
pub struct AttachProject {
    pub first: String,
    pub first_children: [String; 3],
    pub empty: String,
    pub second: String,
    pub second_children: [String; 3],
    pub loose: [String; 3],
    pub done_loose: String,
    pub subtask: String,
    pub unknown_category: String,
    pub missing_category: String,
}

#[derive(Debug, Clone)]
pub struct AttachRecords {
    pub case: AttachProject,
    pub case1: AttachProject,
    pub nothing_epic: String,
    pub nothing_child: String,
}

const ATTACH_LABEL: &str = "j4m-attach";
const NOTHING_PROJECT: &str = "ATN";

fn labelled(world: &mut World, key: &str, label: &str) {
    if let Some(issue) = world.issue_mut(key) {
        issue.labels.push(label.to_owned());
    }
}

fn standard_issue(
    world: &mut World,
    project: &str,
    kind: &str,
    summary: &str,
    status: &str,
    label: &str,
) -> String {
    let key = world.add_issue(project, kind, summary, status, "Medium");
    labelled(world, &key, label);
    key
}

fn under(world: &mut World, parent: &str, key: &str) {
    if let Some(issue) = world.issue_mut(key) {
        issue.parent = Some(parent.to_owned());
    }
}

fn emptied_with_odd_categories(world: &mut World, project: &str) {
    world.remove_project_issues(project);
    world.add_status(project, "Triage", "mystery");
    world.add_status(project, "Parked", "");
}

fn attach_project(world: &mut World, project: &str) -> AttachProject {
    emptied_with_odd_categories(world, project);
    let initial = world.initial_status(project);
    let first = epic(world, project, "Claims intake", initial);
    let empty = epic(world, project, "Attachments", initial);
    let second = epic(world, project, "Audit trail", initial);
    let first_children = [
        ("Look up a claimant", initial),
        ("Write the checklist", "In Progress"),
        ("Retire the fax intake", DONE),
    ]
    .map(|(summary, status)| {
        let key = standard_issue(world, project, "Task", summary, status, ATTACH_LABEL);
        under(world, &first, &key);
        key
    });
    let second_children = [
        ("Bug", "Login fails on Safari"),
        ("Story", "Show the audit trail"),
        ("Task", "Archive closed cases"),
    ]
    .map(|(kind, summary)| {
        let key = standard_issue(world, project, kind, summary, initial, ATTACH_LABEL);
        under(world, &second, &key);
        key
    });
    let loose = [
        ("Bug", "Login times out"),
        ("Story", "Export the claim photos"),
        ("Task", "Write the rollout checklist"),
    ]
    .map(|(kind, summary)| standard_issue(world, project, kind, summary, initial, ATTACH_LABEL));
    let done_loose = standard_issue(
        world,
        project,
        "Task",
        "Shred the scanned forms",
        DONE,
        ATTACH_LABEL,
    );
    let subtask = standard_issue(
        world,
        project,
        "Task",
        "Draft a sub step",
        initial,
        ATTACH_LABEL,
    );
    under(world, &loose[1], &subtask);
    if let Some(issue) = world.issue_mut(&subtask) {
        "Sub-task".clone_into(&mut issue.issue_type);
    }
    let unknown_category = standard_issue(
        world,
        project,
        "Task",
        "Sort the new claims",
        "Triage",
        ATTACH_LABEL,
    );
    let missing_category = standard_issue(
        world,
        project,
        "Task",
        "Wait on the vendor",
        "Parked",
        ATTACH_LABEL,
    );
    AttachProject {
        first,
        first_children,
        empty,
        second,
        second_children,
        loose,
        done_loose,
        subtask,
        unknown_category,
        missing_category,
    }
}

pub fn attach_records(fake: &FakeJira) -> AttachRecords {
    saga_named(fake);
    fake.with_world(|world| {
        world.subtasks = true;
        let case = attach_project(world, "CASE");
        let case1 = attach_project(world, "CASE1");
        world.projects.push(ProjectDef::new(
            NOTHING_PROJECT,
            "Nothing To Attach",
            11,
            Profile::Case,
        ));
        let initial = world.initial_status(NOTHING_PROJECT);
        let nothing_epic = epic(world, NOTHING_PROJECT, "Everything is inside", initial);
        let nothing_child = standard_issue(
            world,
            NOTHING_PROJECT,
            "Task",
            "The only open issue",
            initial,
            ATTACH_LABEL,
        );
        under(world, &nothing_epic, &nothing_child);
        AttachRecords {
            case,
            case1,
            nothing_epic,
            nothing_child,
        }
    })
}

#[derive(Debug, Clone)]
pub struct RemovalProject {
    pub full: String,
    pub full_children: [String; 5],
    pub single: String,
    pub single_child: String,
    pub pair: String,
    pub pair_children: [String; 2],
}

#[derive(Debug, Clone)]
pub struct RemovalRecords {
    pub case: RemovalProject,
    pub case1: RemovalProject,
}

const REMOVE_LABEL: &str = "j4m-remove";

fn removal_child(
    world: &mut World,
    parent: &str,
    project: &str,
    summary: &str,
    status: &str,
) -> String {
    let key = standard_issue(world, project, "Task", summary, status, REMOVE_LABEL);
    under(world, parent, &key);
    key
}

fn removal_project(world: &mut World, project: &str) -> RemovalProject {
    emptied_with_odd_categories(world, project);
    let initial = world.initial_status(project);
    let [full, single, pair] = ["Claims intake", "Audit trail", "Review queue"].map(|summary| {
        let key = epic(world, project, summary, initial);
        labelled(world, &key, REMOVE_LABEL);
        key
    });
    let full_children = [
        ("Look up a claimant", initial),
        ("Write the checklist", "In Progress"),
        ("Retire the fax intake", DONE),
        ("Sort the new claims", "Triage"),
        ("Wait on the vendor", "Parked"),
    ]
    .map(|(summary, status)| removal_child(world, &full, project, summary, status));
    let single_child = removal_child(world, &single, project, "Show who changed a case", initial);
    let pair_children = ["Login times out", "Export the claim photos"]
        .map(|summary| removal_child(world, &pair, project, summary, initial));
    RemovalProject {
        full,
        full_children,
        single,
        single_child,
        pair,
        pair_children,
    }
}

pub fn removal_records(fake: &FakeJira) -> RemovalRecords {
    saga_named(fake);
    fake.with_world(|world| RemovalRecords {
        case: removal_project(world, "CASE"),
        case1: removal_project(world, "CASE1"),
    })
}

pub fn with_loose_tasks(fake: &FakeJira, project: &str, count: usize) {
    fake.with_world(|world| {
        let initial = world.initial_status(project);
        for at in 1..=count {
            world.add_issue(
                project,
                "Task",
                &format!("Loose task {at}"),
                initial,
                "Medium",
            );
        }
    });
}

#[derive(Debug, Clone)]
pub struct EpicEditProject {
    pub plain: String,
    pub bare: String,
    pub locked: String,
    pub full: String,
    pub one_empty: String,
    pub valued: String,
    pub lean: String,
    pub cascade: String,
    pub sprinted: String,
    pub chain: String,
    pub child: String,
}

#[derive(Debug, Clone)]
pub struct EpicEditRecords {
    pub case: EpicEditProject,
    pub case1: EpicEditProject,
}

pub const CHAIN: [(&str, &str); 3] = [
    ("To Do", "In Progress"),
    ("In Progress", DONE),
    (DONE, "In Progress"),
];

fn screened_epic(
    world: &mut World,
    project: &str,
    summary: &str,
    extra: &[&'static str],
    values: &[(&str, Value)],
) -> String {
    let key = epic(world, project, summary, "To Do");
    let screen: Vec<&'static str> = LEADING.iter().chain(extra).copied().collect();
    world.set_issue_screen(&key, &screen);
    for (label, value) in values {
        world.seed_field(&key, &field_id(label), value);
    }
    key
}

fn described_epic(
    world: &mut World,
    project: &str,
    summary: &str,
    description: Option<Value>,
) -> String {
    let key = epic(world, project, summary, "To Do");
    if let Some(issue) = world.issue_mut(&key) {
        issue.description = description;
    }
    key
}

fn epic_edit_project(world: &mut World, project: &str) -> EpicEditProject {
    world.remove_project_issues(project);
    let plain = described_epic(
        world,
        project,
        "Intake form v2",
        Some(plain_document("Claimants file in one sitting.")),
    );
    let bare = described_epic(world, project, "Bare epic", None);
    let locked = described_epic(
        world,
        project,
        "Panel epic",
        descriptions::document("panel_table_image"),
    );
    let full = screened_epic(
        world,
        project,
        "Full screen epic",
        &[
            "priority",
            "assignee",
            "labels",
            "cf[Acceptance criteria]",
            "environment",
            "duedate",
            "cf[Reviewer]",
        ],
        &[(
            "cf[Acceptance criteria]",
            plain_document("Reviewers see cases by age."),
        )],
    );
    let one_empty = screened_epic(
        world,
        project,
        "One empty field epic",
        &["priority", "assignee", "labels", "duedate"],
        &[],
    );
    let valued = screened_epic(
        world,
        project,
        "Filled fields epic",
        &[
            "priority",
            "assignee",
            "labels",
            "duedate",
            "cf[Story Points]",
        ],
        &[
            ("duedate", json!("2026-12-18")),
            ("cf[Story Points]", json!(5)),
        ],
    );
    let lean = screened_epic(
        world,
        project,
        "Lean screen epic",
        &["duedate"],
        &[("duedate", json!("2027-01-04"))],
    );
    let cascade = screened_epic(
        world,
        project,
        "Cascading epic",
        &["priority", "assignee", "labels", "cf[Root cause]"],
        &[(
            "cf[Root cause]",
            json!({"value": "Process", "child": {"value": "Handover"}}),
        )],
    );
    let sprinted = screened_epic(
        world,
        project,
        "Sprinted epic",
        &["priority", "assignee", "labels", "cf[Sprint]"],
        &[("cf[Sprint]", json!(14))],
    );
    let chain = epic(world, project, "Chained epic", "To Do");
    world.set_issue_flow(&chain, &CHAIN);
    let child = child(world, project, &full, "Map the intake steps", "To Do");
    EpicEditProject {
        plain,
        bare,
        locked,
        full,
        one_empty,
        valued,
        lean,
        cascade,
        sprinted,
        chain,
        child,
    }
}

pub fn epic_edit_records(fake: &FakeJira) -> EpicEditRecords {
    saga_named(fake);
    fake.with_world(|world| EpicEditRecords {
        case: epic_edit_project(world, "CASE"),
        case1: epic_edit_project(world, "CASE1"),
    })
}

fn board_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let board = arg.ok_or_else(|| format!("{name} needs <board>"))?;
    let refuse = |status| fault_backlog(fake, board, Some(BacklogFault { status, after: 0 }));
    match name {
        "backlog-400" => refuse(400),
        "backlog-fail" => refuse(500),
        _ => board_unreadable(fake, board, true),
    }
}

fn move_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let destination = required(name, arg)?;
    let status = if name == "move-limited" { 429 } else { 500 };
    known(
        name,
        "sprint or backlog",
        destination,
        fake.with_world(|world| world.holds_destination(destination)),
    )?;
    fault_move(fake, destination, Some(status));
    Ok(())
}

pub fn fault_move(fake: &FakeJira, destination: &str, status: Option<u16>) {
    fake.with_world(|world| world.set_move_fault(destination, status));
}

fn filter_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    bare(name, arg)?;
    match name {
        "board-filter" => {
            let _ = filter_mix(fake);
        }
        "kanban-filter" => {
            let _ = kanban_filter_mix(fake);
        }
        _ => filter_cap(fake),
    }
    Ok(())
}

fn text_paragraph(text: &str) -> Value {
    json!({"type": "paragraph", "content": [{"type": "text", "text": text}]})
}

fn comment_document(content: &[Value]) -> Value {
    json!({"type": "doc", "version": 1, "content": content})
}

pub fn with_comments(fake: &FakeJira, key: &str, count: usize) {
    fake.with_world(|world| {
        for number in 1..=count {
            let at = i64::try_from(number).unwrap_or(i64::MAX);
            let body = plain_document(&format!("Comment {number}"));
            world.add_comment(key, Some(RILEY_ID), body, at - 100_000, at - 100_000);
        }
    });
}

pub fn comment_mix(fake: &FakeJira, key: &str) -> Vec<String> {
    fake.with_world(|world| {
        let table = comment_document(&[
            text_paragraph("Before the table."),
            json!({"type": "table", "content": [{"type": "tableRow", "content": [
                {"type": "tableCell", "content": [text_paragraph("Cell")]},
            ]}]}),
            text_paragraph("After the table."),
        ]);
        let panel = comment_document(&[
            text_paragraph("Before the panel."),
            json!({"type": "panel", "attrs": {"panelType": "info"}, "content": [text_paragraph("Inside the panel.")]}),
        ]);
        let image = comment_document(&[
            text_paragraph("Before the image."),
            json!({"type": "mediaSingle", "content": [{"type": "media", "attrs": {"id": "m-1", "type": "file", "collection": ""}}]}),
        ]);
        let rows: [(Option<&str>, Value, i64, i64); 8] = [
            (Some(RILEY_ID), plain_document("Asked the claimant."), -90_000, -90_000),
            (Some(MANAGER_ID), plain_document("Filed with the registry."), -80_000, -70_000),
            (Some(RILEY_ID), table, -60_000, -60_000),
            (Some(MANAGER_ID), panel, -50_000, -50_000),
            (Some(RILEY_ID), image, -40_000, -40_000),
            (None, plain_document("Written by someone who left."), -30_000, -30_000),
            (Some(BLANK_NAMED_ID), plain_document("Written with no display name."), -20_000, -20_000),
            (Some(MANAGER_ID), json!({"type": "doc", "version": 1, "content": []}), -10_000, -10_000),
        ];
        rows.into_iter()
            .filter_map(|(author, body, created, updated)| {
                world.add_comment(key, author, body, created, updated)
            })
            .collect()
    })
}

fn issue_and_number<'a>(
    fake: &FakeJira,
    name: &str,
    arg: Option<&'a str>,
) -> Result<(&'a str, u64), String> {
    let text = required(name, arg)?;
    let (key, value) = text
        .split_once(':')
        .ok_or_else(|| format!("{name} needs <issue>:<value>"))?;
    let key = known(
        name,
        "issue",
        key,
        fake.with_world(|world| world.issue(key).is_some()),
    )?;
    let value: u64 = value
        .parse()
        .map_err(|_| format!("scenario {name}={text} needs a number after the colon"))?;
    Ok((key, value))
}

fn status_code(name: &str, value: u64) -> Result<u16, String> {
    u16::try_from(value)
        .ok()
        .filter(|status| (400..600).contains(status))
        .ok_or_else(|| format!("{name}: bad status {value}"))
}

const ISSUE_SETTINGS: [&str; 12] = [
    "comments",
    "comments-refused",
    "comments-delay",
    "lookup-delay",
    "card-move-delay",
    "card-read-delay",
    "card-offer-delay",
    "sprint-move-delay",
    "card-move-refused",
    "card-offer-refused",
    "issue-edit-refused",
    "sprint-move-refused",
];

fn issue_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let (key, value) = issue_and_number(fake, name, arg)?;
    match name {
        "card-move-refused" => {
            fake.refuse_next_on(Call::RunTransition, key, status_code(name, value)?);
        }
        "card-offer-refused" => {
            fake.refuse_next_on(Call::Transitions, key, status_code(name, value)?);
        }
        "issue-edit-refused" => {
            fake.refuse_next_on(Call::EditIssue, key, status_code(name, value)?);
        }
        "sprint-move-refused" => {
            fake.refuse_next_on(Call::MoveToSprint, key, status_code(name, value)?);
        }
        "comments-refused" => {
            fake.refuse_next_on(Call::IssueComments, key, status_code(name, value)?);
        }
        "comments" => with_comments(fake, key, usize::try_from(value).unwrap_or(usize::MAX)),
        _ => {
            let call = match name {
                "comments-delay" => Call::IssueComments,
                "card-move-delay" => Call::RunTransition,
                "card-read-delay" => Call::ReadStatus,
                "card-offer-delay" => Call::Transitions,
                "sprint-move-delay" => Call::MoveToSprint,
                _ => Call::ReadRow,
            };
            fake.delay_on(call, Some(key), std::time::Duration::from_millis(value));
        }
    }
    Ok(())
}

fn records_of(fake: &FakeJira, name: &str) {
    match name {
        "create-people" => with_create_people(fake),
        "epic-create" => {
            let _ = epic_create_records(fake);
        }
        "child-create" => {
            let _ = child_create_records(fake);
        }
        "epic-edit" => {
            let _ = epic_edit_records(fake);
        }
        "attach" => {
            let _ = attach_records(fake);
        }
        _ => {
            let _ = removal_records(fake);
        }
    }
}

const PICKER_SETTINGS: [&str; 6] = [
    "picker-values",
    "phantom-epic",
    "epics-read-fail",
    "labels-read-fail",
    "priorities-read-fail",
    "statuses-read-fail",
];

const PROJECT_SETTINGS: [&str; 9] = [
    "no-epic-type",
    "no-standard-type",
    "subtask",
    "epic",
    "done-issue",
    "unlisted-status",
    "wont-do",
    "value-mix",
    "priorityless-issue",
];

fn project_setting(fake: &FakeJira, name: &str, arg: Option<&str>) -> Result<(), String> {
    let key = project(fake, name, arg)?;
    match name {
        "no-epic-type" => no_epic_type(fake, key),
        "no-standard-type" => no_standard_type(fake, key),
        "subtask" => with_subtask(fake, key),
        "epic" => with_epic(fake, key),
        "done-issue" => with_done_issue(fake, key),
        "unlisted-status" => with_unlisted_status(fake, key, "Blocked"),
        "wont-do" => with_wont_do(fake, key),
        "value-mix" => with_value_mix(fake, key),
        _ => with_priorityless_issue(fake, key),
    }
    Ok(())
}

fn world_setting(fake: &FakeJira, name: &str) {
    match name {
        "browses-nothing" => browses_nothing(fake),
        "create-answer-lost" => fake.lose_next(Call::CreateIssue),
        "multi-mix" => {
            let _ = multi_mix(fake);
        }
        "sprint-unmapped" => {
            let _ = sprint_unmapped(fake);
        }
        _ => multi_no_sprint(fake),
    }
}

pub fn apply(fake: &FakeJira, spec: &str) -> Result<(), String> {
    let (name, arg) = spec
        .split_once('=')
        .map_or((spec, None), |(name, arg)| (name, Some(arg)));
    match name {
        "open-issues" => with_open_issues(fake, "CASE", number(name, arg)?),
        "projects" => with_projects(fake, number(name, arg)?),
        "issue-field" => issue_field(fake, name, arg)?,
        "many-labels" => many_labels(fake, name, arg)?,
        "create-people" | "epic-create" | "child-create" | "epic-edit" | "attach" | "remove" => {
            bare(name, arg)?;
            records_of(fake, name);
        }
        "loose-tasks" => {
            let (key, count) = arg
                .and_then(|arg| arg.split_once(':'))
                .ok_or_else(|| format!("{name} needs <project>:<count>"))?;
            let key = project(fake, name, Some(key))?;
            with_loose_tasks(fake, key, number(name, Some(count))?);
        }
        "alpha-to-zulu" | "omega" => {
            bare(name, arg)?;
            if name == "omega" {
                omega(fake);
            } else {
                alpha_to_zulu(fake);
            }
        }
        "board-rank" | "board-cap" => {
            bare(name, arg)?;
            if name == "board-rank" {
                board_rank(fake);
            } else {
                board_cap(fake);
            }
        }
        "board-filter" | "kanban-filter" | "filter-cap" => filter_setting(fake, name, arg)?,
        "browses-nothing" | "create-answer-lost" | "multi-mix" | "sprint-unmapped"
        | "multi-no-sprint" => {
            bare(name, arg)?;
            world_setting(fake, name);
        }
        "board-unreadable" | "backlog-400" | "backlog-fail" => board_setting(fake, name, arg)?,
        "move-limited" | "move-fail" => move_setting(fake, name, arg)?,
        _ if ISSUE_SETTINGS.contains(&name) => issue_setting(fake, name, arg)?,
        _ if refusals::SETTINGS.contains(&name) => refusals::apply(fake, name, arg)?,
        _ if sprints::SETTINGS.contains(&name) => sprints::apply(fake, name, arg)?,
        "palette-search-fail" => palette_search_fail(fake, name, arg)?,
        "large-project" => large_setting(fake, name, arg)?,
        "large-picks" => large_picks(fake, required(name, arg)?),
        listed if is_section_setting(listed) => epics_setting(fake, name, arg)?,
        "whole-project" => whole_project(fake, required(name, arg)?),
        "person-bugs" | "person-delay" | "list-filter-refused" => list_setting(fake, name, arg)?,
        group if is_group_setting(group) => group_setting(fake, name, arg)?,
        "phantom-type" | "filter-failed" | "filter-limited" | "empty-type"
        | "needs-description" => {
            type_setting(fake, name, arg)?;
        }
        "assignable-people" | "phantom-person" | "people-page-fail" => {
            people_setting(fake, name, arg)?;
        }
        _ if PICKER_SETTINGS.contains(&name) => picker_setting(fake, name, arg)?,
        "board-list-fails" => board_list_fails(fake, project(fake, name, arg)?, true),
        "project-without-open-issues" => {
            let key = project(fake, name, Some(arg.unwrap_or("OPS")))?;
            with_no_open_issues_in(fake, key);
        }
        _ if PROJECT_SETTINGS.contains(&name) => project_setting(fake, name, arg)?,
        "closed-route" | "required-pair-screen" | "blocked-column" => workflows(fake, name, arg)?,
        "rich-description" => {
            with_rich_description(fake, issue(fake, name, arg)?, rich_document());
        }
        "no-description" => with_no_description(fake, issue(fake, name, arg)?),
        "comment-mix" => {
            comment_mix(fake, issue(fake, name, arg)?);
        }
        "duplicate-transitions" => with_duplicate_transitions(fake, issue(fake, name, arg)?),
        "no-transitions" => with_no_transitions(fake, issue(fake, name, arg)?),
        "transition-screen" => match arg {
            Some(screen) => fake.transition_screen(screen),
            None => with_transition_screen(fake),
        },
        _ => {
            let document = name
                .strip_prefix("description-")
                .and_then(|case| descriptions::document(&case.replace('-', "_")))
                .ok_or_else(|| format!("unknown scenario {name}; known scenarios: {NAMES}"))?;
            with_rich_description(fake, issue(fake, name, arg)?, document);
        }
    }
    Ok(())
}
