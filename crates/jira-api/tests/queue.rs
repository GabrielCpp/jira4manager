#![allow(clippy::unwrap_used)]
#![cfg(feature = "fake")]

use std::sync::Arc;
use std::task::{Context, Waker};
use std::time::Duration;

use jira_api::local_jira::{Call, Ending, FakeJira, Held, Recorded};
use jira_api::{JiraApi, Queued, ROW_FIELDS};
use tokio::task::JoinHandle;

const COUNT_JQL: &str = "project = CASE AND statusCategory != Done";

fn open_search(n: usize) -> String {
    format!("project = Q{n} AND statusCategory != Done ORDER BY priority DESC, updated DESC")
}

fn queued(fake: &FakeJira) -> Arc<Queued> {
    Arc::new(Queued::new(Arc::new(fake.clone())))
}

fn hold_searches(fake: &FakeJira, range: std::ops::Range<usize>) -> Vec<Held> {
    range
        .map(|n| fake.hold_where(Call::Search, &open_search(n)))
        .collect()
}

fn search(queue: &Arc<Queued>, n: usize) -> JoinHandle<()> {
    let queue = Arc::clone(queue);
    tokio::spawn(async move {
        let _ = queue.search_jql(&open_search(n), &ROW_FIELDS, None).await;
    })
}

fn searches(queue: &Arc<Queued>, range: std::ops::Range<usize>) -> Vec<JoinHandle<()>> {
    range.map(|n| search(queue, n)).collect()
}

fn count(queue: &Arc<Queued>) -> JoinHandle<()> {
    let queue = Arc::clone(queue);
    tokio::spawn(async move {
        let _ = queue.count_issues(COUNT_JQL).await;
    })
}

async fn let_spawned_tasks_run() {
    tokio::spawn(async {}).await.unwrap();
}

async fn reached(fake: &FakeJira, calls: usize) -> Vec<Recorded> {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let log = fake.requests();
            if log.len() >= calls {
                return log;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

fn details(log: &[Recorded]) -> Vec<String> {
    let mut details: Vec<String> = log.iter().map(|seen| seen.detail.clone()).collect();
    details.sort();
    details
}

fn searched(range: std::ops::Range<usize>) -> Vec<String> {
    let mut details: Vec<String> = range.map(open_search).collect();
    details.sort();
    details
}

async fn finish(held: Vec<Held>, tasks: Vec<JoinHandle<()>>) {
    for gate in held {
        gate.release();
    }
    for task in tasks {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn a_fifth_search_waits_until_one_of_four_in_flight_ends() {
    let fake = FakeJira::mockup_world();
    let queue = queued(&fake);
    let mut held = hold_searches(&fake, 0..4);
    let mut tasks = searches(&queue, 0..4);
    let_spawned_tasks_run().await;

    tasks.push(search(&queue, 4));
    let_spawned_tasks_run().await;

    assert_eq!(details(&fake.requests()), searched(0..4));
    held.remove(0).release();
    let log = reached(&fake, 5).await;
    assert_eq!(details(&log), searched(0..5));
    finish(held, tasks).await;
}

#[tokio::test]
async fn a_freed_slot_goes_to_a_waiting_search_before_an_earlier_count() {
    let fake = FakeJira::mockup_world();
    let queue = queued(&fake);
    let mut held = hold_searches(&fake, 0..4);
    let mut tasks = searches(&queue, 0..4);
    let_spawned_tasks_run().await;
    tasks.push(count(&queue));
    let_spawned_tasks_run().await;
    tasks.push(search(&queue, 4));
    let_spawned_tasks_run().await;

    held.remove(0).release();

    let log = reached(&fake, 6).await;
    let next: Vec<(Call, &str)> = log[4..]
        .iter()
        .map(|seen| (seen.call, seen.detail.as_str()))
        .collect();
    assert_eq!(
        next,
        vec![
            (Call::Search, open_search(4).as_str()),
            (Call::CountIssues, COUNT_JQL)
        ]
    );
    finish(held, tasks).await;
}

#[tokio::test]
async fn aborted_waiters_never_reach_jira_and_leave_all_four_slots_free() {
    let fake = FakeJira::mockup_world();
    let queue = queued(&fake);
    let held = hold_searches(&fake, 0..4);
    let tasks = searches(&queue, 0..4);
    let_spawned_tasks_run().await;
    let waiters = [search(&queue, 4), count(&queue)];
    let_spawned_tasks_run().await;

    for waiter in waiters {
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
    }
    finish(held, tasks).await;

    assert_eq!(details(&fake.requests()), searched(0..4));
    fake.clear_requests();
    let held = hold_searches(&fake, 5..9);
    let tasks = searches(&queue, 5..9);
    let_spawned_tasks_run().await;
    assert_eq!(details(&fake.requests()), searched(5..9));
    finish(held, tasks).await;
}

#[tokio::test]
async fn a_waiter_dropped_after_its_turn_came_hands_the_slot_on() {
    let fake = FakeJira::mockup_world();
    let queue = queued(&fake);
    let mut held = hold_searches(&fake, 0..4);
    let mut tasks = searches(&queue, 0..4);
    let_spawned_tasks_run().await;
    let dropped = open_search(4);
    let mut waiter = queue.search_jql(&dropped, &ROW_FIELDS, None);
    assert!(
        waiter
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );

    held.remove(0).release();
    tasks.remove(0).await.unwrap();
    drop(waiter);

    tasks.push(search(&queue, 5));
    let_spawned_tasks_run().await;
    let mut expected = searched(0..4);
    expected.push(open_search(5));
    expected.sort();
    assert_eq!(details(&fake.requests()), expected);
    finish(held, tasks).await;
}

#[tokio::test]
async fn a_request_stopped_in_flight_is_logged_cancelled_and_an_answered_one_answered() {
    let fake = FakeJira::mockup_world();
    let queue = queued(&fake);
    let held = hold_searches(&fake, 0..1);
    let stopped = search(&queue, 0);
    reached(&fake, 1).await;

    stopped.abort();
    assert!(stopped.await.unwrap_err().is_cancelled());
    search(&queue, 1).await.unwrap();

    let endings: Vec<(String, Ending)> = fake
        .requests()
        .into_iter()
        .map(|seen| (seen.detail, seen.ending))
        .collect();
    assert_eq!(
        endings,
        vec![
            (open_search(0), Ending::Cancelled),
            (open_search(1), Ending::Answered)
        ]
    );
    finish(held, Vec::new()).await;
}
