use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use jira_api::{IssueRow, parse_jira_millis};

use crate::copy_folder::{CopyError, CopyFile, Wrote};
use crate::state::copy_file::{Home, IndexLine, index_file, issue_file, same_site};
use crate::state::copy_index::{CopyIndex, RankedList};
use crate::state::navigation::project_of;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum KeptCopy {
    #[default]
    Off,
    Choosing {
        epoch: u64,
    },
    Judging {
        epoch: u64,
        folder: PathBuf,
    },
    On(Box<Keeping>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Judge(PathBuf),
    Cancelled,
    Dropped,
}

impl KeptCopy {
    pub fn press(&mut self, epoch: u64) -> bool {
        let off = matches!(self, Self::Off);
        if off {
            *self = Self::Choosing { epoch };
        }
        off
    }

    pub fn picked(&mut self, live: Option<u64>, folder: Option<PathBuf>) -> Picked {
        let Self::Choosing { epoch } = *self else {
            return Picked::Dropped;
        };
        *self = Self::Off;
        if live != Some(epoch) {
            return Picked::Dropped;
        }
        let Some(folder) = folder else {
            return Picked::Cancelled;
        };
        *self = Self::Judging {
            epoch,
            folder: folder.clone(),
        };
        Picked::Judge(folder)
    }

    pub fn judged(&mut self, live: Option<u64>, epoch: u64, folder: &Path) -> bool {
        let Self::Judging {
            epoch: asked,
            folder: judged,
        } = &*self
        else {
            return false;
        };
        let applies = *asked == epoch && judged == folder && live == Some(epoch);
        *self = Self::Off;
        applies
    }

    pub fn signed_in(&mut self, site: &str) {
        if matches!(self, Self::On(keeping) if !same_site(&keeping.site, site)) {
            *self = Self::Off;
        }
    }

    #[must_use]
    pub fn folder_for(&self, site: &str) -> Option<PathBuf> {
        match self {
            Self::On(keeping) if same_site(&keeping.site, site) => Some(keeping.folder.clone()),
            _ => None,
        }
    }

    #[must_use]
    pub fn keeping(&self) -> Option<&Keeping> {
        match self {
            Self::On(keeping) => Some(keeping),
            _ => None,
        }
    }

    pub fn keeping_mut(&mut self) -> Option<&mut Keeping> {
        match self {
            Self::On(keeping) => Some(keeping),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Filed {
    updated: String,
    title: String,
    status: String,
    description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kin {
    Epic,
    OpenEpic,
    Of(String),
    SubTask(String),
    Alone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub row: IssueRow,
    pub kin: Kin,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub shown: Vec<Shown>,
    pub epics_view: bool,
    pub epic_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Write { files: Vec<CopyFile> },
    Rank { lists: Vec<RankedList> },
    ReadStories { answer: u64, keys: Vec<String> },
    IndexNotRanked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Issue { key: String, filed: Filed },
    Index { lines: Vec<IndexLine> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Fresh,
    Reading { asked: Vec<String> },
    Ready { left_out: HashSet<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Waiting {
    id: u64,
    answer: Answer,
    phase: Phase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keeping {
    serial: u64,
    folder: PathBuf,
    site: String,
    written: HashMap<String, Filed>,
    latest: HashMap<String, Shown>,
    changed_at: HashMap<String, u64>,
    stories: HashMap<String, (u64, Option<String>)>,
    index: CopyIndex,
    queue: VecDeque<Waiting>,
    asked: u64,
    flying: Option<Vec<Item>>,
    failed: bool,
    clears_with_index: bool,
    index_refused: bool,
}

fn later(given: &str, held: &str) -> bool {
    parse_jira_millis(given)
        .zip(parse_jira_millis(held))
        .is_some_and(|(given, held)| given > held)
}

fn same_time(given: &str, held: &str) -> bool {
    match (parse_jira_millis(given), parse_jira_millis(held)) {
        (Some(given), Some(held)) => given == held,
        _ => given == held,
    }
}

impl Keeping {
    #[must_use]
    pub fn new(serial: u64, folder: PathBuf, site: String, turned_on: bool) -> Self {
        Self {
            serial,
            folder,
            site,
            written: HashMap::new(),
            latest: HashMap::new(),
            changed_at: HashMap::new(),
            stories: HashMap::new(),
            index: CopyIndex::new(turned_on),
            queue: VecDeque::new(),
            asked: 0,
            flying: None,
            failed: false,
            clears_with_index: false,
            index_refused: false,
        }
    }

    #[must_use]
    pub fn serial(&self) -> u64 {
        self.serial
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    #[must_use]
    pub fn site(&self) -> &str {
        &self.site
    }

    #[must_use]
    pub fn write_failed(&self) -> bool {
        self.failed
    }

    #[must_use]
    pub fn held(&self, key: &str) -> Option<&Shown> {
        self.latest.get(key)
    }

    pub fn shown(&mut self, answer: Answer) -> Vec<Step> {
        self.index_refused = false;
        self.asked += 1;
        self.learn(&answer);
        self.queue.push_back(Waiting {
            id: self.asked,
            answer,
            phase: Phase::Fresh,
        });
        self.advance()
    }

    pub fn stories_read(
        &mut self,
        answer: u64,
        found: Option<HashMap<String, Option<String>>>,
    ) -> Vec<Step> {
        if let Some(waiting) = self
            .queue
            .iter_mut()
            .find(|waiting| waiting.id == answer && matches!(waiting.phase, Phase::Reading { .. }))
            && let Phase::Reading { asked } = &waiting.phase
        {
            let unread: HashSet<&String> = asked
                .iter()
                .filter(|parent| {
                    found
                        .as_ref()
                        .is_none_or(|found| !found.contains_key(*parent))
                })
                .collect();
            let left_out: HashSet<String> = waiting
                .answer
                .shown
                .iter()
                .filter(
                    |shown| matches!(&shown.kin, Kin::SubTask(parent) if unread.contains(parent)),
                )
                .map(|shown| shown.row.key.clone())
                .collect();
            if !left_out.is_empty() {
                tracing::warn!(
                    left_out = left_out.len(),
                    "the stories of some sub-tasks were not read, so the copy leaves them for now"
                );
            }
            waiting.phase = Phase::Ready { left_out };
        }
        for (parent, epic) in found.into_iter().flatten() {
            if self
                .stories
                .get(&parent)
                .is_none_or(|(at, _)| *at <= answer)
            {
                self.stories.insert(parent, (answer, epic));
            }
        }
        self.advance()
    }

    pub fn ranked(&mut self, ranks: Option<Vec<String>>) -> Vec<Step> {
        let mut steps = Vec::new();
        if ranks.is_none() {
            tracing::warn!("the rank order of the epics was not read");
        }
        if self.index.ranked(ranks) {
            steps.push(Step::IndexNotRanked);
        }
        steps.extend(self.advance());
        steps
    }

    pub fn written(&mut self, outcomes: &[Result<Wrote, CopyError>]) -> Vec<Step> {
        let Some(items) = self.flying.take() else {
            return Vec::new();
        };
        let (mut wrote_issue, mut refused, mut index_settled) = (false, false, false);
        for (at, item) in items.into_iter().enumerate() {
            let outcome = outcomes.get(at);
            match item {
                Item::Issue { key, filed } => match outcome {
                    Some(Ok(Wrote::Written)) => {
                        self.written.insert(key, filed);
                        wrote_issue = true;
                    }
                    Some(Ok(Wrote::Skipped)) => {}
                    _ => refused = true,
                },
                Item::Index { lines } => {
                    if matches!(outcome, Some(Ok(_))) {
                        self.index.settle(lines);
                        index_settled = true;
                    } else {
                        refused = true;
                        self.index_refused = true;
                    }
                }
            }
        }
        if wrote_issue && self.index.is_first_write() {
            self.index.owe();
        }
        if refused {
            self.failed = true;
            self.clears_with_index = false;
        } else if wrote_issue {
            if self.index.is_due() {
                self.clears_with_index = true;
            } else {
                self.failed = false;
            }
        }
        if index_settled && !refused && self.clears_with_index {
            self.failed = false;
            self.clears_with_index = false;
        }
        self.advance()
    }

    fn learn(&mut self, answer: &Answer) {
        for shown in &answer.shown {
            self.remember(shown);
            let key = shown.row.key.as_str();
            match &shown.kin {
                Kin::Of(epic) => {
                    self.stories
                        .insert(key.to_owned(), (self.asked, Some(epic.clone())));
                }
                Kin::Alone => {
                    self.stories.insert(key.to_owned(), (self.asked, None));
                }
                Kin::Epic => {
                    let fields = &shown.row.fields;
                    if let Some(project) = project_of(key) {
                        let mut types = answer.epic_types.clone();
                        types.extend(fields.issuetype.iter().map(|kind| kind.id.clone()));
                        self.index.learn_types(project, &types);
                    }
                    self.index
                        .note_epic(key, &fields.summary, answer.epics_view);
                }
                Kin::OpenEpic => self.index.retitle(key, &shown.row.fields.summary),
                Kin::SubTask(_) => {}
            }
        }
        if answer.epics_view && !answer.shown.is_empty() {
            self.index.epics_view_answered();
        }
    }

    fn remember(&mut self, shown: &Shown) {
        let mut latest = shown.clone();
        if let Some(held) = self.latest.get(&latest.row.key) {
            let (held_at, given_at) = (&held.row.fields.updated, &latest.row.fields.updated);
            if later(held_at, given_at) {
                return;
            }
            if !described(&latest) && same_time(held_at, given_at) {
                latest.description.clone_from(&held.description);
            }
        }
        let same_version = self
            .latest
            .get(&latest.row.key)
            .is_some_and(|held| same_time(&held.row.fields.updated, &latest.row.fields.updated));
        if !same_version {
            self.changed_at.insert(latest.row.key.clone(), self.asked);
        }
        self.latest.insert(latest.row.key.clone(), latest);
    }

    fn latest_of<'a>(&'a self, answer: &'a Answer) -> impl Iterator<Item = &'a Shown> {
        answer
            .shown
            .iter()
            .filter_map(|shown| self.latest.get(&shown.row.key))
    }

    fn due(&self, shown: &Shown) -> bool {
        let fields = &shown.row.fields;
        self.written.get(&shown.row.key).is_none_or(|filed| {
            filed.title != fields.summary
                || filed.status != fields.status.name
                || !same_time(&fields.updated, &filed.updated)
                || (described(shown) && filed.description != shown.description)
        })
    }

    fn stories_to_read(&self, answer: &Answer) -> Vec<String> {
        let placed: HashSet<&str> = self
            .latest_of(answer)
            .filter(|shown| matches!(shown.kin, Kin::Of(_) | Kin::Alone))
            .map(|shown| shown.row.key.as_str())
            .collect();
        let mut parents: Vec<String> = Vec::new();
        for shown in self.latest_of(answer) {
            if let Kin::SubTask(parent) = &shown.kin
                && !placed.contains(parent.as_str())
                && !parents.contains(parent)
                && self.due(shown)
            {
                parents.push(parent.clone());
            }
        }
        parents
    }

    fn advance(&mut self) -> Vec<Step> {
        let mut steps = Vec::new();
        for at in 0..self.queue.len() {
            let Some(waiting) = self
                .queue
                .get(at)
                .filter(|waiting| waiting.phase == Phase::Fresh)
            else {
                continue;
            };
            let (id, asked) = (waiting.id, self.stories_to_read(&waiting.answer));
            let phase = if asked.is_empty() {
                Phase::Ready {
                    left_out: HashSet::new(),
                }
            } else {
                steps.push(Step::ReadStories {
                    answer: id,
                    keys: asked.clone(),
                });
                Phase::Reading { asked }
            };
            if let Some(waiting) = self.queue.get_mut(at) {
                waiting.phase = phase;
            }
        }
        if self.flying.is_none() {
            while let Some(at) = self
                .queue
                .iter()
                .position(|waiting| matches!(waiting.phase, Phase::Ready { .. }))
            {
                let Some(waiting) = self.queue.remove(at) else {
                    break;
                };
                let (files, items) = self.batch(&waiting);
                if !files.is_empty() {
                    self.flying = Some(items);
                    steps.push(Step::Write { files });
                    break;
                }
            }
        }
        if let Some(lists) = self.index.ranking() {
            steps.push(Step::Rank { lists });
        }
        if self.flying.is_none() && !self.index_refused {
            match self.index.next_write() {
                Some(lines) => {
                    let file = index_file(&lines, &self.site);
                    self.flying = Some(vec![Item::Index { lines }]);
                    steps.push(Step::Write { files: vec![file] });
                }
                None if !self.index.is_due() && self.clears_with_index => {
                    self.failed = false;
                    self.clears_with_index = false;
                }
                None => {}
            }
        }
        steps
    }

    fn story_of(&self, sub_task: &str, parent: &str) -> Option<&Option<String>> {
        let changed = self.changed_at.get(sub_task)?;
        let (read, epic) = self.stories.get(parent)?;
        (read >= changed).then_some(epic)
    }

    fn batch(&self, waiting: &Waiting) -> (Vec<CopyFile>, Vec<Item>) {
        let Phase::Ready { left_out } = &waiting.phase else {
            return (Vec::new(), Vec::new());
        };
        let (mut files, mut items) = (Vec::new(), Vec::new());
        let mut seen = HashSet::new();
        for shown in self.latest_of(&waiting.answer) {
            let key = shown.row.key.as_str();
            if left_out.contains(key) || !seen.insert(key) || !self.due(shown) {
                continue;
            }
            let home = match &shown.kin {
                Kin::Epic | Kin::OpenEpic => Home::Epic,
                Kin::Of(epic) => Home::Story { epic: epic.clone() },
                Kin::SubTask(parent) => match self.story_of(key, parent) {
                    Some(Some(epic)) => Home::Story { epic: epic.clone() },
                    Some(None) => Home::Record,
                    None => continue,
                },
                Kin::Alone => Home::Record,
            };
            let Some(file) =
                issue_file(&shown.row, &home, shown.description.as_deref(), &self.site)
            else {
                continue;
            };
            files.push(file);
            items.push(Item::Issue {
                key: shown.row.key.clone(),
                filed: Filed {
                    updated: shown.row.fields.updated.clone(),
                    title: shown.row.fields.summary.clone(),
                    status: shown.row.fields.status.name.clone(),
                    description: shown.description.clone().filter(|_| described(shown)),
                },
            });
        }
        (files, items)
    }
}

fn described(shown: &Shown) -> bool {
    shown
        .description
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty())
}

#[must_use]
pub fn shown_path(folder: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_rows::row_with;

    #[test]
    fn a_path_under_home_is_shown_from_the_tilde_by_whole_components() {
        let home = Path::new("/home/ana");
        let shown = |folder: &str| shown_path(Path::new(folder), Some(home));

        assert_eq!(shown("/home/ana"), "~");
        assert_eq!(shown("/home/ana/my notes"), "~/my notes");
        assert_eq!(shown("/home/ana-notes"), "/home/ana-notes");
        assert_eq!(shown("/srv/x"), "/srv/x");
        assert_eq!(shown_path(Path::new("/srv/x"), None), "/srv/x");
    }

    const SITE: &str = "https://a.test";

    fn row(key: &str, updated: &str) -> IssueRow {
        let mut row = row_with(key, key, "To Do");
        row.fields.updated = format!("2026-12-0{updated}T10:00:00.000+0000");
        row
    }

    fn of(key: &str, epic: &str, updated: &str) -> Shown {
        Shown {
            row: row(key, updated),
            kin: Kin::Of(epic.to_owned()),
            description: None,
        }
    }

    fn epic(key: &str) -> Shown {
        let mut row = row(key, "1");
        if let Some(kind) = &mut row.fields.issuetype {
            "10000".clone_into(&mut kind.id);
        }
        Shown {
            row,
            kin: Kin::Epic,
            description: None,
        }
    }

    fn sub(key: &str, parent: &str) -> Shown {
        Shown {
            row: row(key, "1"),
            kin: Kin::SubTask(parent.to_owned()),
            description: None,
        }
    }

    fn answer(shown: Vec<Shown>) -> Answer {
        Answer {
            shown,
            epics_view: false,
            epic_types: vec!["10000".to_owned()],
        }
    }

    fn keeping(turned_on: bool) -> Keeping {
        Keeping::new(3, "/notes".into(), SITE.to_owned(), turned_on)
    }

    fn paths(steps: &[Step]) -> Vec<Vec<String>> {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Write { files } => Some(files.iter().map(|file| file.path.clone()).collect()),
                _ => None,
            })
            .collect()
    }

    fn all_written(count: usize) -> Vec<Result<Wrote, CopyError>> {
        vec![Ok(Wrote::Written); count]
    }

    fn refused(path: &str) -> Result<Wrote, CopyError> {
        Err(CopyError::Unwritable {
            path: path.to_owned(),
            reason: "read-only".to_owned(),
        })
    }

    #[test]
    fn an_issue_is_written_once_and_again_only_when_jira_changed_it() {
        let mut keeping = keeping(false);
        let first = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "2")]));
        assert_eq!(paths(&first), [["epics/CASE-9/stories/CASE-1/story.md"]]);
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));

        let same = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "2")]));
        let earlier = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        let changed = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "3")]));

        assert_eq!(paths(&same), Vec::<Vec<String>>::new());
        assert_eq!(paths(&earlier), Vec::<Vec<String>>::new());
        assert_eq!(paths(&changed), [["epics/CASE-9/stories/CASE-1/story.md"]]);
    }

    #[test]
    fn a_description_brought_later_rewrites_the_same_time_once() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));
        let mut opened = of("CASE-1", "CASE-9", "1");
        opened.description = Some("Why".to_owned());

        let first = keeping.shown(answer(vec![opened.clone()]));
        keeping.written(&all_written(1));
        let again = keeping.shown(answer(vec![opened]));

        assert_eq!(paths(&first), [["epics/CASE-9/stories/CASE-1/story.md"]]);
        assert!(
            paths(&again)
                .iter()
                .all(|files| !files[0].contains("story"))
        );
    }

    fn settled(keeping: &mut Keeping, shown: Shown) -> Vec<Vec<String>> {
        let steps = keeping.shown(answer(vec![shown]));
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));
        paths(&steps)
    }

    #[test]
    fn new_words_at_a_written_time_are_written_again() {
        let mut keeping = keeping(false);
        let first = of("CASE-1", "CASE-9", "1");
        let mut renamed = first.clone();
        "Renamed".clone_into(&mut renamed.row.fields.summary);
        let mut moved = renamed.clone();
        "Done".clone_into(&mut moved.row.fields.status.name);
        let story = [["epics/CASE-9/stories/CASE-1/story.md"]];
        settled(&mut keeping, first);

        assert_eq!(settled(&mut keeping, renamed), story);
        assert_eq!(settled(&mut keeping, moved.clone()), story);
        assert_eq!(settled(&mut keeping, moved), Vec::<Vec<String>>::new());
    }

    fn opened_and_refused(keeping: &mut Keeping) {
        let mut opened = of("CASE-1", "CASE-9", "1");
        opened.description = Some("Words".to_owned());
        keeping.shown(answer(vec![opened]));
        keeping.written(&[refused("x")]);
        keeping.written(&all_written(1));
    }

    fn text_of(steps: &[Step]) -> String {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Write { files } => Some(files[0].text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_refused_description_is_written_at_the_next_answer_of_its_issue() {
        for listed_first in [true, false] {
            let mut keeping = keeping(false);
            if listed_first {
                settled(&mut keeping, of("CASE-1", "CASE-9", "1"));
            }
            opened_and_refused(&mut keeping);

            let retry = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));

            assert!(text_of(&retry).contains("Words"), "{listed_first}");
            keeping.written(&all_written(1));
            keeping.written(&all_written(1));
            let after = settled(&mut keeping, of("CASE-1", "CASE-9", "1"));
            assert_eq!(after, Vec::<Vec<String>>::new(), "{listed_first}");
        }
    }

    #[test]
    fn a_refused_description_is_dropped_when_jira_changed_the_issue() {
        let mut keeping = keeping(false);
        opened_and_refused(&mut keeping);

        let changed = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "2")]));

        assert!(!text_of(&changed).contains("Words"));
        assert_ne!(text_of(&changed), "");
    }

    #[test]
    fn a_list_retitle_at_the_same_time_keeps_a_refused_description() {
        let mut keeping = keeping(false);
        opened_and_refused(&mut keeping);
        let mut retitled = of("CASE-1", "CASE-9", "1");
        "Renamed".clone_into(&mut retitled.row.fields.summary);

        let retry = keeping.shown(answer(vec![retitled]));

        assert!(text_of(&retry).contains("Renamed"));
        assert!(text_of(&retry).contains("Words"));
    }

    #[test]
    fn a_waiting_answer_is_written_with_the_newest_words_and_description() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-2", "CASE-9", "1")]));
        let mut older = of("CASE-1", "CASE-9", "1");
        older.description = Some("Old words".to_owned());
        keeping.shown(answer(vec![older]));
        let mut newer = of("CASE-1", "CASE-9", "2");
        "Renamed".clone_into(&mut newer.row.fields.summary);
        newer.description = Some("New words".to_owned());
        keeping.shown(answer(vec![newer]));

        let next = keeping.written(&all_written(1));

        assert!(text_of(&next).contains("Renamed"), "{next:?}");
        assert!(text_of(&next).contains("New words"), "{next:?}");
        let retry = keeping.written(&[refused("x")]);
        assert!(text_of(&retry).contains("New words"), "{retry:?}");
    }

    #[test]
    fn a_story_read_that_answers_late_leaves_the_parent_under_its_newer_epic() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![sub("CASE-7", "CASE-5")]));
        keeping.shown(answer(vec![of("CASE-5", "CASE-9", "2")]));
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));

        let late = HashMap::from([("CASE-5".to_owned(), Some("CASE-1".to_owned()))]);
        let next = keeping.stories_read(1, Some(late));

        assert_eq!(paths(&next)[0], ["epics/CASE-9/stories/CASE-7/story.md"]);
    }

    #[test]
    fn a_waiting_answer_leaves_a_newer_sub_task_to_the_story_read_after_it() {
        let under = |epic: &str| HashMap::from([("CASE-5".to_owned(), Some(epic.to_owned()))]);
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-2", "CASE-9", "1")]));
        keeping.shown(answer(vec![sub("CASE-7", "CASE-5")]));
        keeping.stories_read(2, Some(under("CASE-1")));
        let mut changed = sub("CASE-7", "CASE-5");
        changed.row = row("CASE-7", "3");
        keeping.shown(answer(vec![changed]));

        let mut before = paths(&keeping.written(&all_written(1)));
        before.extend(paths(&keeping.written(&all_written(1))));
        let after = paths(&keeping.stories_read(3, Some(under("CASE-3"))));

        let filed = |paths: &[Vec<String>]| -> Vec<String> {
            let all = paths.iter().flatten();
            all.filter(|path| path.contains("CASE-7"))
                .cloned()
                .collect()
        };
        assert_eq!(filed(&before), Vec::<String>::new());
        assert_eq!(filed(&after), ["epics/CASE-3/stories/CASE-7/story.md"]);
    }

    #[test]
    fn a_story_read_overtaken_by_a_later_one_leaves_the_parent_under_its_epic() {
        let under = |epic: &str| HashMap::from([("CASE-5".to_owned(), Some(epic.to_owned()))]);
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![sub("CASE-7", "CASE-5")]));
        keeping.shown(answer(vec![sub("CASE-8", "CASE-5")]));
        keeping.stories_read(2, Some(under("CASE-3")));
        keeping.stories_read(1, Some(under("CASE-1")));

        let next = paths(&keeping.written(&all_written(1)));

        let filed: Vec<_> = next.iter().flatten().collect();
        assert!(
            filed.contains(&&"epics/CASE-3/stories/CASE-7/story.md".to_owned()),
            "{filed:?}"
        );
    }

    #[test]
    fn a_new_description_at_a_written_time_is_written() {
        let mut keeping = keeping(false);
        let mut opened = of("CASE-1", "CASE-9", "1");
        opened.description = Some("Old".to_owned());
        let mut again = opened.clone();
        again.description = Some("New".to_owned());
        settled(&mut keeping, opened);

        let asks = keeping.shown(answer(vec![again]));

        assert!(text_of(&asks).contains("New"));
    }

    #[test]
    fn only_a_written_file_is_remembered() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![
            of("CASE-1", "CASE-9", "1"),
            of("CASE-2", "CASE-9", "1"),
        ]));
        keeping.written(&[Ok(Wrote::Skipped), refused("x")]);

        let again = keeping.shown(answer(vec![
            of("CASE-1", "CASE-9", "1"),
            of("CASE-2", "CASE-9", "1"),
        ]));

        assert_eq!(
            paths(&again)[0],
            [
                "epics/CASE-9/stories/CASE-1/story.md",
                "epics/CASE-9/stories/CASE-2/story.md"
            ]
        );
    }

    #[test]
    fn one_write_is_in_flight_and_the_next_answer_waits_for_it() {
        let mut keeping = keeping(false);
        let first = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        let second = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "2")]));

        assert_eq!(paths(&first).len(), 1);
        assert_eq!(paths(&second), Vec::<Vec<String>>::new());
        let after = keeping.written(&all_written(1));
        assert_eq!(paths(&after), [["epics/CASE-9/stories/CASE-1/story.md"]]);
    }

    #[test]
    fn a_sub_task_waits_for_its_story_and_ready_answers_pass_it() {
        let mut keeping = keeping(false);
        let waits = keeping.shown(answer(vec![
            sub("CASE-5", "CASE-2"),
            of("CASE-3", "CASE-9", "1"),
        ]));

        assert_eq!(
            waits,
            [Step::ReadStories {
                answer: 1,
                keys: vec!["CASE-2".to_owned()]
            },]
        );
        let passes = keeping.shown(answer(vec![of("CASE-4", "CASE-9", "1")]));
        assert_eq!(paths(&passes), [["epics/CASE-9/stories/CASE-4/story.md"]]);
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));

        let read = keeping.stories_read(
            1,
            Some(HashMap::from([(
                "CASE-2".to_owned(),
                Some("CASE-8".to_owned()),
            )])),
        );

        assert_eq!(
            paths(&read),
            [[
                "epics/CASE-8/stories/CASE-5/story.md",
                "epics/CASE-9/stories/CASE-3/story.md"
            ]]
        );
    }

    #[test]
    fn a_story_without_an_epic_makes_the_sub_task_a_record() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![sub("CASE-5", "CASE-2")]));

        let read = keeping.stories_read(1, Some(HashMap::from([("CASE-2".to_owned(), None)])));

        assert_eq!(paths(&read), [["backlogs/CASE/task/CASE-5/record.md"]]);
    }

    #[test]
    fn a_story_in_the_same_answer_is_not_read() {
        let mut keeping = keeping(false);

        let steps = keeping.shown(answer(vec![
            sub("CASE-5", "CASE-2"),
            of("CASE-2", "CASE-8", "1"),
        ]));

        assert_eq!(
            paths(&steps),
            [[
                "epics/CASE-8/stories/CASE-5/story.md",
                "epics/CASE-8/stories/CASE-2/story.md"
            ]]
        );
        assert!(
            !steps
                .iter()
                .any(|step| matches!(step, Step::ReadStories { .. }))
        );
    }

    #[test]
    fn a_failed_story_read_leaves_the_sub_tasks_and_writes_the_rest() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![
            sub("CASE-5", "CASE-2"),
            of("CASE-3", "CASE-9", "1"),
        ]));

        let read = keeping.stories_read(1, None);

        assert_eq!(paths(&read), [["epics/CASE-9/stories/CASE-3/story.md"]]);
        keeping.written(&all_written(1));
        let next = keeping.shown(answer(vec![sub("CASE-5", "CASE-2")]));
        assert!(matches!(next[..], [Step::ReadStories { answer: 2, .. }]));
    }

    #[test]
    fn a_changed_sub_task_reads_its_story_again_and_follows_it() {
        let mut keeping = keeping(false);
        let story = |epic: &str| {
            Some(HashMap::from([(
                "CASE-2".to_owned(),
                Some(epic.to_owned()),
            )]))
        };
        keeping.shown(answer(vec![sub("CASE-5", "CASE-2")]));
        keeping.stories_read(1, story("CASE-8"));
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));
        assert_eq!(
            settled(&mut keeping, sub("CASE-5", "CASE-2")),
            Vec::<Vec<String>>::new()
        );
        let mut changed = sub("CASE-5", "CASE-2");
        changed.row = row("CASE-5", "2");

        let asks = keeping.shown(answer(vec![changed.clone()]));

        assert_eq!(
            asks,
            [Step::ReadStories {
                answer: 3,
                keys: vec!["CASE-2".to_owned()]
            }]
        );
        let moved = keeping.stories_read(3, story("CASE-7"));
        assert_eq!(paths(&moved), [["epics/CASE-7/stories/CASE-5/story.md"]]);

        keeping.written(&all_written(1));
        keeping.written(&all_written(1));
        changed.row = row("CASE-5", "3");
        keeping.shown(answer(vec![changed]));
        let unread = keeping.stories_read(4, None);
        assert_eq!(paths(&unread), Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_sub_task_shown_again_unchanged_is_written_from_the_story_read_already_asked_for() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![sub("CASE-5", "CASE-2")]));
        keeping.shown(answer(vec![sub("CASE-5", "CASE-2")]));

        let found = HashMap::from([("CASE-2".to_owned(), Some("CASE-8".to_owned()))]);
        let read = keeping.stories_read(1, Some(found));

        assert_eq!(paths(&read), [["epics/CASE-8/stories/CASE-5/story.md"]]);
    }

    #[test]
    fn a_story_the_read_leaves_out_leaves_its_sub_task_out() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![
            sub("CASE-5", "CASE-2"),
            sub("CASE-6", "CASE-3"),
        ]));

        let read = keeping.stories_read(
            1,
            Some(HashMap::from([(
                "CASE-3".to_owned(),
                Some("CASE-8".to_owned()),
            )])),
        );

        assert_eq!(paths(&read), [["epics/CASE-8/stories/CASE-6/story.md"]]);
    }

    #[test]
    fn the_first_write_of_a_launch_owes_the_index_with_only_its_epics() {
        let mut keeping = keeping(false);
        let first = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        assert_eq!(paths(&first).len(), 1);

        let after = keeping.written(&all_written(1));

        assert_eq!(paths(&after), [["epics/index.md"]]);
        let none = keeping.written(&all_written(1));
        assert_eq!(none, Vec::<Step>::new());
        let again = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        assert_eq!(again, Vec::<Step>::new());
    }

    #[test]
    fn a_turn_on_with_nothing_to_write_writes_the_index_alone() {
        let mut keeping = keeping(true);

        let steps = keeping.shown(answer(Vec::new()));

        assert_eq!(paths(&steps), [["epics/index.md"]]);
    }

    #[test]
    fn the_index_follows_its_files_and_its_ranks_and_lists_each_epic_once() {
        let mut keeping = keeping(true);
        let mut epics = answer(vec![epic("CASE-1"), epic("CASE-2")]);
        epics.epics_view = true;

        let steps = keeping.shown(epics);

        assert_eq!(
            paths(&steps),
            [["epics/CASE-1/epic.md", "epics/CASE-2/epic.md"]]
        );
        let rank = steps.iter().find_map(|step| match step {
            Step::Rank { lists } => Some(lists.clone()),
            _ => None,
        });
        assert_eq!(
            rank,
            Some(vec![RankedList {
                project: "CASE".to_owned(),
                type_ids: vec!["10000".to_owned()],
                keys: vec!["CASE-1".to_owned(), "CASE-2".to_owned()],
            }])
        );
        assert_eq!(keeping.written(&all_written(2)), Vec::<Step>::new());

        let index = keeping.ranked(Some(vec!["CASE-2".to_owned(), "CASE-1".to_owned()]));

        let Some(Step::Write { files }) = index.first() else {
            panic!("{index:?}");
        };
        assert_eq!(files[0].path, "epics/index.md");
        assert!(files[0].text.find("CASE-2").unwrap() < files[0].text.find("CASE-1").unwrap());
    }

    #[test]
    fn a_failed_rank_read_toasts_for_the_turn_on_index_and_still_writes_it() {
        let mut keeping = keeping(true);
        let mut epics = answer(vec![epic("CASE-1"), epic("CASE-2")]);
        epics.epics_view = true;
        keeping.shown(epics);
        keeping.written(&all_written(2));

        let steps = keeping.ranked(None);

        assert_eq!(steps[0], Step::IndexNotRanked);
        assert_eq!(paths(&steps), [["epics/index.md"]]);
    }

    #[test]
    fn a_refused_file_raises_the_failure_and_a_clean_answer_with_a_written_issue_clears_it() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![
            of("CASE-1", "CASE-9", "1"),
            of("CASE-2", "CASE-9", "1"),
        ]));
        let owed = keeping.written(&[Ok(Wrote::Written), refused("x")]);
        assert!(keeping.write_failed());
        assert_eq!(paths(&owed), [["epics/index.md"]]);
        keeping.written(&all_written(1));
        assert!(keeping.write_failed());

        keeping.shown(answer(Vec::new()));
        assert!(keeping.write_failed());
        keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        assert!(keeping.write_failed());

        let retry = keeping.shown(answer(vec![of("CASE-2", "CASE-9", "1")]));
        assert_eq!(paths(&retry), [["epics/CASE-9/stories/CASE-2/story.md"]]);
        keeping.written(&all_written(1));

        assert!(!keeping.write_failed());
    }

    #[test]
    fn a_refused_index_keeps_the_failure_and_is_tried_at_the_next_answer() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        keeping.written(&all_written(1));
        let again = keeping.written(&[refused("epics/index.md")]);
        assert!(keeping.write_failed());
        assert_eq!(again, Vec::<Step>::new());

        let next = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));

        assert_eq!(paths(&next), [["epics/index.md"]]);
        keeping.written(&all_written(1));
        assert!(keeping.write_failed());
    }

    #[test]
    fn a_missing_outcome_counts_as_refused() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));

        keeping.written(&[]);

        assert!(keeping.write_failed());
    }

    #[test]
    fn an_answer_for_an_earlier_session_is_dropped() {
        let mut copy = KeptCopy::Off;
        assert!(copy.press(1));
        assert!(!copy.press(1));

        assert_eq!(copy.picked(Some(2), Some("/notes".into())), Picked::Dropped);
        assert_eq!(copy, KeptCopy::Off);
    }
}
