# Architecture

## Crate boundary

The dependency direction is `app` to `core` to (`jira-api`, `adf`).
`core` is the library `j4m_core` in the package `jira4manager-core`.
Only `app` depends on GPUI.
`core`, `jira-api` and `adf` build and test without a display.

## Core

The model is a pure reducer: `AppModel::update(Msg) -> Vec<Cmd>`.
The reducer does no I/O and reads no clock.
A tokio `Runner` executes each `Cmd` and feeds the result back as a `Msg`.
The runner publishes a `Snapshot` on an `async_channel` after each update.
The app receives `Intent` values from the UI and forwards them to the runner.

Each request carries a generation token.
The reducer drops an answer whose token is stale.

The 30 s no-answer rule lives once, in the runner, over the `Clock` port.

## Ports

Ports are `Send + Sync` `async_trait` traits.
The runner holds each one as `Arc<dyn _>`.

| Port | Role |
| --- | --- |
| `JiraApi` | Calls the Jira REST API. |
| `CredentialStore` | Reads and writes the API token. |
| `ConfigStore` | Reads and writes the config file. |
| `Clock` | Supplies time and timers. |
| `JiraConnector` | Builds a `JiraApi` for a site and credentials. |
| `CopyFolder` | Judges the folder of the kept copy and writes its files. |

Fakes for the ports live behind the feature `test-support` of core.

## Comments

The detail pane reads an issue's comments beside the issue read.
Core owns the read as `Cmd::ReadComments`, pages it with `CommentGather` and keeps the state in `Comments`.
A generation guard drops an answer for an issue the pane no longer shows.
The app only draws `CommentsView`, and it sends no comment write.
The fixture `crates/jira-api/fixtures/jira/issues/comments-page.json` follows the shape in Atlassian's published example, with fictional names and ids.

## Fake Jira

`FakeJira` lives in `jira-api` behind the feature `fake`.
`cargo xtask fake-jira` serves it over HTTP.

## Create

The create dialog lives in core as `CreateView`, and the app only draws it.
The app hangs the dialog 12% down the window and gives it at most 84% of the window's height.
The field rows sit in two columns in a window wider than 640 px, and in one column otherwise.
The explanation of a field the app cannot fill follows the last row and offers Create in the browser.
A create is sent once and never retried, so a 429 or a timeout shows an error and the next press sends one new request.
The answer holds only the new key.
For an issue, core adds one row from that key and does not search again.
The footer line and the row rules below apply to an issue, and `## Epics` states how a new epic is listed.
The kanban footer line names the first status of the chosen type in the order the read returns, never sorted, and only when that status has category `new`.
When the first status has another category, the footer line is left out for that project and Create stays available.
The row goes last in the group of the first status of the chosen type whose category is `new`.
When no status has that category, no row is added, and the toast Open still works.
The dialog reads the chosen type's create screen on open and on every choice, a return to a type read before included, and keeps no earlier answer.
Only the latest read draws, and an answer or a failure of any other read is dropped.
The field list leaves out Summary, Description, Issue Type and Project by field id, and Rank and Epic Name by `schema.custom`, never by name.
The Epic dialog offers no type choice and no footer line.
It locks Parent and Sprint, because an epic create sends no field that places it on a board.
A refused or failed create keeps the dialog open, with the error line and the Epic dialog's outcome line between the fields and the footer, so neither needs a scroll.
Description follows the last answered screen and keeps its text while it is hidden.
A 401 on the create ends the session, as the service decision `a-revoked-session-ends-in-the-app` says.
The description is Markdown typed by the manager, and `adf::from_markdown` turns it into ADF.
A table, an HTML block or an image goes out as its literal source text.
The kind of a field comes from its schema by the first matching rule, never from its name.
A field of a kind the dialog does not fill shows "Set in the browser" and sends nothing.
Core holds one value per Jira field id and reconciles it only when a screen answers, so a read in flight or a failed read removes nothing.
One press of Create or Ctrl+Enter clears every mark and the dialog error, then checks the required fields and the number and date fields together.
A required field is empty when it holds no value the create would send: blank text, no choice, no person, no item in a set.
A default from Jira counts as a value until the manager clears it, and a locked field is never checked.
Every mark carries a kind (required, invalid or refused) and is keyed by `summary`, `description` or a field id.
Screen order is Summary, Description when the answered screen holds it, then the rows in Jira's order.
It orders the names in the dialog error, which core builds from the required marks, and it picks the first marked field for focus.
A mark clears when its field changes, and a required name leaves the dialog error with it.
A type switch, a new press and a close clear every mark, refusal and browser error.
A 400 puts each `errors` entry whose key is a shown row, `summary` or a shown `description` under that field as Jira wrote it.
The other entries and every `errorMessages` line stay in the dialog error, which `copy::answer_text` writes as before.
After a refusal focus goes to the first marked field, or back to Create when none is marked.
The dialog error of a refusal does not change when a field changes, because it reports Jira's answer to the press.
A 401 still ends the session, so the story's dialog line for a 401 is not built.
When the chosen type's screen holds a required field of a locked kind, the action reads Create in the browser and each such row explains the lock.
That action and Ctrl+Enter run no check and send no request. They hand the browser `/secure/CreateIssueDetails!init.jspa?pid=<project id>&issuetype=<type id>` on the site, with the type the manager chose now.
A failed open comes back through `Intent::BrowserFailed` and shows as the dialog error "Jira could not be opened in the browser." only for an address the dialog handed and has not left.
While a screen loads or has failed the action reads Create and is unavailable.
The people, label, epic and sprint lists read from Jira each time they open and each time their text changes, and an answer for changed text, a closed list or a reopened list is dropped by its serial.
The component and version lists show what the create screen offers and send nothing.
A person goes as `{accountId}`, an empty optional single person as `null`, labels as strings, components and versions as `[{id}]`, the parent as `{key}` and the Sprint as a bare number.
When the Epic filter holds exactly one epic and not No epic, the dialog opens with that epic as the starting Parent, read from the filter's tick with no request, and it wins over a Parent default the screen gives at open and after each switch.
A Parent the manager changed or cleared keeps that choice across a switch between screens that hold Parent, and a screen without Parent forgets it.
Only the Assignee key (`schema.system` `assignee`) reads the assignable people. Any other person field waits for typed text and reads the site's people.

## Properties

The pane's properties column and paragraph fields come from the one issue read, which asks `*all` with `names,schema,editmeta`.
The edit screen is `editmeta.fields`, and the pane draws only what it lists.
`serde_json` keeps the object's key order (`preserve_order`) and `ordered::entries` decodes the screen in Jira's order, so the column follows the order the site gives.
Core owns all of it as pure code: `state::properties` classifies each screen field as leading, other, paragraph or dropped when the read arrives, and the snapshot reads each value as text at draw time.
Status leads the column, then Priority, Assignee, Epic (the `parent` field), Sprint (schema `com.pyxis.greenhopper.jira:gh-sprint`) and Labels, each found by its schema and never by its name.
The leading rows show their empty text ("Unassigned", "None", "Backlog") and are never counted as empty.
The other fields follow in screen order under their Jira `names` entry, and a paragraph field sits under the description.
A field with no value counts into the line "N empty fields".
The pane's reveal flag, kept per open, lists them with "None" or "Empty".
A confirmed or unconfirmed content save drops the flag when its end brings the line back.
It also drops the flag when no line shows and no running save started on an empty field.
A kind the app does not edit shows a lock that sends `Intent::OpenInBrowser` for the issue.
The section "Property edits" says which rows can change.
A date-time reads in the manager's UTC offset at that instant, which the `Clock` port gives through `offset_at`, and a date reads in the zone its own day names.
Rank is dropped by `schema.custom`, and summary, description and status by id, never by name.
Jira Cloud lists `issuetype` on a real edit screen, so a type or project field the screen lists shows as a locked row.
The sandbox read is captured, with the site redacted, in `crates/jira-api/fixtures/jira/issues/read-issue-editmeta-sandbox.json`, and the decoding tests use it.
The app draws rows, chips, the lock and the line in `views/issue_properties.rs`, and the lock icon comes from a small `AssetSource` in `assets.rs` because the default bundle has none.

## Description

`adf::to_view` reads the description once into blocks, placeholders and held kinds, and the pane read is the only request.
A node or a mark the app cannot show becomes a placeholder at its position, or counts as held formatting.
Core words the note from the held kinds, and the app draws it with its own Open in browser.
The app draws the description and each paragraph field with the same block drawing.
A block the edit screen holds and Markdown can write offers Edit or Add, and any other block is read-only.
A paragraph, heading or task item with a link or an inline placeholder draws as a wrapping row of words, and any other draws as one styled text.
A link opens only an `http` or `https` address, and core checks the scheme again before it opens one.
A focused link or Open in browser control that sits outside the pane scrolls into view.

## Title edit

Core owns the open title field, the required message, the save of each issue and the failure toast, and the app draws one single-line input.
`editmeta.fields.summary` alone decides whether the title is a pressable heading or plain text.
Enter sends the typed text, and core drops line breaks, trims it and compares it with the trimmed shown title.
An empty text asks for a title, an unchanged text sends nothing, and any other text goes out as `PUT /rest/api/3/issue/{key}` with `fields.summary` alone.
Only a 204 confirms the edit, and core then reads `summary,updated` back and shows what Jira kept.
A read-back that fails or lacks the summary keeps the sent title and shows a note under it.
Every other answer to the edit restores the prior title and shows `<KEY> Summary not saved: <reason>` for four seconds.
The reason is `<message> (HTTP <code>)` when Jira sends a readable message, `Jira answered <code>.` when it sends none, and `no response from Jira.` when there is no status.
A 429 that outlasts its retries reads `Jira answered 429.`, whatever message it carries.
A 401 ends the session with no toast.
The edit and its read-back wait the longer of `Retry-After` and 1, 2 then 4 seconds, plus under a second of jitter, for four attempts in all.
While a save runs, its issue shows the pending title over any read and its title cannot be opened again.
A list read asked before the save ended cannot bring the old title back, because core keeps the confirmed title and its time until a read asked later answers.
A pane read asked before the end keeps the confirmed title the same way.
The field and the menu it opens count as one place.
The app cancels the open field on Esc.
It also cancels when a press that started outside the field is released, unless the field's menu holds the focus then.
The wait for the release keeps the controls under a held pointer still, because the open field is taller than the heading.
With no such press held, it cancels after a frame in which neither the field nor its menu holds the keyboard focus.
A blur listener is not used, because gpui reports a blur when the whole window goes inactive.
The field stops the Enter and Esc keystrokes, because an unconsumed Enter reaches the input as a typed newline.

## Content edit

The description and the paragraph fields share one editor.
`adf::to_markdown` writes a document of the editable subset as Markdown, and answers nothing for any other document.
`adf::from_markdown_over` reads the text back over the document the editor opened on.
It takes every block the manager left untouched from that document, so local ids and empty paragraphs survive a save.
A mention keeps its account only when the opened field held that account id.
Core owns the open editor, one at a time, the save of each issue and field, and the toast, and the app draws one multi-line input.
Preview shows what a save would send, and core computes it.
Save judges the trimmed text in order: a blank required field asks for text, a text equal to the opened Markdown sends nothing, a blank text clears the field, and any other text is sent.
A save is one `PUT /rest/api/3/issue/{key}` with that field alone, as a document or `null`.
Only a 204 confirms it, and core then reads `<field>,updated` back and shows what Jira kept.
A read-back that fails keeps the sent content and shows the re-read line under the heading.
While a save runs, the block shows the pending content over any read, with a saving mark and a disabled button.
An empty paragraph field counts into the empty-fields line only when its prior and pending content are both empty.
Retries, the 30 s rule, the toast wording and the 401 follow the title edit.
A refusal restores the prior content.
It reopens the editor on the refused text when the pane stayed on the issue and holds no other editor and no title field.
The reopened field takes focus only when the list, the window or nothing holds it.
Esc cancels and Ctrl+Enter saves from anywhere while an editor is open, except in the create dialog, the filter box and the title field.
No list shortcut runs while a control of the editor holds focus.
A switch to Preview moves focus off the hidden input, and a switch back to Write returns it with the selection kept.

## Property edits

Core owns the open picker or line input, one at a time, the save of each issue and property, and the toast.
A property has a control when the edit screen holds it, the app supports its kind, and its `operations` allow `set`, or `add` and `remove` for labels.
Status, Reporter, paragraph fields and locked fields get none, and status moves only through a transition.
Sprint has its own picker, which "Sprint moves" describes.
Number, date, text and URL fields open a single-line input, and every other kind opens the list the create dialog uses.
The edit screen's `allowedValues` supply the choices of a list, and people, epics and labels come from their own reads, as on a create.
When the project open could not read the issue types, the Epic list reads them first, so a failure offers Try again.
The Assignee read names the issue with `issueKey`, so it lists only the people assignable to that issue.
A pick, a tick or Enter on a changed value sends one `PUT /rest/api/3/issue/{key}` that holds that property alone.
A cleared single value goes out as `null`, an emptied set as `[]`, a label as one `update.labels` add or remove, and No epic as `fields.parent` null.
A one-choice list closes on the pick, and a list of several stays open and ignores ticks until the save ends.
A required field offers no way to empty it: no clearing row, no untick of its last value, and a message on an emptied input.
Only a 204 confirms the edit, and core then reads `<field>,updated` back and shows what Jira kept.
A read-back that fails keeps the sent value and shows a note under the property until the manager edits it again or leaves the issue.
Every other answer restores the value before the edit and shows `<KEY> <Field> not saved: <reason>` for four seconds.
The reason joins Jira's messages with `; `: the edited field's first, then the general ones, then each other field's as `<field id>: <text>`.
Retries, the 30 s rule and the 401 follow the title edit.
A picker read retries a 429 by the same rule, four requests at most, in the pane and in the create dialog.
While a save runs, the property shows the pending value and takes no press, and the issue's row and pane carry the saving mark.
A custom field moves in or out of the empty-fields group only when Jira confirms, and an open or saving one stays in sight.
A row that a title or property edit changes stays in its Issues, Board or Backlog list, even when it stops matching, until the manager changes a filter or the list refreshes.
A row keeps its place after a priority edit, because grouping orders it by whether the list read it with a priority.
`A`, `P`, `E` and `L` open the Assignee, Priority, Epic and Labels pickers of the open issue, and `S` focuses the status picker.
No shortcut runs while a text field holds focus.
The app closes a picker or cancels an input on Esc, or when a press that started outside it is released.
The wait for the release lets the pressed control act on the same click.
An input also cancels when it loses the keyboard focus, as the title field does.
An open picker holds the keyboard: a press on its plain parts leaves focus in it, and Tab to a control outside it closes it.
Focus returns to the value when a picker or an input closes while it holds the focus, and when a press on nothing closes a picker.
When a typed space is removed from the label search, the `Create <text>` row shows at once beside `Loading…`.

## Sprint moves

A scrum Backlog row starts a move.
The selection starts that move too.
So does the pane's Sprint field.
Every move is a run of one issue or more.
A row has a `Move to` button, the `M` key and a drag when its status category is not `done` and it has a destination.
A scrum Backlog row also has a checkbox when it is not `done` and has no move in flight.
Three gestures select or deselect it: its checkbox, Ctrl or Cmd+click and `X`.
Shift+click selects the rows from the anchor to it.
`state::selection::Selection` holds the selected keys and the range anchor for one project and board.
One settle pass runs after every update.
It drops a selected issue that left the list, turned `done` or started a move, and a filter answer that replaces a list drops the issues the new list lacks.
The selection empties on a switch of project or board.
`Esc` first stops a drag or closes what is open: a menu, a list, the create dialog, the pane or a focused count tooltip.
In the filter box, `Esc` leaves the box.
`Esc` clears the selection only when none of these applies.
A selected row's `Move to` moves the whole selection.
A drag on that row does too.
The selection bar's `Move to` does the same.
While a selection exists, `M` opens its menu from any row, a section header or the list.
`M` does nothing then from a text input, the pane, the create dialog, an open menu or an open list.
`M` acts on the focused row only when nothing is selected.
`state::backlog::shared_destinations` lists each destination that moves at least one selected issue.
`state::backlog::destinations` lists every active and future sprint but the issue's own, then Backlog for an issue in a sprint.
The row menu and the pane picker both draw that list.
The core holds the open menu, its highlight and its subject.
It closes a row menu when the row leaves its section or no longer offers a move.
It closes a selection menu when its members or their sections change.
The drop goes to the allowed section under the pointer at release, and the app recomputes the marked section on every frame of a drag.
The Sprint row has a picker when the edit screen holds the Sprint field and the shown status category is not `done`.
The field's `operations` are not read, because a move is not a field edit.
A pending status change counts with its target category, and an open picker closes when that category becomes `done`.
The row, its "active" mark and the issue's current placement come from one rule: the first `active` sprint of the value, else the first `future` one, else Backlog.
An entry without an id or a name is skipped.
Each open of the picker reads the project's boards and then the active and future sprints of the first board, page by page, 20 pages at most.
A first board that is not `scrum`, or a 400 on the sprint read, reads as no scrum board.
Typing narrows the rows read and sends nothing.
`state::sprint_move` owns the rows, the highlight and the choice, apart from the shared option list, because their rules differ.
A run takes its keys in drawn order.
It leaves out those already in the destination.
It sends `POST /rest/agile/1.0/sprint/{id}/issue` or `POST /rest/agile/1.0/backlog/issue` with at most `MOVE_LIMIT` (50) keys in `issues`.
The next call goes only after the one before answered 204.
No call goes after a failure.
A call is never retried, a 429 included.
The 30 s rule applies to each call.
An issue with a move in flight starts no other one.
`AppModel::backlog_moves` holds each issue in flight.
`AppModel::move_runs` holds the runs.
The kept lists stay as Jira last answered.
The snapshot draws the moving rows last in their destination, in drawn order.
Each of them carries the saving mark.
The destination counts them.
The move writes the board its project shows: the open load's board, else the one `listed_board` answers.
The last call's 204 alone confirms a run.
`BoardMemory::place` then moves each row in the kept Backlog.
It adds or removes the card of the kept Board.
It records the placement.
`Cmd::RereadSections` reads the source and destination lists of the run again, once, for Jira's rank order.
A re-read that fails changes nothing, apart from a 401.
Every landed board, backlog or section read gets the later placements and then the saves confirmed since it was asked.
A capped section names the rows a move placed there that no list holds, and focus on such a row goes to that header.
A confirmed run of one shows `<KEY> moved to <sprint>` or `<KEY> moved to the backlog` for 2.6 s.
A run of more shows `Moved <n> issues to <sprint>` or `Moved <n> issues to the backlog` for 2.6 s.
Every other answer returns the whole run, accepted calls included.
A returning run reads nothing.
The failure puts back a row that a read placed in the destination.
The row goes after the nearest former neighbour above it that its section still lists.
Without one, it goes before the nearest such neighbour below it.
Without either, it goes last.
The failure toast reads `1 issue did not move. <KEY> is back in <former>.` or `<n> issues did not move. They are back where they were.` for 4 s.
A failed run selects its issues again if it took the selection.
The settle pass then drops each one that can no longer be selected.
It selects none after a 401 or a switch of project or board.
A pane pick also reads `<sprint field>,updated` back after its 204, with the property read-back's retries.
A read-back names the save that asked for it, so a late one changes nothing.
A read-back that fails keeps the destination and shows the re-read line until the issue is moved or opened again.
A refused pane pick also shows the pane's `Sprint not saved: <reason>` line.
The reason joins `errorMessages` and then the `errors` values with `; `, and a 429 quotes Jira's message when it gives one.
A 401 on the board read, the sprint read, the move, the re-read or the read-back ends the session with no toast.
The pane's Sprint row shows a pick's destination while the pick is in flight.
That row takes no press while its issue has a move in flight.
The saving mark shows on each moving issue's row and pane.

## Toasts

One slot shows one toast.
The slot floats at the bottom centre of the window, above an open dialog, and moves nothing under it.
A failure is a refused, failed or unconfirmed save, status change or move, a refused attach, a screen-blocked change, a browser that cannot open, a keychain removal that failed and a copy index whose Rank order could not be read.
A confirmation is a confirmed move, and a notice is signed in, signed out, created or an attach that Jira took, confirmed or not.
A new toast replaces a visible confirmation or notice at once.
Under a visible failure a confirmation is dropped, and a notice or a failure waits in arrival order.
When the visible toast's time passes or Dismiss clears it, the oldest waiting one shows for its full time.
The end of the session drops the visible and the waiting toasts.
The create toast's Open dismisses it, so a waiting toast shows next.
A sprint move that starts clears every move failure toast, visible or waiting.

## Window layout

`views::layout` turns the window width into a layout on every layout pass, and the shell, the lists and the panes read it.
The window opens at 1,280 by 800, cut to the primary display's work area, and refuses less than 640 by 480.
At 1,000 px and wider the detail pane sits beside the list, which keeps at least 360 px, and the pane takes the rest up to 660 px.
Below 1,000 px the pane covers the view area, with Back in place of Close.
Esc or Back returns to the list with the same row selected and focused and the same scroll offset.
From 800 px the sidebar is docked at 240 px.
Below 800 px it hides behind the Projects toggle at the header's left.
`sidebar::Drawer` holds whether it shows.
The toggle draws it over the view with a scrim, and focuses the shown view's entry.
J, K and the arrows move among its entries, and other keys leave the view under it alone.
A choice, Esc, a click on the scrim, a palette Go to or the toggle hides it, and the click on the scrim does nothing else.
The drawer forgets a shown sidebar when the window widens past 800 px.
`RowFit` sets which parts a list row draws from the list's own width.
A row drops the age below 900 px, the labels below 800 px, the epic below 700 px, and the priority and type below 560 px.
Key, status, summary and assignee always show, the summary ends in an ellipsis, and no row wraps.
A pane narrower than 620 px stacks its properties under its content.
A resize sends no request, and a focused control that moves keeps the focus.
Settings takes the detail pane's place with the same widths, and it holds the focus while it covers the view.

## Kept copy

The Settings switch keeps a copy of the epics as files in a folder the person picks.
Core asks the app for the folder with `CoreEvent::PickFolder`, and `folder_picker::FolderPicker` answers it.
Three commands do the work.
`Cmd::JudgeFolder` accepts an empty folder, or one that holds only the copy's own files for this site.
`Cmd::WriteCopy` writes files through `CopyFolder`, each to a temporary sibling that it then renames.
It leaves a file of anyone else as it is.
`Cmd::RankEpics` reads the epics on screen in Jira's Rank order.
An accepted folder saves the setting first and then writes one `epics/<key>/epic.md` for each epic on screen.
`epics/index.md` is written last, after those files and the Rank read.
When the Rank read fails, the index keeps the order on screen and a toast says it does not follow Jira's Rank order.
Signing out lets a Rank read in flight finish, so `Cmd::RankEpics` is not one of the reads the end of the session aborts.

## Epics

The sidebar shows an Issues and an Epics entry under the current project, and core owns which view shows.
Epics reads nothing the Issues view holds, and each view keeps its own list, highlight and open pane state.
An open of Epics reads the project's creatable types, then searches the level 1 issues that are not done, by `updated`, newest first.
Show done adds a second search for the done ones, and the first answer is kept for the project until a refresh.
Both lists page by token through the runner's one pager, drop a key already listed and share a cap of 1,000 epics.
A capped list shows "Showing the first 1,000 epics. Open Jira to see the rest.", and the count reads "1,000+ epics".
Groups follow the status name and category of each row, and rows inside a group are the newest first.
Progress comes from `parent in (…)` searches of 100 epics each, asked after the list shows.
Each row shows its own loading mark until its batch answers.
A batch that passes 1,000 children is asked again one epic at a time, and an epic that still passes it reads "Count unavailable".
A failed batch marks its rows "Progress unavailable", and one Try again asks every failed batch again.
An open epic is the Issues pane's `Pane`, with `EpicPane` beside it for the children.
It makes the Issues pane's issue read and transitions read, and a `parent =` search by status.
The child rows are ordered by status category, then key number, and a press opens the child.
A complete child read also corrects the row's progress, and a capped one shows no bar and says so.
A failed pane read shows Jira's status and message, as the Issues pane does.
The title, description, paragraph fields, properties and status save on the Issues pane's own paths.
The epic pane draws no parent row, and `E` does nothing.
It leads with Priority, Assignee and Labels, and lists Sprint with the other fields as a locked row.
Every paragraph field of the edit screen gets a section, and none counts as an empty field.
An Epics row draws pending values and status over the list, and a pending status heads its new group.
The pane reads "Saving to Jira…" and the row shows its saving mark while any write of the epic runs.
A confirmed write patches the row in both lists, so the row heads its group.
A confirmed status moves the row between the open list and the done list.
It stays when the read after it fails.
A list search sent before a save ended replays the saved values over its answer.
A list search sent after it shows Jira's values.
A row chip and the Epic filter follow an epic's pending and confirmed title and status.
An epic's own write asks no children or progress search.
A transition screen the app cannot fill raises a 4 second toast with Finish in the browser.
Opening another epic clears that toast.
A refused transition that names fields raises a refusal toast with the HTTP status and the same action, and it stays.
A confirmed write of an epic clears the refusals that arrived before that write started.
The properties column ends with the Updated line and the keys that act on this epic.
A pane narrower than 620 px draws its properties column under the main column, and every key, `L` included, acts on its control.
A focused control that moves between the two layouts keeps the focus.
Refresh reads the types, the open list, the shown done list, the progress and the open pane's children again.
It keeps the rows on screen while it reads, and the header says Refreshing, Updated or the failure.
The header keeps that line at every width, because it is the only sign of a failed refresh.
A return to Epics, or to a project read before, shows the kept rows at once and refreshes them.
Every list read carries the load's generation and every pane read the pane's, so a late answer for a left view, project or epic is dropped.
The window layout below places the pane and the sidebar, and below 1,000 px the epic pane covers the list with Back to epics.
Below 800 px the toolbar drops the count.
An epic row stays on one line, and it drops the age, then the percentage, then the bar as its list narrows.
Closing the pane returns focus to the epic's row, scrolled into view when needed.
New epic in the top bar, the empty view's action and C open the Epic dialog once the types read has named a level 1 type.
A created epic closes the dialog, and the app reads its row with `GET /rest/api/3/issue/{key}` before listing it.
The row shows no children, sits in its status group by Jira's update time and reads "just now" under a minute old.
Until that project's list is shown with no search out, core holds the row and merges it into the next search answer, so a search sent before the create cannot drop it.
When the row read fails, the list refreshes instead.
Below 800 px the top bar's New epic shows its icon alone.
Focus returns to the control that opened the dialog.
When that control is gone, focus goes to the new row, unless the manager moved focus first.
Add existing sits beside New child issue, and its picker lists the open level 0 issues of the project outside the epic.
The search asks `issuetype in (<level 0 ids>) AND statusCategory != Done` by key, in pages of 100.
Each press of the picker stops at 1,000 candidates, and Load more reads the next 1,000.
It leaves out each issue with a parent write running and each child of the epic.
A pick leaves the picker open, so the manager adds the next issue from the same list.
A pick sends `PUT /rest/api/3/issue/{key}` with `fields.parent.key` alone, and a 204 makes core read `parent,status,updated` back.
The attach shares the property save registry with the Epic row, so the issue's row, its pane and the Epic filter show the new epic at once.
`shift_member` is the one place that moves an issue between epics on screen, in the shown children and in both epic counts.
Core settles a children or progress answer against the running attaches, so an answer asked before Jira took the edit shows the issue once, under its new epic.
A confirmed attach counts every listed epic again.
A refusal moves the issue back and reads nothing.
A read-back that fails keeps the move, and the toast says Jira did not confirm it.
Each child row carries a remove action, and a removal is a parent move with no target.
`ParentMove` records both kinds, so one map drives the settle functions, the section count and the saving mark of every epic a move touches.
`shift_member` also takes an issue out of a capped section.
A removal sends `PUT /rest/api/3/issue/{key}` with `fields.parent` null, and a 204 makes core read `parent,updated` back.
A removed issue is not pinned in a filtered list, so an Epic filter drops it at the press.
A children or progress answer asked before a removal ended gets the kept parent applied, so it cannot count the issue again.
No removal reads the epics again, whatever its end.

## Board

The sidebar's Board entry sits under the current project beside Issues and Epics.
`Cmd::LoadBoard` carries a `BoardRead`.
Opening the view, Refresh and Retry send a full load, `BoardRead::Full`, with the saved choice.
A choice in the picker sends a board load, `BoardRead::Board`, which reads that board and no board list.
A full load reads the board list through the runner's `all_boards`.
It asks by `startAt` and stops on `isLast: true` or on a page that adds no new board id.
It keeps each id once, in Jira's order.
`chosen` picks the saved board when the list holds it, and the first board otherwise.
`Msg::BoardListed` carries the list and the chosen board.
A scrum load posts `Msg::BoardSprintRead` after the sprint list.
`Msg::BoardLoaded` carries the board and the whole result or the error, so no partial board is drawn.
A project with no board reads nothing after the board list.
The create dialog and the Sprint picker still take the first board of the first page.
A kanban board reads its configuration, then every page of `GET /rest/software/1.0/board/{id}/issue` for the statuses of the visible columns.
A scrum board reads its configuration, then one page of `GET /rest/agile/1.0/board/{id}/sprint?state=active`.
With no active sprint the result is `BoardResult::NoSprint`, and no issue read follows.
Otherwise the runner reads every page of `GET /rest/software/1.0/sprint/{id}/issue` for the first sprint.
That list is narrowed to `project = <KEY> AND status in (<ids>)` with every status of every column.
A scrum board hides no column, and a failed sprint list fails the load.
The Backlog column is the first column named exactly `Backlog`, and `visible_columns` leaves it out.
A configuration with no status in a visible column sends no page read.
The pages go through the runner's one pager, so the board shares the 1,000 cap, the dropping of a repeated key and the 429 rule with the issue search.
The kept result is the ranked rows and the drawn columns, plus the shown sprint on a scrum board.
The board line names that sprint and the UTC day of its end date, with the year only when it is not the current one.
`HeaderView` carries the line as the board part and the sprint part, and the app draws it in the tab row.
In a narrow row the board name is cut before anything else.
The picker draws the kind apart from the name, and a minimum width measured from the kind and the sprint keeps both whole.
A confirmed sprint move removes the card from the kept Board, or adds it when the destination is the shown sprint.
The snapshot takes a column's cards from the rows whose status it holds, in list order, so no write sorts a column.
A row of an epic or a sub-task level makes no card on a board of type `simple`.
`AppModel::write_row` patches the kept boards as it patches the lists, and a confirmed status moves a card.
A board answer replays the moves and then the writes confirmed after its load began.
A `BoardMemory` per project keeps the last board list and one result per board for the session.
A return or a choice of a kept board shows its result at once and refreshes it.
A failed refresh keeps that result under the failure message.
While a kept result shows, a full load holds a new list back until its board answers, and a failure drops the list.
The line shows during a first load when the project has several boards or the board is not scrum.
The sprint joins that line during a first load only when the project has several boards.
`BoardLoad::loads` holds the generation of the newest load of each board, and an older answer is dropped.
An answer for a board the manager switched away from fills that board's kept result without a change on screen, and its error is dropped.
Leaving the Board view or the project drops every later answer.
The core holds the picker's open state and focused row, and the app sends `BoardIntent` messages and draws the snapshot.
The open list holds the keyboard: no unmodified key reaches the screen behind it.
A click outside the list leaves focus on the picker unless it lands on another control.
When a new list drops the focused row, focus moves to the row of the shown board.
Choosing another board saves it under `boards` in the config file, one board id per project key.
The runner numbers each save and skips one older than the last written.
The app draws each column with its own scroll.
Each Board column and the Backlog list is a `gpui::list`, so a frame draws only the cards and rows in view.
`windowed::Items` holds one focus handle for each focusable item, so the list keeps drawing the focused item after it scrolls away.
`a11y::item` drops a node set that the list draws a second time in one frame.
gpui gives a Tab stop to drawn items alone, so `body_walk::Bodies` checks each Tab against the order of the snapshot.
It scrolls the item that order names into sight and focuses its first stop, or its last stop on Shift+Tab.
The list scrolls to a focused item after a key press and not after a pointer press, so a click lands where the pointer is.
`BoardView::drawn` names the project and board on screen, and a change of either starts the columns unscrolled.
A card opens the Issues pane, and its epic chip opens the epic pane with a back action to the board.
A refresh that moves the focused card to another column keeps it focused and scrolls it into view.

Every board has a tab row under the header once a board list has answered and a board is shown, and the board line follows the last tab.
A row with a board picker wraps, so a picker too wide to stand beside the tabs takes its own line inside the column.
The row holds a Board tab.
It also holds a Backlog tab on a scrum board, on a kanban board whose kept configuration has a Backlog column, and while the manager stands on Backlog.
The Backlog column is the first column named exactly `Backlog`.
The runner posts `Msg::BoardConfigured` as soon as the configuration of a board that is not scrum answers, before any issue page.
`BoardMemory::configure` keeps the newest answer of each board for the session, and a failed read posts nothing.
A configuration with no Backlog column for the board an open Backlog loads moves the manager to Board and loads that board.
Choosing the sidebar's Board entry or another project returns to the Board tab.
`Cmd::LoadBacklog` carries a `BoardRead` like the board load, and only the Backlog tab sends it.
Opening the tab, Refresh and Retry on it send a full load, and a pick that stays on Backlog reads that board alone.
A pick or a full load stays on Backlog when a scrum Backlog resolves to a scrum board.
It also stays when it resolves to a kanban board whose configuration is not known to lack the column.
Any other resolves to the Board tab of that board.
`Cmd::LoadBacklog` carries `scrum`, so a full load from a kanban Backlog reads no sprint of a scrum board.
A scrum load reads the board list, every page of `GET /rest/agile/1.0/board/{id}/sprint?state=active,future`, then each section's pages, and no configuration.
`section_heads` orders the active sprints before the future ones, each group in Jira's order.
Each sprint section reads `GET /rest/software/1.0/sprint/{id}/issue`, and the Backlog section reads `GET /rest/software/1.0/board/{id}/backlog` last.
Every section list carries `project = <KEY>` and pages by token.
`SectionRows` keeps the standard issue types, drops done rows from the Backlog section and keeps each key in one section.
A section stops at 1,000 kept rows and reads as capped only when a further row would be kept.
`Msg::BacklogSprintsRead` lets the board line name the active sprint before the sections answer.
`Msg::BacklogLoaded` carries every section or the error, so no partial backlog is drawn.
`BoardMemory` keeps one backlog result per board and the collapsed sections per board for the session.
A scrum tab's count is the row count of the last drawn Backlog section.
A kanban tab's count is the number of loaded rows the column holds, in plain digits.

A kanban load reads the board configuration, after the board list on a full load, then every page of `GET /rest/software/1.0/board/{id}/backlog` with the row fields, `maxResults=100` and no `jql`.
A 400 on the first page switches to the fallback, and the refused list is not read again.
The fallback reads `GET /rest/api/3/filter/{filterId}` and pages `POST /rest/api/3/search/jql`.
`BacklogSearch` builds its JQL as `(<filter jql>) AND status in (<ids>) [AND <filter clauses>] ORDER BY Rank ASC`, with the filter's own `ORDER BY` cut off.
Any other failure, and a later 400, fails the load.
Each read repeats on a 429 up to four attempts, with a growing wait.
A Backlog column with no status sends no list, filter or search read and shows the empty message.
`Cmd::LoadBoard` and `Cmd::LoadBacklog` carry `types_held` and `statuses_held`, true when the Issues memory or `BoardMemory` holds the list.
A load that draws the filter bar reads the creatable types it lacks.
A kanban load whose columns hold a status reads `GET /rest/api/3/project/{key}/statuses` when it lacks them, a column of one status included.
Both reads run beside the issue reads and return in `ProjectReads`, which `BoardMemory::hold` keeps.
A 401 on either fails the load, and any other failure leaves the list unheld and the load as it is.
The line names a status from the Issues statuses, else from `BoardMemory::statuses`, else from a drawn row.
`KanbanRows` keeps the rows of the column's statuses, drops epics and sub-tasks on a `simple` board, and stops at 1,000.
`KanbanList::rows` hides a row whose confirmed status leaves the column and restores it at its rank place.
`BoardTab` and the section list state live in the core, and the app sends `BoardIntent::ShowTab` and `BoardIntent::ToggleSection`.

The Board and Backlog tabs share one `BoardFilters` per project and board, apart from the Issues filters.
Another project, another board or a sign-out resets it, and a relaunch starts without it.
The filter intents act on the set of the view in sight, which `AppModel::filter_scope` names.
A filter is a search: each list of the tab in sight asks Jira with the text, type and picker clauses the Issues view writes, one search per list after the 300 ms pause, and a Clear filters or a removed value asks at once.
The lists of the tab dim and read "Filtering…" until every list has answered, and the three sections or columns then change in one snapshot.
One `FilterRun` holds the wait, the dimming, the filter asked and the filter answered, and a refusal by any list leaves every list as it was and raises Jira's message with Try again.
A 429 repeats up to four times before it raises "Jira answered 429."
A tab draws its bar disabled while it loads or after its load fails, and no bar with no board or no active sprint.
No count reads "n of m": a count is the matches loaded, with a `+` while a list is cut off.
The Board and Backlog bars offer every value of the project, read once for all views, and a value carries no number.
The count tooltip's scope is `sprint = <id>` on a scrum Board, the open sprints and the open backlog on a scrum Backlog, and the column status names on kanban.
The app draws one filter bar for Issues, Board and Backlog with `issues-*` ids, and a change of bar loads the new view's text into the search box and closes the count tooltip.
A label chip on a card or a row ticks that label in the bar.
The Add existing picker has its own text, `FilterRun` and pause, and searches the candidates the same way.

## Epic type discovery

An epic type is a type of hierarchy level 1, never a type named Epic.
The app reads the creatable types of the project, which carry `hierarchyLevel`.
When one of them lacks it, the app also reads `GET /rest/api/3/issuetype/project` and takes the levels from there by type id.
A project with no creatable level 1 type shows "No epic type available" and searches nothing.

What each project of the sandbox showed, checked on 2026-11-25 by `the_sandbox_lists_the_epics_of_the_project`:

- `SCRUM` (team-managed): every creatable type carried `hierarchyLevel`, which was Epic 1, Tâche 0, Story 0 and Subtask -1. The `issuetype/project` fallback was not used.
- Company-managed: unconfirmed, because the sandbox holds no company-managed project.

New epic opens the shared create dialog on the first creatable level 1 type.
A required field of schema `com.pyxis.greenhopper.jira:gh-epic-label` takes the summary and shows no row.
Checked on 2026-11-26 by `the_sandbox_creates_an_epic_through_the_epic_screen`:

- `SCRUM` (team-managed): the Epic create screen holds no `gh-epic-label` field, so nothing marked Epic Name required. The app sent `assignee`, the create answered with a key, and the row read answered with the same summary.
- Company-managed: unconfirmed, so no live site has shown whether Epic Name is marked required or whether the schema finds it.

## Confirmed on the sandbox

Confirmed on 2026-11-24 against the sandbox site, project `SCRUM` (team-managed):

- `createmeta` issue types carry `hierarchyLevel`: Epic 1, Task 0, Story 0 and Subtask -1.
- The statuses read does not list statuses in workflow order. For the Task type it listed En cours, Revue en cours, Terminé(e), À faire, and a new Task landed in À faire.
  The footer therefore names the first status listed only when its category is `new`, and the row goes to the first status of category `new`.
- The agile board of a team-managed project reports the type `simple`, so the footer has no landing line there.
- The create-screen read answers an unknown numeric type id with 404 and no body, a non-numeric or space id with 400 and an `errorMessages` line naming the id, and a blank id with 200 and the list of types, because the path then names the list route. The sandbox text is French, so the English wording the fake uses for the 400 is unconfirmed.
- A create with an ADF description answered 201 with the key, and the status read of that key answered the landing status.

The create screens of `SCRUM` hold a Rank field on every type (read on 2026-11-24).
Its `schema.custom` is `com.pyxis.greenhopper.jira:gh-lexo-rank`, as the app assumed, and its name is `Classement`.
The entry is captured in `crates/jira-api/fixtures/jira/configuration/createmeta-rank-field.json`, and the filter is tested against it.

The sandbox keys of the choice and date fields, read on 2026-11-24 from the create screens of `SCRUM`:

- A date field has `schema.custom` `com.atlassian.jira.plugin.system.customfieldtypes:datepicker` with type `date`, and Due date has `schema.system` `duedate`.
- A checkbox field has `com.atlassian.jira.plugin.system.customfieldtypes:multicheckboxes` with type `array` and items `option`, and its allowed values are `{id, value}`.
- Priority has an `allowedValues` list of `{id, name}` and a `defaultValue` object holding `id`, `name`, `iconUrl` and `self`.
- A create that sent priority, Due date, a date, a number and a checkbox value in the shapes core builds answered 201, and the read of the new issue answered with its description.
- The Story screen is captured, with the site redacted, in `crates/jira-api/fixtures/jira/configuration/createmeta-sandbox-story.json`, and core's field kind rule is tested against it.

Confirmed on 2026-11-24 against the sandbox site, project `SCRUM`, by `the_sandbox_makes_a_label_and_keeps_no_assignee_for_null`:

- A create that carries a label no issue has makes the label. A read of the labels with its prefix answered none before the create and listed it right after.
- A create with the label `has space` answered 400 with a field error on `labels`, and the text says a label cannot hold spaces. The dialog refuses a space before it sends.
- A create with no assignee key and a create with `"assignee": null` both stored no assignee.

Confirmed on 2026-11-25 against the sandbox site, project `SCRUM` (team-managed), on how No epic clears a parent:

- An edit with `{"update":{"parent":[{"set":{"none":true}}]}}` answered 204, kept the parent and left `updated` unchanged.
- An edit with `{"fields":{"parent":null}}` on the same issue answered 204 and cleared the parent, so the app sends this shape.
- `the_sandbox_clears_a_parent_with_a_null_parent_field` repeats the second check.
- The edit screen lists `parent` with the operation `set` alone and marks it not required.
- The sandbox held no company-managed project then, so only the team-managed style was checked.

Confirmed on 2026-11-25 against the sandbox site, project `SCRUM` (team-managed), by `the_sandbox_lists_the_epics_of_the_project`:

- The open epics search by the level 1 type id answered five epics.
- The progress search with `parent in` over those five answered 200 and no child.

## Epic parent clear

A removal from an epic sends `{"fields":{"parent":null}}`.

- `SCRUM` (team-managed), checked on 2026-11-25 by `the_sandbox_clears_a_parent_with_a_null_parent_field`: the edit of a Task under a level 1 issue answered 204, and a read of the Task then showed no parent. Nobody opened the Task in Jira's web UI.
- Company-managed: open, because the sandbox held no company-managed project on that day. An operator removes a child from an epic there, checks for the 204 and for no parent in Jira's web UI, and records the result here.

## Kanban board sub-filter

Checked on 2026-11-27 against the sandbox site, on the team-managed kanban project `CASE1` and the company-managed kanban project `OPS`, both created for this check.

- The software board issue list does not apply the board's sub-filter. `OPS` has the sub-query `fixVersion in unreleasedVersions() OR fixVersion is EMPTY`. The list returned an issue of a released version, and Jira's board drew no card for it.
- The list asked with `status in (<ids>) AND (<subQuery.query>)` answered the cards Jira's board drew, page by page too. So the app adds the sub-query to every page when the configuration holds one.
- The configuration of `CASE1` holds no `subQuery`.
- The board of `CASE1` reports the type `simple`, and the board of `OPS` reports `kanban`.
- Jira draws no card for an epic or a sub-task on the team-managed board, though the list returns both. The app drops the rows of level 1 and -1 on a `simple` board.
- Jira draws the epic and the sub-task on the company-managed board, so the app keeps every row on any other board.
- The configuration of `OPS` lists a `Backlog` column with no status and then a `Backlog` column that holds one. Jira draws the second, as the app does when it hides the first column of that name.
- `SCRUM`, a team-managed project with sprints, also reports `simple`. The app draws it as a kanban board with the issues of every column, where Jira draws the active sprint.
- Jira's board was read from the data its page renders: `boardScope` of the GraphQL gateway for the team-managed board, and `/rest/greenhopper/1.0/xboard/work/allData.json` for the company-managed one. No browser login is stored, so nobody compared the page itself.
- Whether the list keeps done issues that Jira's board stops drawing after a time was not observed.

## Kanban backlog list

Checked on 2026-11-29 against the sandbox site, on the team-managed kanban project `CASE1`, by `the_sandbox_reads_the_kanban_backlog`.

- `GET /rest/software/1.0/board/2/backlog` with the row fields and `maxResults=100` answered 400. The message was "Les backlogs ne sont pas pris en charge par ce tableau.", French for a board that does not support a backlog.
- The app's rule for a 400 on the first page is the filter fallback. That run did not drive the app against the site.
- The backlog feature of the board was off that day. [agent-test-environment.md](design/agent-test-environment.md) lists turning it on as a step done by hand. A separate read of `GET /rest/agile/1.0/board/2/features`, which the test does not make, reported `jsw.agility.backlog` as `DISABLED`.
- The configuration listed To Do, In Progress, In Review and Done, with no Backlog column. By the app's rule such a board gets no Backlog tab, so the app asks it neither the list nor the fallback.
- `GET /rest/api/3/filter/10001` answered the JQL `project = "CASE1" ORDER BY Rank ASC`.
- The board had no Backlog column, so the test sent the fallback search with the To Do status: `(project = "CASE1") AND status in (10003) ORDER BY Rank ASC`. It answered 200 with `isLast: true` and 13 issues, `CASE1-1` to `CASE1-4` and `CASE1-7` to `CASE1-15` in that order.
- The filter answer and the refusal are captured, with the site and the account redacted, in `crates/jira-api/fixtures/jira/configuration/filter-case1.json` and `crates/jira-api/fixtures/jira/issues/kanban-backlog-case1.json`.
- On 2026-11-30 the `CASE1` board had its backlog off. The list answered 400 with the same message, `jsw.agility.backlog` read `DISABLED`, and the configuration listed the same four columns with no Backlog column.
- That day a debug build of the app ran against the site with no display. It drew the `CASE1` board with the Board tab alone. So a manager cannot open Backlog on this board, and the choice between the list and the fallback is unobserved on the live site.
- Open: criteria 13 and 14 of the story `show-kanban-backlog` are not met. On 2026-11-30 the operator accepted them as open, waiting on one manual step. The step is to open the `CASE1` project settings, then Features, and turn Backlog on. After it, run `the_sandbox_reads_the_kanban_backlog` again. Then open Backlog in a debug build of the app against the site, and compare the rows and their order with Jira's own Backlog. Record here what the list answered, which path the app took and whether the rows matched.

## Command palette

Ctrl+K, or Cmd+K on macOS, opens one overlay over the main screen.
Commands and Go to project send no Jira request. Go to issue sends one search and one key read, described below.
The core owns it: `AppModel.palette`, the recent list and the registry in `crates/core/src/commands.rs`.
The registry holds every command id with its name, its shortcut label and the rule that offers it, and `run` returns the intents the same key or button sends.
A command and its key share one function where a key had its own rule, such as `backlog_intent` for X and M.

The shell reads the chord before its dialog, filter, inline edit and editor branches.
It sends `Palette(Open)` with the focused element, the focused Backlog row, the focused card and whether a filter box shows.
The chord does nothing and propagates while the create dialog, an open pill list, the board picker, the Move to menu, a pane list or a drag is active.
While the palette is open the chord and Esc close it, and the shell swallows Esc so an open pane stays open.
Closing returns focus to the origin by its accessible id, or to the list when that element is gone.

The list is the shared `option_list::panel`, drawn in a deferred scrim.
A click on the scrim closes the palette, and a click on the card does not.
Tab and Shift+Tab keep focus in the search box through the `Palette` key context.
A command mode and a project mode share the box.
Go to project switches the mode, clears the text and bumps the revision.
A search intent carries the revision it was typed under, and the core drops one from an older revision, such as the echo of the Enter key.

### Go to issue

Ctrl+P, or Cmd+P on macOS, opens the palette in a third mode, `PaletteMode::Issues`.
Ctrl+K and Ctrl+P switch the mode while the palette is open, and the chord of the open mode closes it.
The mode searches Jira for the issues of the current project.
`Palette.search` holds the one search of the text in the box: `Idle`, `Waiting` for the pause, `InFlight` with its serial, `Listed` with Jira's answer or `Failed` with the status.
A changed text that holds a letter or a digit goes to `Waiting` and restarts the 300 ms `Pause`.
Any other text goes to `Idle` and stops it, and an unchanged text does nothing, so the echo of the box never starts a search over.
When the pause ends the core sends one `Cmd::SearchPalette`, and the runner posts `project = <KEY> AND <text clause> ORDER BY updated DESC` with `maxResults` of `GO_TO_ISSUE_LIMIT`, 20, the `LOOKUP_FIELDS` and no page token.
The clause is the one of the text filter, so the half-typed last word gets a wildcard and a text that reads as a key also asks `key = <KEY>`.
`read_keyed` asks again without the key when Jira answers 400.
A new search aborts the one before it in the runner's `searching` slot.
`PaletteSearched` lands only when its epoch is the session's and `Search::takes` its serial, so a late answer, an answer after a close and an answer after a mode switch change nothing.
A 401 ends the session, as on every read.
`state/go_to_issue.rs` orders the answer and drops nothing: the exact key first in any case, then keys that start with the text, then summaries by the fuzzy rank, then the rest in Jira's order.
At most 20 rows come back, and no second page is read.
When the text is a key the app holds and the answer lacks it, or the search failed, the app lists that issue first, so the list can hold 21 rows and a failed search still opens the held issue.
From the first changed key until the answer lands the list is empty, the box shows a spinner and the line "Searching Jira…", and Enter opens nothing.
A failed search shows "Searching Jira failed" with the status, and a Try again option sends the same text at once with no pause.
With the box empty the list shows the `RECENT_ROWS` most recent loaded issues under the group `recent`, and sends nothing.
`AppModel::loaded_issues` gathers them from the Issues, Epics, Board and Backlog memories and the open epic pane, one row per key.
Enter on an issue opens its pane through `Start::Palette`, which keeps the origin element so Esc in the pane returns focus to it.
The list reads the highlighted row as selected, so a screen reader hears the row Enter would open.

`complete_key` accepts a project word, a hyphen and digits.
`complete_key` reads through `SearchText`, so the key that is read and the key that is searched never differ.
A complete key that no loaded issue holds starts one `Cmd::LookUpIssue` with `LOOKUP_FIELDS`, the row fields and `project`, at once and beside the search.
`start_pending_lookup` runs after every palette update.
The palette keeps one `Lookup` per key for as long as it stays open: in flight, found, not found or failed.
The same key typed again reads the answer held, and a new opening asks again.
An answer for a key the box no longer holds, or from an older serial, is dropped.
While the read is in flight the list shows a looking up row marked busy in place of the searching line, and the box keeps taking keys.
The key's row stays until its read answers, even when a list loads that issue meanwhile, and the search's matches follow it.
Enter on that row queues the key, and the answer opens it.
A 404, or a project the sidebar does not list, shows a not found row.
Any other failure shows its status on the row and in a message, and a Try again option, `lookup-retry`, sends the read once more.
The key's failure and the search's failure show together, each with its own Try again that sends its own request alone.
A found issue of another sidebar project lists with its project key, and choosing it switches to that project's Issues view before the pane opens.

### Issue commands

Change status S, Assign A, Change priority P, Set epic E and Edit labels L come after the view commands in the registry.
They act on one issue, the target.
The target is the open pane's issue, else the highlighted Issues row, the selected epic, the focused card or the focused Backlog row, in that order.
Ticked rows never make a target, and the footer names it.
`commands::Place.issue` holds the target's facts: the pane state, the leads of its edit screen, and whether its type sits at the standard level.
A pane that shows is judged by its own edit screen.
Any other target is judged by `KeptScreens`, the leads each project and issue type showed in a pane this session, and with none every lead command is offered.
Set epic is not offered for an Epic or a Sub-task, and a pane whose read failed offers none of the five.
With the box empty the offered issue commands sit under the group `On <KEY>`, between Recent and Commands.

Running one sends the target's open intent when no pane shows it, the same intent Enter sends on that row.
A pane that is still reading keeps one `PendingPick` keyed by its generation.
The issue read takes it, and the picker opens when the screen holds the lead.
A failed read, a closed pane, another pane or another command drops it.
A lead command calls `open_lead`, the function the key calls.
Change status raises `Pane.status_ask`, and `Shell::sync_status` focuses the status control when `PaneView.status_ask` rises, so S and the command share the same select and the same pick.

Fuzzy match is in `state/fuzzy.rs`.
Every typed character must appear in the name in order, ignoring case.
The rank is the earliest first hit, then the shortest span, and ties keep the registry order.
The recent list holds five command ids, newest first, shows while the box is empty and clears when the session leaves the main screen.
Commands that need no Jira call run inside the core.
Switch theme and Focus filter go out as `CoreEvent`s through `Cmd::Notify`, because the window owns the theme and the focus.
The theme switch lasts for the session and writes nothing to the config.

## Unconfirmed

The address of Create in the browser, `/secure/CreateIssueDetails!init.jspa?pid=<project id>&issuetype=<type id>`, is the direct link Atlassian documents for Jira Cloud.
No browser login for the sandbox is stored, so the preselection of both the project and the type on Jira's form was not opened on 2026-11-24.
If the form opens with the project only, drop `issuetype` in `create_path` and show "Choose <Type> in Jira's create screen." beside the action while the chosen type requires a locked field.

No create screen of `SCRUM` holds a radio button field on 2026-11-24, so `RADIO_KEY` in `crates/core/src/state/field_kind.rs` is the research key `radiobuttons` and is not observed.
The fixture `createmeta-choice-fields.json` is the fake's own answer for a Story. It holds a `float` Story Points and a paragraph field that the sandbox Story screen does not hold.
The port reads no custom field back, so the sandbox check of each stored value is the QA step of opening the issue in Jira's web view.

The sandbox holds `SCRUM`, and since 2026-11-27 `CASE1` and `OPS`, each with a few issues made for the board check. It holds no `CASE`.
Two answers were open before `CASE1` and `OPS` existed, and the first is still open:

- Whether a company-managed kanban project lands a new Task in its first category `new` status.
- Whether the board of a company-managed project reports `scrum` or `kanban`. The board of the company-managed kanban `OPS` reports `kanban`.

A Task with no assignee key stored no assignee on `SCRUM`, so its default assignee is Unassigned and the `null` case did not differ from it.
Whether `null` keeps a project whose default assignee is a person unassigned is not observed here, and the book decision `an-empty-single-person-is-sent-as-null` rests on Atlassian's documentation.
The fixtures `assignable-people.json`, `user-search.json`, `labels-page.json` and `board-sprints.json` are written from Atlassian's response examples. The port returns typed values, so the live test prints the answers and does not capture raw bodies.
`SCRUM` is team-managed and has no scrum board with sprints, so the active and future sprint read, the Epic picker's open-epics search and the assignable and site people reads were not run against the sandbox.

The live test is `crates/core/tests/live.rs`, behind the feature `live`, and it is ignored.
It runs on request with `JIRA4MANAGER_PROJECT` naming the project to check, and it makes one Task.
The epics check writes nothing.

No live answer lacked `hierarchyLevel`, so the fixture `project-issue-types.json` is written from Atlassian's response example and `GET /rest/api/3/issuetype/project` was not run.
The `SCRUM` epics held no child, so the shape of a child that a `parent` search answers is not observed.
The Epics view was not compared with Jira's web view, because no browser login for the sandbox is stored.
