use jira_api::{IssueRow, parse_jira_millis};
use serde_json::{Map, Value};

use super::{AppModel, Msg};
use crate::state::detail_pane::{Pane, UPDATED_ID};

type Given<'a> = (&'a str, &'a str);

impl AppModel {
    pub(super) fn learn_jira_times(&mut self, msg: &Msg) {
        let Some((epoch, asked, given)) = times_in(self.pane.as_ref(), msg) else {
            return;
        };
        if !self.in_main(epoch) {
            return;
        }
        for (answered, updated) in given {
            for key in asked.into_iter().chain([answered]) {
                if no_earlier(updated, self.jira_times.get(key).map(String::as_str)) {
                    self.jira_times.insert(key.to_owned(), updated.to_owned());
                }
            }
        }
    }

    pub(super) fn jira_time<'a>(&'a self, row: &'a IssueRow) -> &'a str {
        self.jira_times.get(&row.key).unwrap_or(&row.fields.updated)
    }
}

type Times<'a> = (u64, Option<&'a str>, Vec<Given<'a>>);

fn times_in<'a>(pane: Option<&'a Pane>, msg: &'a Msg) -> Option<Times<'a>> {
    Some(match msg {
        Msg::ListPage { epoch, result, .. } => (*epoch, None, of_rows(&result.as_ref().ok()?.0)),
        Msg::PaletteSearched { epoch, result, .. } => {
            (*epoch, None, of_rows(result.as_ref().ok()?))
        }
        Msg::NewRowRead {
            epoch, key, result, ..
        }
        | Msg::IssueLookedUp {
            epoch, key, result, ..
        }
        | Msg::MembershipRead { epoch, key, result } => {
            let row = result.as_ref().ok()?;
            (*epoch, Some(key), vec![(&row.key, &row.fields.updated)])
        }
        Msg::IssueRead {
            epoch,
            generation,
            result,
        } => {
            let detail = result.as_ref().ok()?;
            let asked = pane
                .filter(|pane| pane.generation == *generation)
                .map(|pane| pane.key.as_str());
            (*epoch, asked, of_fields(&detail.key, &detail.fields.values))
        }
        Msg::ContentRead {
            epoch, key, result, ..
        }
        | Msg::PropertyRead {
            epoch, key, result, ..
        }
        | Msg::RemovalRead { epoch, key, result } => {
            let read = result.as_ref().ok()?;
            (*epoch, Some(key), of_fields(&read.key, &read.fields))
        }
        Msg::TitleRead { epoch, key, result } => {
            let read = result.as_ref().ok()?;
            (*epoch, Some(key), vec![(&read.key, &read.fields.updated)])
        }
        Msg::StatusRead { epoch, key, result } => {
            let read = result.as_ref().ok()?;
            (*epoch, Some(key), vec![(&read.key, &read.fields.updated)])
        }
        Msg::Boot
        | Msg::FolderJudged { .. }
        | Msg::CopyWritten { .. }
        | Msg::EpicsRanked { .. }
        | Msg::Intent(_)
        | Msg::ConfigLoaded(_)
        | Msg::TokenRead(_)
        | Msg::AccountChecked { .. }
        | Msg::SignInSaved(_)
        | Msg::TokenDeleted { .. }
        | Msg::ProjectsLoaded { .. }
        | Msg::IssuesOpened { .. }
        | Msg::CommentsRead { .. }
        | Msg::TransitionsLoaded { .. }
        | Msg::TransitionRan { .. }
        | Msg::MoveOfferRead { .. }
        | Msg::TitleSent { .. }
        | Msg::ContentSent { .. }
        | Msg::Timer { .. }
        | Msg::CreateTypesLoaded { .. }
        | Msg::CreateFieldsLoaded { .. }
        | Msg::PropertySent { .. }
        | Msg::IssuesMoved { .. }
        | Msg::PicksLoaded { .. }
        | Msg::PeopleRead { .. }
        | Msg::ValuesRead { .. }
        | Msg::LandingLoaded { .. }
        | Msg::IssueCreated { .. }
        | Msg::EpicsOpened { .. }
        | Msg::ProgressCounted { .. }
        | Msg::EpicTypesRead { .. }
        | Msg::CandidateTypesRead { .. }
        | Msg::AttachSent { .. }
        | Msg::ParentCleared { .. }
        | Msg::ChildScreensLoaded { .. }
        | Msg::BoardListed { .. }
        | Msg::BoardSprintRead { .. }
        | Msg::BoardLoaded { .. }
        | Msg::BoardProjectRead { .. }
        | Msg::BoardFilterRead { .. }
        | Msg::BoardConfigured { .. }
        | Msg::BacklogListed { .. }
        | Msg::BacklogSprintsRead { .. }
        | Msg::BacklogLoaded { .. } => return None,
    })
}

fn of_rows(rows: &[IssueRow]) -> Vec<Given<'_>> {
    rows.iter()
        .map(|row| (row.key.as_str(), row.fields.updated.as_str()))
        .collect()
}

fn of_fields<'a>(key: &'a str, fields: &'a Map<String, Value>) -> Vec<Given<'a>> {
    fields
        .get(UPDATED_ID)
        .and_then(Value::as_str)
        .map(|updated| (key, updated))
        .into_iter()
        .collect()
}

fn no_earlier(given: &str, held: Option<&str>) -> bool {
    let at = parse_jira_millis(given);
    at.is_some() && at >= held.and_then(parse_jira_millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_later_in_the_same_second_replaces_the_held_one() {
        let held = Some("2026-11-19T09:00:11.200+0000");

        assert!(no_earlier("2026-11-19T09:00:11.700+0000", held));
        assert!(no_earlier("2026-11-19T10:00:11.200+0100", held));
        assert!(!no_earlier("2026-11-19T09:00:11.100+0000", held));
        assert!(!no_earlier("", held));
        assert!(no_earlier("2026-11-19T09:00:11.100+0000", None));
    }
}
