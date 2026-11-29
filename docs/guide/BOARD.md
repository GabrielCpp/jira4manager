# Work on the project board

A project's board shows its issues in the columns of the project's Jira board.
On a scrum board it shows the active sprint.

## Before you start

Sign in, as the [quick start](../../README.md#quick-start) shows.
In the fake Jira, the Squad Delivery `MULTI` project has a scrum board whose active sprint holds issues.
The Case Platform `CASE` project has a scrum board whose active sprint holds no issue.

## See the active sprint

1. In the sidebar, click the project, then click Board beneath it.
   A project you opened before returns to the view you last used.
2. The board line in the header names the board, its kind and the active sprint with its end date.
   For example: "Jira board MULTI scrum · Scrum · MULTI Sprint 1, ends Nov 30".
3. The columns are the board's own columns, each with a card count.
   The cards are the issues of the active sprint.
4. Click a card to open the issue in the detail pane.
   From the keyboard, click an empty spot on the board, press Tab to reach a card, and press Enter.

## What you can meet

- **No issue in the sprint.** Every column shows a count of 0, and a line names the sprint: "No issue in Sprint 14 is in a board column yet".
- **No active sprint.** The board says "No sprint is active on this board." and offers Open in browser, which opens the project in Jira so you can start a sprint there.
  To see this state in the fake, start it with `make fake-jira FAKE_SCENARIOS="--scenario multi-mix --scenario multi-no-sprint"` and open the `MULTI` board.
- **Jira cannot be reached.** The board says "The board could not be loaded" with the reason, and the top bar reads "Refresh failed".
  Click Try again once Jira answers.
