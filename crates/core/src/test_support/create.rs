use jira_api::{CreateField, IssueType, NewIssue};

use crate::state::create::CreateDialog;

#[must_use]
pub fn epic_request(
    project_key: &str,
    kind: IssueType,
    fields: &[CreateField],
    summary: &str,
) -> Option<NewIssue> {
    let mut dialog = CreateDialog::for_epic(project_key, project_key, project_key, 1, kind, None);
    let read = dialog.start_fields_read();
    dialog.hold_fields(read, fields);
    summary.clone_into(&mut dialog.summary);
    dialog.request()
}
