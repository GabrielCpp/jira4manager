use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use jira_api::{IssueRow, parse_jira_millis};

use crate::copy_folder::{CopyError, CopyFile, Verdict, Wrote};
use crate::state::copy_file::{Home, IndexLine, index_file, issue_file, same_site};
use crate::state::copy_index::{CopyIndex, RankedList};
use crate::state::navigation::project_of;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum KeptCopy {
    #[default]
    Off,
    Choosing {
        epoch: u64,
        pick: u64,
    },
    Judging {
        epoch: u64,
        folder: PathBuf,
    },
    On(Box<Keeping>),
    ChoosingOn {
        epoch: u64,
        pick: u64,
        keeping: Box<Keeping>,
    },
    JudgingOn {
        epoch: u64,
        keeping: Box<Keeping>,
        folder: PathBuf,
    },
    Deleting {
        serial: u64,
        folder: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    Judge(PathBuf),
    Cancelled,
    CancelledMove,
    SameFolder,
    Dropped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderJudge {
    SameFolder,
    Verdict(Verdict),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    TurnOn,
    MoveFrom { folder: PathBuf, site: String },
    SameFolder,
    Refused,
    Dropped,
}

impl KeptCopy {
    pub fn press(&mut self, epoch: u64, pick: u64) -> bool {
        match self {
            Self::Off => {
                *self = Self::Choosing { epoch, pick };
                true
            }
            Self::Choosing { .. }
            | Self::Judging { .. }
            | Self::On(_)
            | Self::ChoosingOn { .. }
            | Self::JudgingOn { .. }
            | Self::Deleting { .. } => false,
        }
    }

    fn transition_from_on<T>(&mut self, next: impl FnOnce(Box<Keeping>) -> (Self, T)) -> Option<T> {
        match std::mem::take(self) {
            Self::On(keeping) => {
                let (state, output) = next(keeping);
                *self = state;
                Some(output)
            }
            other @ (Self::Off
            | Self::Choosing { .. }
            | Self::Judging { .. }
            | Self::ChoosingOn { .. }
            | Self::JudgingOn { .. }
            | Self::Deleting { .. }) => {
                *self = other;
                None
            }
        }
    }

    pub fn choose_folder(&mut self, epoch: u64, pick: u64) -> bool {
        self.transition_from_on(|keeping| {
            (
                Self::ChoosingOn {
                    epoch,
                    pick,
                    keeping,
                },
                (),
            )
        })
        .is_some()
    }

    fn into_deleting(keeping: &Keeping, serial: u64) -> (Self, (PathBuf, String)) {
        let folder = keeping.folder().to_path_buf();
        let site = keeping.site().to_owned();
        (
            Self::Deleting {
                serial,
                folder: folder.clone(),
            },
            (folder, site),
        )
    }

    pub fn turn_off(&mut self, serial: u64) -> Option<(PathBuf, String)> {
        self.transition_from_on(|keeping| Self::into_deleting(&keeping, serial))
    }

    pub fn turn_off_for_sign_out(&mut self, serial: u64) -> Option<(PathBuf, String)> {
        match std::mem::take(self) {
            Self::On(keeping)
            | Self::ChoosingOn { keeping, .. }
            | Self::JudgingOn { keeping, .. } => {
                let (state, out) = Self::into_deleting(&keeping, serial);
                *self = state;
                Some(out)
            }
            other @ (Self::Off
            | Self::Choosing { .. }
            | Self::Judging { .. }
            | Self::Deleting { .. }) => {
                *self = other;
                None
            }
        }
    }

    pub fn turn_off_keeping_files(&mut self) {
        if self.deleting_state().is_none() {
            *self = Self::Off;
        }
    }

    fn deleting_state(&self) -> Option<(u64, &Path)> {
        match self {
            Self::Deleting { serial, folder } => Some((*serial, folder.as_path())),
            Self::Off
            | Self::Choosing { .. }
            | Self::Judging { .. }
            | Self::On(_)
            | Self::ChoosingOn { .. }
            | Self::JudgingOn { .. } => None,
        }
    }

    pub fn deleted(&mut self, serial: u64) -> bool {
        if self
            .deleting_state()
            .is_some_and(|(current, _)| current == serial)
        {
            *self = Self::Off;
            return true;
        }
        false
    }

    #[must_use]
    pub fn deleting_folder(&self) -> Option<&Path> {
        self.deleting_state().map(|(_, folder)| folder)
    }

    pub fn picked(&mut self, live: Option<u64>, pick: u64, folder: Option<PathBuf>) -> Picked {
        match std::mem::take(self) {
            Self::Choosing {
                epoch,
                pick: expected,
            } => {
                if pick != expected {
                    *self = Self::Choosing {
                        epoch,
                        pick: expected,
                    };
                    return Picked::Dropped;
                }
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
            Self::ChoosingOn {
                epoch,
                pick: expected,
                keeping,
            } => {
                if pick != expected {
                    *self = Self::ChoosingOn {
                        epoch,
                        pick: expected,
                        keeping,
                    };
                    return Picked::Dropped;
                }
                if live != Some(epoch) {
                    *self = Self::On(keeping);
                    return Picked::Dropped;
                }
                let Some(folder) = folder else {
                    *self = Self::On(keeping);
                    return Picked::CancelledMove;
                };
                if folder == keeping.folder() {
                    *self = Self::On(keeping);
                    return Picked::SameFolder;
                }
                *self = Self::JudgingOn {
                    epoch,
                    keeping,
                    folder: folder.clone(),
                };
                Picked::Judge(folder)
            }
            other @ (Self::Off
            | Self::Judging { .. }
            | Self::On(_)
            | Self::JudgingOn { .. }
            | Self::Deleting { .. }) => {
                *self = other;
                Picked::Dropped
            }
        }
    }

    pub fn judged(
        &mut self,
        live: Option<u64>,
        epoch: u64,
        folder: &Path,
        outcome: FolderJudge,
    ) -> Judged {
        match std::mem::take(self) {
            Self::Judging {
                epoch: asked,
                folder: judged,
            } => {
                if asked != epoch || judged != folder {
                    *self = Self::Judging {
                        epoch: asked,
                        folder: judged,
                    };
                    return Judged::Dropped;
                }
                if live != Some(asked) {
                    return Judged::Dropped;
                }
                match outcome {
                    FolderJudge::Verdict(Verdict::Accepted) => Judged::TurnOn,
                    FolderJudge::Verdict(Verdict::Refused) => Judged::Refused,
                    FolderJudge::SameFolder => Judged::Dropped,
                }
            }
            Self::JudgingOn {
                epoch: asked,
                keeping,
                folder: judged,
            } => {
                if asked != epoch || judged != folder {
                    *self = Self::JudgingOn {
                        epoch: asked,
                        keeping,
                        folder: judged,
                    };
                    return Judged::Dropped;
                }
                if live != Some(asked) {
                    *self = Self::On(keeping);
                    return Judged::Dropped;
                }
                match outcome {
                    FolderJudge::SameFolder => {
                        *self = Self::On(keeping);
                        Judged::SameFolder
                    }
                    FolderJudge::Verdict(Verdict::Accepted) => {
                        let old = keeping.folder().to_path_buf();
                        let site = keeping.site().to_owned();
                        *self = Self::On(keeping);
                        Judged::MoveFrom { folder: old, site }
                    }
                    FolderJudge::Verdict(Verdict::Refused) => {
                        *self = Self::On(keeping);
                        Judged::Refused
                    }
                }
            }
            other @ (Self::Off
            | Self::Choosing { .. }
            | Self::On(_)
            | Self::ChoosingOn { .. }
            | Self::Deleting { .. }) => {
                *self = other;
                Judged::Dropped
            }
        }
    }

    pub fn signed_out(&mut self) {
        *self = match std::mem::take(self) {
            Self::Off | Self::Judging { .. } | Self::Deleting { .. } => Self::Off,
            Self::On(keeping) | Self::JudgingOn { keeping, .. } => Self::On(keeping),
            Self::Choosing { epoch, pick } => Self::Choosing { epoch, pick },
            Self::ChoosingOn {
                epoch,
                pick,
                keeping,
            } => Self::ChoosingOn {
                epoch,
                pick,
                keeping,
            },
        };
    }

    pub fn signed_in(&mut self, site: &str) {
        *self = match std::mem::take(self) {
            Self::On(keeping) | Self::JudgingOn { keeping, .. }
                if same_site(&keeping.site, site) =>
            {
                Self::On(keeping)
            }
            Self::ChoosingOn {
                epoch,
                pick,
                keeping,
            } if same_site(&keeping.site, site) => Self::ChoosingOn {
                epoch,
                pick,
                keeping,
            },
            Self::ChoosingOn { epoch, pick, .. } | Self::Choosing { epoch, pick } => {
                Self::Choosing { epoch, pick }
            }
            Self::Off
            | Self::On(_)
            | Self::Judging { .. }
            | Self::JudgingOn { .. }
            | Self::Deleting { .. } => Self::Off,
        };
    }

    #[must_use]
    pub fn folder_for(&self, site: &str) -> Option<PathBuf> {
        self.keeping()
            .filter(|keeping| same_site(&keeping.site, site))
            .map(|keeping| keeping.folder.clone())
    }
}

macro_rules! keeping_of {
    ($state:expr) => {
        match $state {
            KeptCopy::On(keeping)
            | KeptCopy::ChoosingOn { keeping, .. }
            | KeptCopy::JudgingOn { keeping, .. } => Some(keeping),
            KeptCopy::Off
            | KeptCopy::Choosing { .. }
            | KeptCopy::Judging { .. }
            | KeptCopy::Deleting { .. } => None,
        }
    };
}

impl KeptCopy {
    #[must_use]
    pub fn keeping(&self) -> Option<&Keeping> {
        keeping_of!(self)
    }

    pub fn keeping_mut(&mut self) -> Option<&mut Keeping> {
        keeping_of!(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Filed {
    path: String,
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
pub struct Story {
    pub updated: String,
    pub epic: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub row: IssueRow,
    pub kin: Kin,
    pub description: Option<String>,
    pub parent_as_of: Option<i64>,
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
    placed: HashMap<String, String>,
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

fn later(given: Option<i64>, held: Option<i64>) -> bool {
    given.zip(held).is_some_and(|(given, held)| given > held)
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
            placed: HashMap::new(),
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
        found: Option<HashMap<String, Story>>,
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
        for (parent, read) in found.into_iter().flatten() {
            let epic = self.epic_of_story(&parent, read);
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
            let kin = self.latest.get(key).map_or(&shown.kin, |held| &held.kin);
            match kin {
                Kin::Of(epic) => {
                    self.index.forget(key);
                    self.stories
                        .insert(key.to_owned(), (self.asked, Some(epic.clone())));
                }
                Kin::Alone => {
                    self.index.forget(key);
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
                Kin::SubTask(_) => self.index.forget(key),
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
            if later(parse_jira_millis(held_at), parse_jira_millis(given_at)) {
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

    fn due(&self, shown: &Shown, path: &str) -> bool {
        let fields = &shown.row.fields;
        self.written.get(&shown.row.key).is_none_or(|filed| {
            filed.path != path
                || filed.title != fields.summary
                || filed.status != fields.status.name
                || !same_time(&fields.updated, &filed.updated)
                || (described(shown) && filed.description != shown.description)
        })
    }

    fn epic_of_story(&self, story: &str, read: Story) -> Option<String> {
        let Some(held) = self.latest.get(story) else {
            return read.epic;
        };
        let held_at = held
            .parent_as_of
            .or_else(|| parse_jira_millis(&held.row.fields.updated));
        let read_later = later(parse_jira_millis(&read.updated), held_at);
        match &held.kin {
            Kin::Of(epic) if !read_later => Some(epic.clone()),
            Kin::Alone if !read_later => None,
            Kin::Of(_) | Kin::Alone | Kin::Epic | Kin::OpenEpic | Kin::SubTask(_) => read.epic,
        }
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

    fn brought(&self, waiting: &Waiting, held: &Shown) -> bool {
        std::iter::once(waiting)
            .chain(&self.queue)
            .flat_map(|waiting| &waiting.answer.shown)
            .any(|given| {
                given.row.key == held.row.key
                    && described(given)
                    && same_time(&given.row.fields.updated, &held.row.fields.updated)
            })
    }

    fn batch(&mut self, waiting: &Waiting) -> (Vec<CopyFile>, Vec<Item>) {
        let Phase::Ready { left_out } = &waiting.phase else {
            return (Vec::new(), Vec::new());
        };
        let (mut files, mut items) = (Vec::new(), Vec::new());
        let mut seen = HashSet::new();
        let held: Vec<Shown> = self.latest_of(&waiting.answer).cloned().collect();
        for mut shown in held {
            let key = shown.row.key.as_str();
            if left_out.contains(key) || !seen.insert(key.to_owned()) {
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
            let Some(mut file) =
                issue_file(&shown.row, &home, shown.description.as_deref(), &self.site)
            else {
                continue;
            };
            let moved = self
                .placed
                .insert(key.to_owned(), file.path.clone())
                .is_some_and(|path| path != file.path);
            if moved && described(&shown) && !self.brought(waiting, &shown) {
                shown.description = None;
                if let Some(latest) = self.latest.get_mut(key) {
                    latest.description = None;
                }
                let Some(bare) = issue_file(&shown.row, &home, None, &self.site) else {
                    continue;
                };
                file = bare;
            }
            if !self.due(&shown, &file.path) {
                continue;
            }
            items.push(Item::Issue {
                key: shown.row.key.clone(),
                filed: Filed {
                    path: file.path.clone(),
                    updated: shown.row.fields.updated.clone(),
                    title: shown.row.fields.summary.clone(),
                    status: shown.row.fields.status.name.clone(),
                    description: shown.description.clone().filter(|_| described(&shown)),
                },
            });
            files.push(file);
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
        assert_eq!(shown("/home/ana/my notes/jira"), "~/my notes/jira");
        assert_eq!(shown("/home/ana-notes/work"), "/home/ana-notes/work");
        assert_eq!(shown("/srv/copy"), "/srv/copy");
        assert_eq!(shown_path(Path::new("/srv/copy"), None), "/srv/copy");
        assert_eq!(
            crate::copy::copy_not_deleted(1, &shown("/home/ana")),
            "1 file of the copy in ~ couldn't be deleted. Delete them from the folder."
        );
        assert_eq!(
            crate::copy::copy_not_deleted(3, &shown("/home/ana/my notes/jira")),
            "3 files of the copy in ~/my notes/jira couldn't be deleted. Delete them from the folder."
        );
        assert_eq!(
            crate::copy::pick_an_empty_folder(&shown("/home/ana-notes/work")),
            "Pick an empty folder. /home/ana-notes/work holds files the app did not write."
        );
    }

    #[test]
    fn turning_off_holds_deleting_until_the_matching_serial_answers() {
        let mut state = KeptCopy::On(Box::new(Keeping::new(
            1,
            PathBuf::from("/home/ana/notes"),
            SITE.to_owned(),
            false,
        )));

        assert_eq!(
            state.turn_off(7),
            Some((PathBuf::from("/home/ana/notes"), SITE.to_owned()))
        );
        assert_eq!(state.keeping(), None);
        assert_eq!(state.folder_for(SITE), None);
        assert_eq!(state.deleting_folder(), Some(Path::new("/home/ana/notes")));
        assert!(!state.press(2, 1));
        assert!(!state.choose_folder(2, 2));
        assert_eq!(state.turn_off(8), None);
        assert!(!state.deleted(6));
        assert!(state.deleted(7));
        assert_eq!(state, KeptCopy::Off);
    }

    #[test]
    fn choosing_a_folder_while_on_keeps_the_active_copy_until_the_new_folder_is_accepted() {
        let old = PathBuf::from("/home/ana/a");
        let next = PathBuf::from("/home/ana/b");
        let mut state = KeptCopy::On(Box::new(Keeping::new(
            1,
            old.clone(),
            SITE.to_owned(),
            false,
        )));

        assert!(state.choose_folder(10, 1));
        assert_eq!(state.folder_for(SITE), Some(old.clone()));
        assert_eq!(state.picked(Some(10), 1, None), Picked::CancelledMove);
        assert_eq!(state.folder_for(SITE), Some(old.clone()));

        assert!(state.choose_folder(11, 2));
        assert_eq!(
            state.picked(Some(11), 2, Some(old.clone())),
            Picked::SameFolder
        );
        assert_eq!(state.folder_for(SITE), Some(old.clone()));

        assert!(state.choose_folder(12, 3));
        assert_eq!(
            state.picked(Some(12), 3, Some(next.clone())),
            Picked::Judge(next.clone())
        );
        assert_eq!(state.folder_for(SITE), Some(old.clone()));
        assert_eq!(
            state.judged(Some(12), 12, &next, FolderJudge::Verdict(Verdict::Refused)),
            Judged::Refused
        );
        assert_eq!(state.folder_for(SITE), Some(old.clone()));

        assert!(state.choose_folder(13, 4));
        assert_eq!(
            state.picked(Some(13), 4, Some(next.clone())),
            Picked::Judge(next.clone())
        );
        assert_eq!(
            state.judged(Some(13), 13, &next, FolderJudge::SameFolder),
            Judged::SameFolder
        );
        assert_eq!(state.folder_for(SITE), Some(old.clone()));

        assert!(state.choose_folder(14, 5));
        assert_eq!(
            state.picked(Some(14), 5, Some(next.clone())),
            Picked::Judge(next.clone())
        );
        assert_eq!(
            state.judged(Some(14), 14, &next, FolderJudge::Verdict(Verdict::Accepted)),
            Judged::MoveFrom {
                folder: old,
                site: SITE.to_owned(),
            }
        );
    }

    #[test]
    fn signed_out_and_signed_in_unwind_transient_states_across_sessions() {
        let mut judging = KeptCopy::Off;
        assert!(judging.press(5, 1));
        assert_eq!(
            judging.picked(Some(5), 1, Some(PathBuf::from("/home/ana/a"))),
            Picked::Judge(PathBuf::from("/home/ana/a"))
        );
        judging.signed_out();
        assert_eq!(judging, KeptCopy::Off);

        let mut deleting = KeptCopy::On(Box::new(Keeping::new(
            1,
            PathBuf::from("/home/ana/a"),
            SITE.to_owned(),
            false,
        )));
        assert!(deleting.turn_off(1).is_some());
        deleting.signed_out();
        assert_eq!(deleting, KeptCopy::Off);

        let mut deleting_direct = KeptCopy::On(Box::new(Keeping::new(
            1,
            PathBuf::from("/home/ana/a"),
            SITE.to_owned(),
            false,
        )));
        assert!(deleting_direct.turn_off(1).is_some());
        deleting_direct.signed_in("https://other.test");
        assert_eq!(deleting_direct, KeptCopy::Off);

        let mut choosing_on = KeptCopy::On(Box::new(Keeping::new(
            1,
            PathBuf::from("/home/ana/a"),
            SITE.to_owned(),
            false,
        )));
        assert!(choosing_on.choose_folder(5, 2));
        choosing_on.signed_out();
        assert_eq!(
            choosing_on.folder_for(SITE),
            Some(PathBuf::from("/home/ana/a"))
        );
        assert!(!choosing_on.choose_folder(5, 9));
        choosing_on.signed_in("https://other.test");
        assert_eq!(choosing_on, KeptCopy::Choosing { epoch: 5, pick: 2 });
        assert!(!choosing_on.press(6, 3));
        assert_eq!(
            choosing_on.picked(Some(6), 1, Some(PathBuf::from("/home/ana/stale"))),
            Picked::Dropped
        );
        assert_eq!(choosing_on, KeptCopy::Choosing { epoch: 5, pick: 2 });
        assert_eq!(
            choosing_on.picked(Some(6), 2, Some(PathBuf::from("/home/ana/b"))),
            Picked::Dropped
        );
        assert_eq!(choosing_on, KeptCopy::Off);

        let keeping_a = || Keeping::new(1, PathBuf::from("/home/ana/a"), SITE.to_owned(), false);
        let mut judging_on = KeptCopy::On(Box::new(keeping_a()));
        assert!(judging_on.choose_folder(6, 3));
        assert_eq!(
            judging_on.picked(Some(6), 3, Some(PathBuf::from("/home/ana/b"))),
            Picked::Judge(PathBuf::from("/home/ana/b"))
        );
        judging_on.signed_out();
        assert_eq!(judging_on, KeptCopy::On(Box::new(keeping_a())));
        assert!(judging_on.choose_folder(6, 4));
        assert_eq!(
            judging_on.picked(Some(6), 4, Some(PathBuf::from("/home/ana/b"))),
            Picked::Judge(PathBuf::from("/home/ana/b"))
        );
        judging_on.signed_in(SITE);
        assert_eq!(judging_on, KeptCopy::On(Box::new(keeping_a())));

        let mut judging_on_other = KeptCopy::On(Box::new(keeping_a()));
        assert!(judging_on_other.choose_folder(6, 5));
        assert_eq!(
            judging_on_other.picked(Some(6), 5, Some(PathBuf::from("/home/ana/b"))),
            Picked::Judge(PathBuf::from("/home/ana/b"))
        );
        judging_on_other.signed_in("https://other.test");
        assert_eq!(judging_on_other, KeptCopy::Off);
    }

    #[test]
    fn stale_folder_judged_and_stale_pick_serial_preserve_live_transient_states() {
        let mut off_judge = KeptCopy::Off;
        assert!(off_judge.press(2, 10));
        assert_eq!(
            off_judge.picked(None, 9, Some(PathBuf::from("/stale"))),
            Picked::Dropped
        );
        assert_eq!(off_judge, KeptCopy::Choosing { epoch: 2, pick: 10 });
        assert!(!off_judge.press(3, 11));
        assert_eq!(
            off_judge.picked(Some(3), 9, Some(PathBuf::from("/stale"))),
            Picked::Dropped
        );
        assert_eq!(off_judge, KeptCopy::Choosing { epoch: 2, pick: 10 });
        assert_eq!(
            off_judge.picked(Some(2), 9, Some(PathBuf::from("/stale"))),
            Picked::Dropped
        );
        assert_eq!(
            off_judge.picked(Some(2), 10, Some(PathBuf::from("/live"))),
            Picked::Judge(PathBuf::from("/live"))
        );
        assert_eq!(
            off_judge.judged(
                None,
                1,
                Path::new("/live"),
                FolderJudge::Verdict(Verdict::Refused)
            ),
            Judged::Dropped
        );
        assert_eq!(
            off_judge,
            KeptCopy::Judging {
                epoch: 2,
                folder: PathBuf::from("/live"),
            }
        );
        assert_eq!(
            off_judge.judged(
                Some(2),
                1,
                Path::new("/live"),
                FolderJudge::Verdict(Verdict::Refused)
            ),
            Judged::Dropped
        );
        assert_eq!(
            off_judge.judged(
                Some(2),
                2,
                Path::new("/other"),
                FolderJudge::Verdict(Verdict::Refused)
            ),
            Judged::Dropped
        );
        assert_eq!(
            off_judge.judged(
                Some(2),
                2,
                Path::new("/live"),
                FolderJudge::Verdict(Verdict::Accepted)
            ),
            Judged::TurnOn
        );
    }

    #[test]
    fn stale_replies_while_on_preserve_live_transient_states() {
        let old = PathBuf::from("/home/ana/a");
        let next = PathBuf::from("/home/ana/b");
        let mut on_judge = KeptCopy::On(Box::new(Keeping::new(
            1,
            old.clone(),
            SITE.to_owned(),
            false,
        )));
        assert!(on_judge.choose_folder(2, 11));
        assert_eq!(on_judge.picked(None, 10, None), Picked::Dropped);
        assert!(!on_judge.choose_folder(3, 12));
        assert_eq!(on_judge.picked(Some(3), 10, None), Picked::Dropped);
        assert!(!on_judge.choose_folder(3, 12));
        assert_eq!(on_judge.picked(Some(2), 10, None), Picked::Dropped);
        assert_eq!(
            on_judge.picked(Some(2), 11, Some(next.clone())),
            Picked::Judge(next.clone())
        );
        assert_eq!(
            on_judge.judged(None, 1, &next, FolderJudge::Verdict(Verdict::Refused)),
            Judged::Dropped
        );
        assert_eq!(
            on_judge.judged(Some(2), 1, &next, FolderJudge::Verdict(Verdict::Refused)),
            Judged::Dropped
        );
        assert_eq!(
            on_judge.judged(
                Some(2),
                2,
                Path::new("/other"),
                FolderJudge::Verdict(Verdict::Refused)
            ),
            Judged::Dropped
        );
        assert_eq!(
            on_judge.judged(Some(2), 2, &next, FolderJudge::Verdict(Verdict::Accepted)),
            Judged::MoveFrom {
                folder: old,
                site: SITE.to_owned(),
            }
        );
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
            parent_as_of: None,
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
            parent_as_of: None,
        }
    }

    fn sub(key: &str, parent: &str) -> Shown {
        Shown {
            row: row(key, "1"),
            kin: Kin::SubTask(parent.to_owned()),
            description: None,
            parent_as_of: None,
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

        let late = HashMap::from([("CASE-5".to_owned(), searched("1", Some("CASE-1")))]);
        let next = keeping.stories_read(1, Some(late));

        assert_eq!(paths(&next)[0], ["epics/CASE-9/stories/CASE-7/story.md"]);
    }

    #[test]
    fn a_waiting_answer_leaves_a_newer_sub_task_to_the_story_read_after_it() {
        let under = |epic: &str| HashMap::from([("CASE-5".to_owned(), searched("1", Some(epic)))]);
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
        let under = |epic: &str| HashMap::from([("CASE-5".to_owned(), searched("1", Some(epic)))]);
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
                searched("1", Some("CASE-8")),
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

        let read = keeping.stories_read(
            1,
            Some(HashMap::from([("CASE-2".to_owned(), searched("1", None))])),
        );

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
                searched("1", Some(epic)),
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

        let found = HashMap::from([("CASE-2".to_owned(), searched("1", Some("CASE-8")))]);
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
                searched("1", Some("CASE-8")),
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
    fn an_epic_that_became_another_kind_leaves_the_index_at_its_next_write() {
        for kin in [
            Kin::Of("CASE-2".to_owned()),
            Kin::Alone,
            Kin::SubTask("CASE-7".to_owned()),
        ] {
            let mut keeping = keeping(false);
            keeping.shown(answer(vec![epic("CASE-1"), epic("CASE-2")]));
            keeping.written(&all_written(2));
            keeping.ranked(Some(Vec::new()));
            keeping.written(&all_written(1));
            let became = Shown {
                row: row("CASE-1", "2"),
                kin: kin.clone(),
                description: None,
                parent_as_of: None,
            };

            let mut moved = keeping.shown(answer(vec![became]));
            moved.extend(keeping.written(&all_written(1)));

            assert!(!text_of(&moved).contains("](CASE-"), "{kin:?}");

            let mut later = keeping.shown(answer(vec![epic("CASE-3")]));
            later.extend(keeping.written(&all_written(1)));
            later.extend(keeping.ranked(Some(Vec::new())));
            let index = text_of(&later);

            assert!(index.contains("](CASE-2/epic.md)"), "{kin:?} {index}");
            assert!(index.contains("](CASE-3/epic.md)"), "{kin:?} {index}");
            assert!(!index.contains("](CASE-1/epic.md)"), "{kin:?} {index}");
        }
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
        assert!(copy.press(1, 1));
        assert!(!copy.press(1, 2));

        assert_eq!(
            copy.picked(Some(2), 1, Some("/notes".into())),
            Picked::Dropped
        );
        assert_eq!(copy, KeptCopy::Off);
    }

    fn every_text(steps: &[Step]) -> String {
        steps
            .iter()
            .filter_map(|step| match step {
                Step::Write { files } => Some(files),
                _ => None,
            })
            .flatten()
            .map(|file| file.text.as_str())
            .collect()
    }

    fn described_as(mut shown: Shown, words: &str) -> Shown {
        shown.description = Some(words.to_owned());
        shown
    }

    fn alone(key: &str, updated: &str) -> Shown {
        Shown {
            row: row(key, updated),
            kin: Kin::Alone,
            description: None,
            parent_as_of: None,
        }
    }

    #[test]
    fn an_answer_with_no_description_moves_a_file_without_the_one_read_earlier() {
        for moved in [of("CASE-1", "CASE-8", "1"), alone("CASE-1", "1")] {
            let mut keeping = keeping(false);
            let opened = described_as(of("CASE-1", "CASE-9", "1"), "Words");
            settled(&mut keeping, opened);

            let steps = keeping.shown(answer(vec![moved.clone()]));

            assert_ne!(every_text(&steps), "");
            assert!(!every_text(&steps).contains("Words"), "{steps:?}");
            keeping.written(&all_written(1));
            keeping.written(&all_written(1));
            assert_eq!(settled(&mut keeping, moved), Vec::<Vec<String>>::new());
        }
    }

    #[test]
    fn a_sub_task_moved_with_its_story_leaves_the_description_read_earlier() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![
            of("CASE-1", "CASE-9", "1"),
            described_as(sub("CASE-2", "CASE-1"), "Words"),
        ]));
        keeping.written(&all_written(2));
        keeping.written(&all_written(1));

        let moved = keeping.shown(answer(vec![
            of("CASE-1", "CASE-8", "2"),
            sub("CASE-2", "CASE-1"),
        ]));

        assert!(every_text(&moved).contains("id: CASE-2"), "{moved:?}");
        assert!(!every_text(&moved).contains("Words"), "{moved:?}");
    }

    #[test]
    fn a_move_takes_the_description_of_an_answer_waiting_behind_it() {
        let mut keeping = keeping(false);
        settled(
            &mut keeping,
            described_as(of("CASE-1", "CASE-9", "1"), "Old words"),
        );
        keeping.shown(answer(vec![of("CASE-2", "CASE-9", "1")]));
        keeping.shown(answer(vec![of("CASE-1", "CASE-8", "1")]));
        keeping.shown(answer(vec![described_as(
            of("CASE-1", "CASE-8", "1"),
            "Old words",
        )]));

        let moved = keeping.written(&all_written(1));

        assert!(every_text(&moved).contains("Old words"), "{moved:?}");
    }

    #[test]
    fn a_refused_move_keeps_the_description_its_answer_brought() {
        let mut keeping = keeping(false);
        settled(&mut keeping, of("CASE-1", "CASE-9", "1"));
        keeping.shown(answer(vec![described_as(
            of("CASE-1", "CASE-8", "1"),
            "Words",
        )]));
        keeping.written(&[refused("x")]);
        keeping.written(&all_written(1));

        let retry = keeping.shown(answer(vec![of("CASE-1", "CASE-8", "1")]));

        assert!(every_text(&retry).contains("Words"), "{retry:?}");
    }

    #[test]
    fn a_change_of_place_at_a_written_time_is_written_once() {
        let mut keeping = keeping(false);
        settled(&mut keeping, of("CASE-1", "CASE-9", "1"));

        let moved = settled(&mut keeping, of("CASE-1", "CASE-8", "1"));
        let again = settled(&mut keeping, of("CASE-1", "CASE-8", "1"));

        assert_eq!(moved, [["epics/CASE-8/stories/CASE-1/story.md"]]);
        assert_eq!(again, Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_skipped_issue_is_asked_again_and_nothing_is_said() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));
        keeping.written(&[Ok(Wrote::Skipped)]);
        assert!(!keeping.write_failed());

        let again = keeping.shown(answer(vec![of("CASE-1", "CASE-9", "1")]));

        assert_eq!(paths(&again), [["epics/CASE-9/stories/CASE-1/story.md"]]);
    }

    #[test]
    fn an_older_answer_moves_no_story_and_no_sub_task_back() {
        let mut keeping = keeping(false);
        let both = |epic, time| answer(vec![of("CASE-1", epic, time), sub("CASE-2", "CASE-1")]);
        keeping.shown(both("CASE-8", "3"));
        keeping.written(&all_written(2));
        keeping.written(&all_written(1));

        let late = keeping.shown(both("CASE-9", "2"));

        assert_eq!(paths(&late), Vec::<Vec<String>>::new());
    }

    fn story_of_the_parent(epic: &str) -> HashMap<String, Story> {
        HashMap::from([("CASE-1".to_owned(), searched("1", Some(epic)))])
    }

    fn searched(updated: &str, epic: Option<&str>) -> Story {
        Story {
            updated: row("CASE-1", updated).fields.updated,
            epic: epic.map(str::to_owned),
        }
    }

    fn parent_read_at(mut shown: Shown, n: &str) -> Shown {
        shown.parent_as_of = parse_jira_millis(&searched(n, None).updated);
        shown
    }

    #[test]
    fn a_story_read_no_newer_than_the_story_shown_leaves_the_sub_task_where_it_was_shown() {
        let under_8 = "epics/CASE-8/stories/CASE-2/story.md";
        let loose = "backlogs/CASE/";
        for (held, searched_at, expected) in [
            (of("CASE-1", "CASE-8", "2"), "1", under_8),
            (of("CASE-1", "CASE-8", "2"), "2", under_8),
            (alone("CASE-1", "2"), "1", loose),
            (alone("CASE-1", "2"), "2", loose),
            (
                of("CASE-1", "CASE-8", "2"),
                "3",
                "epics/CASE-9/stories/CASE-2/story.md",
            ),
            (
                parent_read_at(of("CASE-1", "CASE-8", "4"), "2"),
                "2",
                under_8,
            ),
            (
                parent_read_at(of("CASE-1", "CASE-8", "4"), "2"),
                "3",
                "epics/CASE-9/stories/CASE-2/story.md",
            ),
            (parent_read_at(alone("CASE-1", "4"), "2"), "2", loose),
            (
                parent_read_at(alone("CASE-1", "4"), "2"),
                "3",
                "epics/CASE-9/stories/CASE-2/story.md",
            ),
        ] {
            let mut keeping = keeping(false);
            settled(&mut keeping, held);
            keeping.shown(answer(vec![sub("CASE-2", "CASE-1")]));
            let found = searched(searched_at, Some("CASE-9"));

            let filed =
                keeping.stories_read(2, Some(HashMap::from([("CASE-1".to_owned(), found)])));

            let filed = paths(&filed);
            assert!(
                filed[0][0].starts_with(expected),
                "{searched_at}: {filed:?}"
            );
        }
    }

    #[test]
    fn a_written_sub_task_asks_for_its_story_again_and_follows_it() {
        let mut keeping = keeping(false);
        keeping.shown(answer(vec![sub("CASE-2", "CASE-1")]));
        keeping.stories_read(1, Some(story_of_the_parent("CASE-9")));
        keeping.written(&all_written(1));
        keeping.written(&all_written(1));

        let again = keeping.shown(answer(vec![sub("CASE-2", "CASE-1")]));
        let moved = keeping.stories_read(2, Some(story_of_the_parent("CASE-8")));

        assert!(matches!(again[..], [Step::ReadStories { .. }]), "{again:?}");
        assert_eq!(paths(&moved), [["epics/CASE-8/stories/CASE-2/story.md"]]);
    }
}
