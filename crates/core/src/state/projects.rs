use jira_api::Project;

#[derive(Debug, Clone)]
pub enum ProjectsState {
    Loading,
    Loaded(Vec<Project>),
    Failed(String),
    None,
}
