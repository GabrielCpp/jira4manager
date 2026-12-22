use super::{Cmd, PageQuery};
use crate::copy::{self, ListPlace};
use crate::snapshot::{Added, ListEnd, ListEndView, ListId};
use crate::state::attach::{AttachPicker, CandidateTypes};
use crate::state::board_query::BoardQuery;
use crate::state::kept_list::KeptList;
use crate::state::paged_list::{Ask, PagedList, Phase};

fn busy(line: String) -> ListEnd {
    ListEnd::More {
        line,
        name: copy::LOADING.to_owned(),
        busy: true,
    }
}

fn page_failed(place: ListPlace<'_>, rows: usize) -> ListEnd {
    ListEnd::PageFailed {
        line: copy::page_failed_line(rows),
        name: copy::try_again_in(place, rows),
    }
}

fn page_end<Q>(shown: &PagedList<Q>, rows: usize, place: ListPlace<'_>) -> Option<ListEnd> {
    Some(match &shown.phase {
        Phase::Running { .. } if rows == 0 || shown.awaits_first_page() => ListEnd::Loading,
        Phase::Running { .. } => busy(copy::cut_off_line(rows)),
        Phase::CutOff { .. } => ListEnd::More {
            line: copy::cut_off_line(rows),
            name: copy::load_more_in(place, rows),
            busy: false,
        },
        Phase::PageFailed { .. } => page_failed(place, rows),
        Phase::FailedEmpty { .. } => page_failed(place, 0),
        Phase::Whole => return None,
    })
}

pub(super) fn end_view<Q>(
    list: ListId,
    place: ListPlace<'_>,
    kept: &KeptList<Q>,
) -> Option<ListEndView> {
    if kept.restart.is_some() {
        return None;
    }
    let shown = &kept.shown;
    let end = match (&shown.phase, list) {
        (Phase::FailedEmpty { line }, ListId::Issues(_)) => ListEnd::Unreadable {
            line: line.clone(),
            name: copy::try_again_in(place, 0),
        },
        _ => page_end(shown, shown.rows.len(), place)?,
    };
    Some(ListEndView { list, end })
}

pub(super) fn board_end(
    list: ListId,
    place: ListPlace<'_>,
    (shown, joined): (usize, usize),
    kept: &KeptList<BoardQuery>,
    dimmed: bool,
) -> Option<ListEndView> {
    let page = &kept.shown;
    let failed = kept.refresh_failed
        || matches!(
            page.phase,
            Phase::PageFailed { .. } | Phase::FailedEmpty { .. }
        );
    let failure = || ListEnd::PageFailed {
        line: copy::page_failed_line(shown),
        name: copy::try_again_in(place, shown),
    };
    let end = if kept.restart.is_some() && !dimmed {
        if failed {
            busy(copy::page_failed_line(shown))
        } else if page.is_whole() {
            return None;
        } else {
            busy(copy::cut_off_line(shown))
        }
    } else if failed {
        failure()
    } else {
        match &page.phase {
            Phase::Running { .. } if page.first_run() || shown == 0 || page.awaits_first_page() => {
                ListEnd::Loading
            }
            Phase::Running { .. } => busy(copy::cut_off_line(shown.saturating_sub(joined))),
            Phase::CutOff { .. } => ListEnd::More {
                line: copy::cut_off_line(shown),
                name: copy::load_more_in(place, shown),
                busy: false,
            },
            Phase::Whole | Phase::PageFailed { .. } | Phase::FailedEmpty { .. } => return None,
        }
    };
    Some(ListEndView { list, end })
}

pub(super) fn candidates_end(picker: &AttachPicker, drawn: usize) -> Option<ListEndView> {
    let list = ListId::AddExisting;
    let place = ListPlace::AddExisting;
    let end = match (&picker.types, &picker.list) {
        (CandidateTypes::Failed, _) => page_failed(place, 0),
        (CandidateTypes::Asking | CandidateTypes::Known(_), None) => ListEnd::Loading,
        (_, Some(kept)) if kept.restart.is_some() && !picker.run.dimmed() => {
            if kept.shown.is_whole() {
                return None;
            }
            busy(copy::cut_off_line(drawn))
        }
        (_, Some(kept)) if kept.refresh_failed => page_failed(place, drawn),
        (_, Some(kept)) => page_end(&kept.shown, drawn, place)?,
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

pub(super) fn added_among<Q>(list: ListId, kept: &KeptList<Q>, drawn: &[&str]) -> Option<Added> {
    if kept.restart.is_some() || !kept.shown.is_whole() {
        return None;
    }
    let first = kept.shown.added()?;
    let rows = kept.shown.rows.rows();
    let from = rows.iter().position(|row| row.key == first)?;
    rows[from..]
        .iter()
        .find(|row| drawn.contains(&row.key.as_str()))
        .map(|row| Added {
            list,
            key: row.key.clone(),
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

        let end = end_view(
            ListId::Epics(ListKind::Done),
            ListPlace::Epics(ListKind::Done),
            &kept,
        )
        .map(|view| view.end);

        assert_eq!(end, Some(ListEnd::Loading));
    }

    #[test]
    fn a_list_whose_first_page_landed_and_runs_on_reads_busy() {
        let (mut kept, _) = KeptList::started(query(), 1);
        kept.page(1, None, Ok((to_do_rows(0, 100), Some("t".to_owned()))));

        let end = end_view(
            ListId::Epics(ListKind::Done),
            ListPlace::Epics(ListKind::Done),
            &kept,
        )
        .map(|view| view.end);

        assert!(matches!(end, Some(ListEnd::More { busy: true, .. })));
    }
}
