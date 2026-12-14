use super::{Cmd, PageQuery};
use crate::copy;
use crate::snapshot::{Added, ListEnd, ListEndView, ListId};
use crate::state::kept_list::KeptList;
use crate::state::paged_list::{Ask, Phase};

pub(super) fn end_view<Q>(list: ListId, kept: &KeptList<Q>) -> Option<ListEndView> {
    if kept.restart.is_some() {
        return None;
    }
    let shown = &kept.shown;
    let rows = shown.rows.len();
    let end = match &shown.phase {
        Phase::Running { .. } if rows == 0 || shown.awaits_first_page() => ListEnd::Loading,
        Phase::Running { .. } => ListEnd::More {
            line: copy::cut_off_line(rows),
            name: copy::LOADING.to_owned(),
            busy: true,
        },
        Phase::CutOff { .. } => ListEnd::More {
            line: copy::cut_off_line(rows),
            name: copy::load_more_name(rows),
            busy: false,
        },
        Phase::PageFailed { .. } => ListEnd::PageFailed {
            line: copy::page_failed_line(rows),
            name: copy::TRY_AGAIN.to_owned(),
        },
        Phase::FailedEmpty { line } => match list {
            ListId::Issues(_) => ListEnd::Unreadable {
                line: line.clone(),
                name: copy::TRY_AGAIN.to_owned(),
            },
            ListId::Epics(_) | ListId::Children => ListEnd::PageFailed {
                line: copy::page_failed_line(0),
                name: copy::TRY_AGAIN.to_owned(),
            },
        },
        Phase::Whole => return None,
    };
    Some(ListEndView { list, end })
}

pub(super) fn added<Q>(list: ListId, kept: &KeptList<Q>) -> Option<Added> {
    if kept.restart.is_some() || !kept.shown.is_whole() {
        return None;
    }
    kept.shown.added().map(|key| Added {
        list,
        key: key.to_owned(),
    })
}

pub(super) fn page_cmds(
    (epoch, project): (u64, &str),
    list: ListId,
    asked: u64,
    asks: Vec<Ask>,
    query_of: impl Fn(u64) -> Option<PageQuery>,
) -> Vec<Cmd> {
    asks.into_iter()
        .filter_map(|ask| {
            Some(Cmd::ListPage {
                epoch,
                project: project.to_owned(),
                list,
                generation: ask.generation,
                asked,
                query: query_of(ask.generation)?,
                token: ask.token,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jql::ListQuery;
    use crate::state::groups::ListKind;
    use crate::state::issue_filter::IssueFilter;
    use crate::test_rows::to_do_rows;

    fn query() -> ListQuery {
        ListQuery::of(
            ListKind::Done,
            "ACME",
            &["1".to_owned()],
            &IssueFilter::default(),
        )
    }

    #[test]
    fn a_list_holding_only_local_rows_reads_loading_until_its_first_page_lands() {
        let (mut kept, _) = KeptList::started(query(), 1);
        let row = to_do_rows(0, 1).remove(0);
        kept.append_local(&row, None);

        let end = end_view(ListId::Epics(ListKind::Done), &kept).map(|view| view.end);

        assert_eq!(end, Some(ListEnd::Loading));
    }

    #[test]
    fn a_list_whose_first_page_landed_and_runs_on_reads_busy() {
        let (mut kept, _) = KeptList::started(query(), 1);
        kept.page(1, None, Ok((to_do_rows(0, 100), Some("t".to_owned()))));

        let end = end_view(ListId::Epics(ListKind::Done), &kept).map(|view| view.end);

        assert!(matches!(end, Some(ListEnd::More { busy: true, .. })));
    }
}
