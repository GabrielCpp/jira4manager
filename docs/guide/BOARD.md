# Work on the project board

A project's board shows its issues in the columns of the project's Jira board.
On a scrum board it shows the active sprint.
When a project has several Jira boards, you choose which one shows.

## Before you start

Sign in, as the [quick start](../../README.md#quick-start) shows.
In the fake Jira, the Squad Delivery `MULTI` project has a scrum board whose active sprint holds issues.
The Case Platform `CASE` project has a scrum board whose active sprint holds no issue.

## See the active sprint

1. In the sidebar, click the project, then click Board beneath it.
2. The board line, after the last tab under the header, names the board, its kind and the active sprint with its end date.
   For example: "Jira board MULTI scrum · Scrum · MULTI Sprint 1, ends Nov 30".
3. The columns are the board's own columns, each with a card count.
   The cards are the issues of the active sprint.
4. Click a card to open the issue in the detail pane.
   From the keyboard, click an empty spot on the board, press Tab to reach a card, and press Enter.

## Choose another board

A project with several Jira boards turns the board line into a picker, marked with ▾.
A project with one board shows a plain line.
In the fake Jira, Squad Delivery `MULTI` has three boards: MULTI scrum, MULTI flow and MULTI lite.

1. Click the board line, or focus it and press Enter.
   The list shows every board of the project with its kind, and marks the current one.
2. Click a board, or move with Up and Down and press Enter.
   Esc closes the list and keeps the current board.
3. The chosen board loads in place of the prior one, with its own columns.
   A scrum board adds its active sprint to the board line.

The app remembers the board for each project.
After you quit and start the app again, the project's Board shows the board you chose.

## What you can meet

Each fake state below needs its own fake.
Stop the running fake, start it with the line given, then open the project's Board and click its refresh icon in the top bar.

- **No issue in the sprint.** Every column shows a count of 0, and a line names the sprint. The fake's CASE board reads "No issue in Sprint 14 is in a board column yet".
- **No active sprint.** The board says "No sprint is active on this board." and offers Open in browser, which opens the project in Jira so you can start a sprint there.
  To see this state in the fake, start it with `make fake-jira FAKE_SCENARIOS="--scenario multi-mix --scenario multi-no-sprint"`, open the `MULTI` board and choose MULTI scrum.
- **Jira cannot be reached.** The board says "The board could not be loaded" and "Jira could not be reached", and the top bar reads "Refresh failed".
  Click Try again once Jira answers.
- **The chosen board could not be loaded.** The picker still lists every board.
  Click Try again, or choose another board.
  To see this in the fake, start it with `make fake-jira FAKE_SCENARIOS='--scenario multi-mix --scenario "board-unreadable=MULTI lite"'` and choose MULTI lite.
- **The project's board list could not be loaded.** The board shows no picker and offers Try again.
  To see this in the fake, start it with `make fake-jira FAKE_SCENARIOS="--scenario multi-mix --scenario board-list-fails=MULTI"`.
