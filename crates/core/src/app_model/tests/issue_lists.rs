use super::{ends, keys, kind, land_page, model, opened, row, select, send, server_error, toolbar};
use crate::app_model::{Cmd, Msg, Opened};
use crate::copy::{self, ListPlace};
use crate::snapshot::{Intent, ListEnd, ListId};
use crate::state::groups::ListKind;

fn two_types() -> Opened {
    let mut open = opened();
    open.types = Some(vec![kind("1", "Task"), kind("2", "Bug")]);
    open
}

fn cut_off_model() -> (crate::app_model::AppModel, Vec<Cmd>) {
    let mut model = model();
    let mut cmds = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_string(),
        generation: 1,
        result: Ok(two_types()),
    });
    for at in 0..10 {
        let rows = vec![
            row(&format!("A-{}", 2 * at + 1), "In Progress"),
            row(&format!("A-{}", 2 * at + 2), "To Do"),
        ];
        cmds = land_page(
            &mut model,
            &cmds,
            ListKind::Open,
            Ok((rows, Some(format!("next-{at}")))),
        );
    }
    (model, cmds)
}

#[test]
fn the_picker_opens_lists_the_types_in_jira_order_and_closes() {
    let (mut model, _) = cut_off_model();
    assert!(!toolbar(&model).filters.types.open);

    send(&mut model, Intent::ToggleTypeList);
    let picker = toolbar(&model).filters.types;
    assert!(picker.open);
    let names: Vec<&str> = picker
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    assert_eq!(names, ["Task", "Bug"]);
    assert!(picker.options.iter().all(|option| !option.ticked));

    send(&mut model, Intent::CloseTypeList);
    assert!(!toolbar(&model).filters.types.open);
}

#[test]
fn a_cut_off_list_reads_its_end_and_the_press_asks_from_the_kept_token() {
    let (mut model, rest) = cut_off_model();
    assert!(rest.is_empty());
    assert_eq!(keys(&model).len(), 20);
    let end = ends(&model).pop().unwrap();
    assert_eq!(end.list, ListId::Issues(ListKind::Open));
    assert_eq!(
        end.end,
        ListEnd::More {
            line: copy::cut_off_line(20),
            name: copy::load_more_in(ListPlace::Issues(ListKind::Open), 20),
            busy: false,
        }
    );
    assert_eq!(toolbar(&model).count.as_deref(), Some("20+ issues"));

    let cmds = send(
        &mut model,
        Intent::LoadMore {
            list: ListId::Issues(ListKind::Open),
        },
    );

    assert!(matches!(
        cmds.as_slice(),
        [Cmd::ListPage { token: Some(token), .. }] if token == "next-9"
    ));
    assert!(matches!(
        ends(&model).pop().unwrap().end,
        ListEnd::More { busy: true, .. }
    ));
}

#[test]
fn a_tick_waits_for_the_pause_and_marks_the_picker_ticked_at_once() {
    let (mut model, _) = cut_off_model();
    send(&mut model, Intent::ToggleTypeList);

    let cmds = send(&mut model, Intent::TickType { id: "2".to_owned() });

    assert!(toolbar(&model).filters.types.ticked);
    assert!(cmds.iter().all(|cmd| !matches!(cmd, Cmd::ListPage { .. })));
}

#[test]
fn a_failed_page_says_nothing_while_the_list_it_belongs_to_is_read_again() {
    let mut model = model();
    let asks = model.update(Msg::IssuesOpened {
        epoch: model.epoch,
        project: "A".to_owned(),
        generation: 1,
        result: Ok(two_types()),
    });
    let rows = vec![row("A-1", "To Do")];
    let asks = land_page(
        &mut model,
        &asks,
        ListKind::Open,
        Ok((rows, Some("next".to_owned()))),
    );
    land_page(&mut model, &asks, ListKind::Open, Err(server_error()));
    assert!(matches!(
        ends(&model).pop().unwrap().end,
        ListEnd::PageFailed { .. }
    ));

    select(&mut model, "B");
    select(&mut model, "A");

    assert_eq!(keys(&model), ["A-1"]);
    assert!(ends(&model).is_empty());
}
