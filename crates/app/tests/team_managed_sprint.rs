#![allow(clippy::unwrap_used)]

use gpui::TestAppContext;
use jira_api::fake::FakeJira;
use jira_api::fake::scenarios::team_managed_sprint;
use support::board::{four_columns, signed_in_to_board, sprint_columns};
use support::none;

mod support;

#[gpui::test]
fn a_team_managed_board_with_an_active_sprint_shows_only_the_sprints_cards(
    cx: &mut TestAppContext,
) {
    let fake = FakeJira::mockup_world();
    let mix = team_managed_sprint(&fake);

    let mut ui = signed_in_to_board(cx, &fake, "CASE");

    assert_eq!(four_columns(&mut ui), sprint_columns(&mix.keys));
    for key in [&mix.keys[5], &mix.keys[6], &mix.epic] {
        none(ui.find(&format!("card-{key}")));
    }
    none(ui.find("card-CASE1-1"));
}
