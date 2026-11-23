use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_channel::{Receiver, Sender};
use futures::future::{Either, select};
use jira_api::{JiraApi, JiraError, OpenIssuesQuery};
use tokio::runtime::{Builder, Runtime};

use crate::app_model::{AppModel, Cmd, DeleteReason, IssuesPage, Msg, Origin};
use crate::config::DebugOverrides;
use crate::copy::NO_ANSWER_TIME;
use crate::ports::{
    Account, Clock, Config, ConfigError, ConfigStore, CredentialStore, JiraConnector, KeychainError,
};
use crate::snapshot::{CoreEvent, Intent, Snapshot};

#[derive(Clone)]
pub struct Ports {
    pub connector: Arc<dyn JiraConnector>,
    pub credentials: Arc<dyn CredentialStore>,
    pub config: Arc<dyn ConfigStore>,
    pub clock: Arc<dyn Clock>,
    pub overrides: DebugOverrides,
}

pub struct CoreHandle {
    messages: Sender<Msg>,
    snapshots: Receiver<Snapshot>,
    events: Receiver<CoreEvent>,
    latest: Arc<Mutex<Snapshot>>,
    revision: Arc<AtomicU64>,
    runtime: Option<Runtime>,
}

impl CoreHandle {
    pub fn send(&self, intent: Intent) {
        let _ = self.messages.try_send(Msg::Intent(intent));
    }

    #[must_use]
    pub fn snapshots(&self) -> Receiver<Snapshot> {
        self.snapshots.clone()
    }

    #[must_use]
    pub fn events(&self) -> Receiver<CoreEvent> {
        self.events.clone()
    }

    #[must_use]
    pub fn latest(&self) -> Snapshot {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }
}

impl Drop for CoreHandle {
    fn drop(&mut self) {
        self.messages.close();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

struct Executor {
    ports: Ports,
    api: Mutex<Option<Arc<dyn JiraApi>>>,
    messages: Sender<Msg>,
    events: Sender<CoreEvent>,
}

pub struct Core;

impl Core {
    #[must_use]
    pub fn start(ports: Ports) -> CoreHandle {
        let (messages, inbox) = async_channel::unbounded::<Msg>();
        let (snapshot_tx, snapshots) = async_channel::unbounded();
        let (event_tx, events) = async_channel::unbounded();
        let mut model = AppModel::new(ports.overrides.session.clone());
        let latest = Arc::new(Mutex::new(model.snapshot()));
        let revision = Arc::new(AtomicU64::new(0));
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();
        let executor = Arc::new(Executor {
            ports,
            api: Mutex::new(None),
            messages: messages.clone(),
            events: event_tx,
        });
        let published = Arc::clone(&latest);
        let counter = Arc::clone(&revision);
        let body = async move {
            let mut last = published
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            while let Ok(msg) = inbox.recv().await {
                let cmds = model.update(msg);
                let snapshot = model.snapshot();
                if snapshot != last {
                    *published.lock().unwrap_or_else(PoisonError::into_inner) = snapshot.clone();
                    let _ = snapshot_tx.try_send(snapshot.clone());
                    last = snapshot;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                for cmd in cmds {
                    let executor = Arc::clone(&executor);
                    tokio::spawn(async move { executor.execute(cmd).await });
                }
            }
        };
        if let Some(runtime) = runtime.as_ref() {
            runtime.spawn(body);
        }
        let _ = messages.try_send(Msg::Boot);
        CoreHandle {
            messages,
            snapshots,
            events,
            latest,
            revision,
            runtime,
        }
    }
}

fn keychain_task(
    joined: Result<Result<(), KeychainError>, tokio::task::JoinError>,
) -> Result<(), KeychainError> {
    joined.unwrap_or(Err(KeychainError::Unavailable))
}

impl Executor {
    fn send(&self, msg: Msg) {
        let _ = self.messages.try_send(msg);
    }

    fn api(&self) -> Result<Arc<dyn JiraApi>, JiraError> {
        self.api
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(JiraError::Unreachable)
    }

    async fn race<T>(
        &self,
        call: impl Future<Output = Result<T, JiraError>> + Send,
    ) -> Result<T, JiraError> {
        let timeout = self.ports.clock.sleep(NO_ANSWER_TIME);
        match select(Box::pin(call), timeout).await {
            Either::Left((result, _)) => result,
            Either::Right(((), _)) => Err(JiraError::Unreachable),
        }
    }

    async fn execute(&self, cmd: Cmd) {
        match cmd {
            Cmd::LoadConfig => self.load_config().await,
            Cmd::ReadToken(account) => self.read_token(account).await,
            Cmd::CheckAccount {
                credentials,
                origin,
            } => self.check_account(&credentials, origin).await,
            Cmd::SaveSignIn { credentials } => self.save_sign_in(credentials).await,
            Cmd::SaveConfig(config) => self.save_config(config).await,
            Cmd::DeleteToken {
                epoch,
                account,
                reason,
            } => self.delete_token(epoch, account, reason).await,
            Cmd::LoadProjects { epoch } => {
                let result = self.all_projects().await;
                self.send(Msg::ProjectsLoaded { epoch, result });
            }
            Cmd::LoadIssues {
                epoch,
                project,
                generation,
            } => {
                let result = self.open_issues(&project).await;
                self.send(Msg::IssuesLoaded {
                    epoch,
                    project,
                    generation,
                    result,
                });
            }
            Cmd::ReadIssue {
                epoch,
                key,
                generation,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.read_issue(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::IssueRead {
                    epoch,
                    generation,
                    result,
                });
            }
            Cmd::LoadTransitions {
                epoch,
                key,
                generation,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.transitions(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::TransitionsLoaded {
                    epoch,
                    generation,
                    result,
                });
            }
            Cmd::RunTransition {
                epoch,
                key,
                transition_id,
            } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.run_transition(&key, &transition_id)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::TransitionRan { epoch, key, result });
            }
            Cmd::ReadStatus { epoch, key } => {
                let result = match self.api() {
                    Ok(api) => self.race(api.read_status(&key)).await,
                    Err(error) => Err(error),
                };
                self.send(Msg::StatusRead { epoch, key, result });
            }
            Cmd::StartTimer {
                generation,
                duration,
            } => {
                self.ports.clock.sleep(duration).await;
                self.send(Msg::Timer { generation });
            }
            Cmd::OpenUrl(url) => {
                let _ = self.events.try_send(CoreEvent::OpenUrl(url));
            }
        }
    }

    async fn check_account(&self, credentials: &jira_api::Credentials, origin: Origin) {
        let api = self.ports.connector.connect(credentials);
        *self.api.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&api));
        let result = self.race(api.myself()).await;
        self.send(Msg::AccountChecked { origin, result });
    }

    async fn delete_token(&self, epoch: u64, account: Account, reason: DeleteReason) {
        let store = Arc::clone(&self.ports.credentials);
        let result =
            keychain_task(tokio::task::spawn_blocking(move || store.delete(&account)).await);
        self.send(Msg::TokenDeleted {
            epoch,
            reason,
            result,
        });
    }

    async fn load_config(&self) {
        let store = Arc::clone(&self.ports.config);
        let result = tokio::task::spawn_blocking(move || store.load())
            .await
            .unwrap_or_else(|_| {
                Err(ConfigError::Unreadable(
                    "the read did not finish".to_string(),
                ))
            });
        self.send(Msg::ConfigLoaded(result));
    }

    async fn read_token(&self, account: Account) {
        let store = Arc::clone(&self.ports.credentials);
        let result = tokio::task::spawn_blocking(move || store.read(&account))
            .await
            .unwrap_or(Err(KeychainError::Unavailable));
        self.send(Msg::TokenRead(result));
    }

    async fn save_sign_in(&self, credentials: jira_api::Credentials) {
        let store = Arc::clone(&self.ports.credentials);
        let config = Arc::clone(&self.ports.config);
        let result = tokio::task::spawn_blocking(move || {
            let account = Account {
                site: credentials.site.as_str().to_string(),
                email: credentials.email.clone(),
            };
            store.write(&account, &credentials.token)?;
            let saved = config.save(&Config {
                site: account.site,
                email: account.email,
                last_project: None,
                last_view: None,
            });
            if let Err(error) = saved {
                tracing::warn!(%error, "the settings file was not written");
            }
            Ok(())
        })
        .await;
        self.send(Msg::SignInSaved(keychain_task(result)));
    }

    async fn save_config(&self, config: Config) {
        let store = Arc::clone(&self.ports.config);
        let saved = tokio::task::spawn_blocking(move || store.save(&config)).await;
        if let Ok(Err(error)) = saved {
            tracing::warn!(%error, "the settings file was not written");
        }
    }

    async fn all_projects(&self) -> Result<Vec<jira_api::Project>, JiraError> {
        let api = self.api()?;
        let mut all = Vec::new();
        let mut start = 0_u32;
        loop {
            let page = self.race(api.projects_page(start)).await?;
            let count = u32::try_from(page.values.len()).unwrap_or(u32::MAX);
            for project in page.values {
                if all
                    .iter()
                    .all(|seen: &jira_api::Project| seen.key != project.key)
                {
                    all.push(project);
                }
            }
            start = start.saturating_add(count);
            let finished = count == 0
                || page.is_last == Some(true)
                || page.total.is_some_and(|total| start >= total)
                || (page.is_last.is_none() && page.total.is_none() && count < page.max_results);
            if finished {
                return Ok(all);
            }
        }
    }

    async fn open_issues(&self, project: &str) -> Result<IssuesPage, JiraError> {
        let api = self.api()?;
        let types = self.race(api.creatable_types(project)).await?;
        let type_ids: Vec<String> = types
            .into_iter()
            .filter(|kind| kind.hierarchy_level == Some(0) && !kind.subtask)
            .map(|kind| kind.id)
            .collect();
        if type_ids.is_empty() {
            return Ok(IssuesPage {
                rows: Vec::new(),
                more: false,
            });
        }
        let query = OpenIssuesQuery {
            project_key: project.to_string(),
            type_ids,
        };
        let page = self.race(api.search_first_page(&query)).await?;
        let more = page.has_more();
        Ok(IssuesPage {
            rows: page.issues,
            more,
        })
    }
}
