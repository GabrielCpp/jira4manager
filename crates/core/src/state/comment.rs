use std::collections::HashSet;

use adf::{DescriptionView, to_view};
use jira_api::{Comment, CommentPage, parse_jira_time};

use crate::copy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentEntry {
    pub id: String,
    pub author: String,
    pub initial: String,
    pub created: Option<i64>,
    pub edited: bool,
    pub body: DescriptionView,
}

impl CommentEntry {
    #[must_use]
    pub fn read(comment: &Comment) -> Self {
        let name = comment
            .author
            .as_ref()
            .and_then(|author| author.display_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(copy::UNKNOWN_USER);
        let initial = name
            .chars()
            .next()
            .map(|first| first.to_uppercase().collect())
            .unwrap_or_default();
        let edited = match (&comment.created, &comment.updated) {
            (Some(created), Some(updated)) => created != updated,
            _ => false,
        };
        Self {
            id: comment.id.clone(),
            author: name.to_owned(),
            initial,
            created: comment.created.as_deref().and_then(parse_jira_time),
            edited,
            body: to_view(comment.body.as_ref()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentList {
    pub total: u32,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsState {
    Loading,
    Empty,
    Listed { total: u32, rows: Vec<CommentEntry> },
    Failed(String),
}

impl CommentsState {
    #[must_use]
    pub fn from_list(list: &CommentList) -> Self {
        if list.comments.is_empty() {
            return Self::Empty;
        }
        Self::Listed {
            total: list.total,
            rows: list.comments.iter().map(CommentEntry::read).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comments {
    pub asked: u64,
    pub state: CommentsState,
}

impl Comments {
    #[must_use]
    pub fn loading(asked: u64) -> Self {
        Self {
            asked,
            state: CommentsState::Loading,
        }
    }
}

#[derive(Debug, Default)]
pub struct CommentGather {
    received: u32,
    total: u32,
    seen: HashSet<String>,
    comments: Vec<Comment>,
}

impl CommentGather {
    pub fn take(&mut self, page: CommentPage) -> Option<u32> {
        self.total = page.total;
        let empty = page.comments.is_empty();
        let count = u32::try_from(page.comments.len()).unwrap_or(u32::MAX);
        self.received = self.received.saturating_add(count);
        for comment in page.comments {
            if comment.id.is_empty() || self.seen.insert(comment.id.clone()) {
                self.comments.push(comment);
            }
        }
        (!empty && self.received < self.total).then_some(self.received)
    }

    #[must_use]
    pub fn finish(self) -> CommentList {
        CommentList {
            total: self.total,
            comments: self.comments,
        }
    }
}

#[cfg(test)]
mod tests {
    use jira_api::CommentAuthor;
    use serde_json::json;

    use super::*;

    fn comment(id: &str, name: Option<&str>) -> Comment {
        Comment {
            id: id.to_owned(),
            author: Some(CommentAuthor {
                account_id: Some("a".to_owned()),
                display_name: name.map(str::to_owned),
            }),
            body: Some(json!({"type": "doc", "version": 1, "content": [
                {"type": "paragraph", "content": [{"type": "text", "text": id}]}
            ]})),
            created: Some("2026-11-18T09:15:00.000+0000".to_owned()),
            updated: Some("2026-11-18T09:15:00.000+0000".to_owned()),
        }
    }

    fn page(start: u32, total: u32, ids: &[&str]) -> CommentPage {
        CommentPage {
            start_at: start,
            max_results: 100,
            total,
            comments: ids.iter().map(|id| comment(id, Some("Ana"))).collect(),
        }
    }

    fn numbered(first: u32, last: u32) -> Vec<String> {
        (first..=last).map(|number| number.to_string()).collect()
    }

    fn page_of(start: u32, total: u32, first: u32, last: u32) -> CommentPage {
        let ids = numbered(first, last);
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        page(start, total, &refs)
    }

    #[test]
    fn a_page_holding_every_comment_ends_the_read_and_asks_for_no_more() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page(0, 3, &["1", "2", "3"])), None);
        assert_eq!(gather.finish().comments.len(), 3);
    }

    #[test]
    fn an_empty_issue_ends_at_the_first_page_with_a_total_of_zero() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page(0, 0, &[])), None);
        let list = gather.finish();
        assert_eq!((list.total, list.comments.len()), (0, 0));
        assert_eq!(CommentsState::from_list(&list), CommentsState::Empty);
    }

    #[test]
    fn a_hundred_and_one_comments_ask_again_from_the_place_after_the_hundred_held() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page_of(0, 101, 1, 100)), Some(100));
        assert_eq!(gather.take(page_of(100, 101, 101, 101)), None);
        let ids: Vec<String> = gather.finish().comments.into_iter().map(|c| c.id).collect();
        assert_eq!(ids, numbered(1, 101));
    }

    #[test]
    fn exactly_a_hundred_comments_end_the_read_on_the_first_page() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page_of(0, 100, 1, 100)), None);
    }

    #[test]
    fn an_empty_page_ends_a_read_whose_total_is_above_what_arrived() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page(0, 5, &["1", "2"])), Some(2));
        assert_eq!(gather.take(page(2, 5, &[])), None);
        let list = gather.finish();
        assert_eq!((list.total, list.comments.len()), (5, 2));
    }

    #[test]
    fn a_comment_repeated_between_pages_is_kept_once_at_its_first_place_under_the_latest_total() {
        let mut gather = CommentGather::default();

        assert_eq!(gather.take(page(0, 4, &["1", "2"])), Some(2));
        assert_eq!(gather.take(page(2, 5, &["2", "3", "4"])), None);
        let list = gather.finish();
        let ids: Vec<&str> = list.comments.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3", "4"]);
        assert_eq!(list.total, 5);
    }

    #[test]
    fn the_author_reads_as_the_name_or_unknown_user_with_the_first_letter_uppercased() {
        let named = CommentEntry::read(&comment("1", Some("ana Ruiz")));
        assert_eq!(
            (named.author.as_str(), named.initial.as_str()),
            ("ana Ruiz", "A")
        );
        for name in [None, Some(""), Some("   ")] {
            let unknown = CommentEntry::read(&comment("1", name));
            assert_eq!(
                (unknown.author.as_str(), unknown.initial.as_str()),
                (copy::UNKNOWN_USER, "U")
            );
        }
        let mut nobody = comment("1", Some("x"));
        nobody.author = None;
        assert_eq!(CommentEntry::read(&nobody).author, copy::UNKNOWN_USER);
    }

    #[test]
    fn a_comment_is_edited_only_when_both_times_are_there_and_differ() {
        let mut held = comment("1", Some("Ana"));
        assert!(!CommentEntry::read(&held).edited);
        held.updated = Some("2026-11-18T10:00:00.000+0000".to_owned());
        assert!(CommentEntry::read(&held).edited);
        held.updated = Some("2026-11-17T10:00:00.000+0000".to_owned());
        assert!(CommentEntry::read(&held).edited);
        held.updated = None;
        assert!(!CommentEntry::read(&held).edited);
    }

    #[test]
    fn the_time_comes_from_created_alone_and_is_absent_when_unreadable() {
        let mut held = comment("1", Some("Ana"));
        let created = parse_jira_time("2026-11-18T09:15:00.000+0000");
        assert!(created.is_some());
        assert_eq!(CommentEntry::read(&held).created, created);
        held.created = Some("yesterday".to_owned());
        assert_eq!(CommentEntry::read(&held).created, None);
        held.created = None;
        assert_eq!(CommentEntry::read(&held).created, None);
    }

    #[test]
    fn a_body_with_no_document_reads_as_an_empty_view() {
        let mut held = comment("1", Some("Ana"));
        held.body = None;
        assert_eq!(CommentEntry::read(&held).body, DescriptionView::Empty);
        held.body = Some(json!({"type": "doc", "version": 1}));
        assert_eq!(CommentEntry::read(&held).body, DescriptionView::Empty);
        held.body = Some(json!({"type": "doc", "version": 1, "content": []}));
        assert_eq!(CommentEntry::read(&held).body, DescriptionView::Empty);
    }

    #[test]
    fn a_list_with_one_comment_is_listed_under_the_total_jira_gave() {
        let list = CommentList {
            total: 4,
            comments: vec![comment("1", Some("Ana"))],
        };

        let CommentsState::Listed { total, rows } = CommentsState::from_list(&list) else {
            panic!("expected a listed state");
        };
        assert_eq!((total, rows.len()), (4, 1));
    }
}
