# The Jira calls behind each view

This note lists every Jira Cloud request the release 1 app makes, view by view. Each view of the [milestone mockups](../milestones/0001-issues-epics-and-board/mockups/) appears here with the reads that draw it and the writes its actions send. A coder builds `jira-api`, `FakeJira` and the wiremock tests from this list. A request that appears nowhere here is a request the app must not make.

The facts behind each call, with their Atlassian sources, are in three research notes:

- [platform-research-2026-11-17.md](../milestones/0001-issues-epics-and-board/artifacts/platform-research-2026-11-17.md): auth, search, rate limits.
- [jira-work-model-research-2026-11-18.md](../milestones/0001-issues-epics-and-board/artifacts/jira-work-model-research-2026-11-18.md): epics, statuses, transitions, boards and sprints.
- [jira-fields-research-2026-11-18.md](../milestones/0001-issues-epics-and-board/artifacts/jira-fields-research-2026-11-18.md): create and edit metadata, field kinds, value shapes, user and label search.

A call marked UNCONFIRMED rests on a fact no official page states. The first story that makes the call checks it on the sandbox site and records the result in `docs/ARCHITECTURE.md`.

## Conventions every call follows

- **Base URL.** `https://<site>.atlassian.net`. In tests, `jira-api` takes any base URL, so wiremock and the local fake Jira answer on `http://127.0.0.1:<port>`.
- **Auth.** HTTP Basic with the email and API token, and `Accept: application/json` on every request. The token never reaches a log.
- **Two paging styles.** Token paging sends `nextPageToken` and stops when the answer has `isLast` set to true or holds no token. It applies to `POST /rest/api/3/search/jql` and the `/rest/software/1.0/` issue lists. Offset paging sends `startAt` and `maxResults` and stops on `isLast` or when `startAt + values` reaches `total`. It applies to every other list.
- **Page size.** Issue lists ask for 100 issues a page and stop at 1,000. The Issues view, the open epics, the done epics and an epic's children each stop at 1,000 too, and the Load more button of each asks the next 1,000 of the same chain. The progress read of the epic rows still stops at 1,000 children an epic. createmeta asks for 200 fields a page, its maximum. User searches ask for 50. The label list asks for 1,000 a page and reads every page once a session. The Issues view reads them again after a Refresh.
- **Issue fields.** A list requests only the fields its rows or cards show. These are the row fields: `summary`, `status`, `issuetype`, `priority`, `assignee`, `parent`, `labels` and `updated`. A list of sprint or backlog issues adds the Sprint field's id.
- **Batches.** A sprint move or a backlog move sends at most 50 issues a call. A `parent in (...)` search sends at most 100 keys a query.
- **Retries.** On 429 with a whole-number `Retry-After` of 30 seconds or less, `HttpJira` retries its other GET requests up to 4 attempts. Any other `Retry-After` fails at once with HTTP 429. The core retries each search page, issue read, picker read, board read and PUT edit itself, up to 4 attempts. A search page repeats on the same token. `HttpJira` never retries a create, a transition or a move.
- **Errors.** A 4xx answer is read as `{"errorMessages": [...], "errors": {"<fieldId>": "..."}}`. Field errors go to their fields and the rest to the view's error.

## Session

| When | Request | What it gives the view |
| --- | --- | --- |
| Sign in, and each launch | `GET /rest/api/3/myself` | The user's `accountId` and display name for the sidebar footer and the confirmation. A 401 or 403 means rejected credentials. |
| After sign-in | `GET /rest/api/3/project/search?startAt=0&maxResults=100&orderBy=name` | The sidebar's projects: `key`, `name`, `id`, `style` and `simplified`. The app pages until `isLast`. |
| First Labels picker of the session | `GET /rest/api/3/label?startAt=0&maxResults=1000` | The site's labels for the label field. The app pages through every label once per session, sends no `query`, and narrows them locally as the manager types. |

## Project configuration

The app reads these once per project, the first time any of its views opens, and keeps them for the session. Refresh reads them again.

| Request | What it gives |
| --- | --- |
| `GET /rest/api/3/project/{key}/statuses` | Each issue type's statuses with their categories. Issues groups by category. The status filter and the status picker list these names. |
| `GET /rest/api/3/issue/createmeta/{key}/issuetypes` | The types the user can create, with their ids and `hierarchyLevel`. Level 0 types fill the type filter and the create dialog. Level 1 types are the epic types. UNCONFIRMED: that each item carries `hierarchyLevel`. If it does not, `GET /rest/api/3/issuetype/project?projectId={id}` supplies it. |
| `GET /rest/agile/1.0/board?projectKeyOrId={key}` | The project's boards: `id`, `name` and `type`. Several boards turn the board line into a picker. |
| `GET /rest/agile/1.0/board/{boardId}/configuration` | The columns with their statuses, the board filter's id, and the estimation field. A kanban board's "Backlog" column holds its backlog statuses. |
| `GET /rest/agile/1.0/board/{boardId}/sprint?state=active,future` | The sprints of a scrum board, with `name`, `state`, `startDate`, `endDate` and `goal`. They fill the header line, the sprint sections and every sprint picker. |

## Issues view

| When | Request | What it gives |
| --- | --- | --- |
| Open | `POST /rest/api/3/search/jql` with `jql: project = CASE AND statusCategory != Done ORDER BY priority DESC, updated DESC` and the row fields | The open list, grouped by status. It pages by token to 1,000 rows. Load more continues the same chain. |
| Open | `POST /rest/api/3/search/jql` with `jql: project = CASE AND issuetype in (<level 1 type ids>) ORDER BY updated DESC` and `summary`, `status` | The epic chips on rows. |
| Show done issues | `POST /rest/api/3/search/jql` with `statusCategory = Done` and `updated >= -30d` | The done list, a chain of its own with its own end. |
| Tick a type, a person, an epic, a label, a priority or a status, or type a text, after a 300 ms pause | The open search again, with `issuetype in (<ticked ids>)`, `(assignee in (<accounts>) OR assignee is EMPTY)`, `(parent in (<epic keys>) OR parent is EMPTY)`, `labels in (<names>)` or `labels = <name> AND labels = <name>`, `priority in (<names>)`, `status in (<names>)` and `text ~ "<text>*"` after the project clause, each only while it is set, and the done search too while it shows | The rows of the whole project that match the types, the people, the epics, the labels, the priorities, the statuses and the text. "No label" joins the label clause with `OR labels is EMPTY` under both matches. A key typed whole reads `(key = <KEY> OR text ~ "<KEY>*")`. Jira answers 400 for a type id, an account, an epic, a priority or a status it does not know, and the view keeps its rows and shows the refusal. |
| Open the Assignee picker for the first time after a sign in or a Refresh | `GET /rest/api/3/user/assignable/search?project=CASE&maxResults=50&startAt=<people so far>`, page after page until one answers nobody new | Every person who can be assigned in the project. The picker shows none of them until the last page lands. A page that fails closes the picker and raises a line with Try again. |
| Open the Epic picker for the first time after a sign in or a Refresh | `POST /rest/api/3/search/jql` with `jql: project = CASE AND issuetype in (<level 1 type ids>) AND statusCategory != Done ORDER BY key ASC` and `summary`, `status`, to its last page by token, then the same with `statusCategory = Done` | Every epic of the project, open ones first. The picker shows none of them until the last page lands. A project with no level 1 type sends no search. |
| Open the Label picker for the first time after a sign in or a Refresh | `GET /rest/api/3/label?startAt=<labels so far>&maxResults=1000`, until a short or empty page | Every label of the site. The picker reads again after a Refresh, and the create dialog keeps its one read per session. |
| Open the Priority picker for the first time after a sign in or a Refresh | `GET /rest/api/3/priority/search?startAt=<priorities so far>&maxResults=50`, until `isLast` is true or a page is empty | Every priority of the site, in the order Jira answers. |
| Open the Status picker for the first time after a sign in or a Refresh | `GET /rest/api/3/project/{key}/statuses` | Every status of the project, once for each name, by category and then by name. |
| Refresh | The reads above, again, with each picker reading again on its next open | Fresh rows. The previous rows stay on screen until the answer arrives. An open picker keeps its list until it is closed and opened again. |

The Issues view sends no count request.

## Epics view

| When | Request | What it gives |
| --- | --- | --- |
| Open | `POST /rest/api/3/search/jql` with `jql: project = CASE AND issuetype in (<level 1 type ids>) AND statusCategory != Done ORDER BY updated DESC` and the row fields, a page of 100 and then by token to 1,000 rows | The open epic rows. Load more continues the same chain 1,000 rows at a time. |
| Each page of epics lands | `POST /rest/api/3/search/jql` with `jql: parent in (<epic keys>)` and `status` only | The progress bars of the epics that page added, counted by status category. Up to 100 keys per query. |
| Show done epics | The same search with `statusCategory = Done`, as its own chain | Done epics, with their children counted the same way. The done list ends and loads more apart from the open list. |

## Detail pane

| When | Request | What it gives |
| --- | --- | --- |
| Open an issue | `GET /rest/api/3/issue/{key}?fields=*all&expand=names,schema,editmeta` | The values of every field, each field's display name and schema, and the edit screen's fields with their `allowedValues` and `operations`. This one call draws the title, description, paragraph fields and the properties column. |
| Open an epic | `POST /rest/api/3/search/jql` with `jql: parent = KEY ORDER BY status` and the row fields, a page of 100 and then by token to 1,000 rows | The Child issues section and its progress label. Load more continues the same chain 1,000 rows at a time. |
| Open an issue, beside the issue read | `GET /rest/api/3/issue/{key}/comment?orderBy=created&startAt=<n>&maxResults=100`, paged from `startAt` equal to the comments received so far, until a page comes back empty or the comments received reach `total` | The Comments section: each comment's `author`, `created`, `updated` and ADF `body`. The header reads `total`. The pane draws without waiting for it, and a failed page fails the whole read. The app sends no comment write. |
| Status picker opens, or S | `GET /rest/api/3/issue/{key}/transitions?expand=transitions.fields` | The statuses the workflow allows from here, and each transition's required screen fields. |
| Assignee picker, typing | `GET /rest/api/3/user/assignable/search?issueKey={key}&query=<text>&maxResults=50` | People who can be assigned this issue. |
| Other user field picker, typing | `GET /rest/api/3/user/search?query=<text>&maxResults=50` | People on the site. Jira can still refuse one when the field is limited to some groups. |
| Labels picker, typing | none | The labels the session read, narrowed locally by a case-insensitive substring. A new string becomes a new label when saved. UNCONFIRMED: implicit creation and the no-spaces rule. |
| Select, multi-select, priority, components, versions | none | The options come from `allowedValues` in the issue's `editmeta`. |
| Epic picker, once per open | `POST /rest/api/3/search/jql` with `jql: project = {key} AND issuetype in (<epic type ids>) AND statusCategory != Done ORDER BY key ASC`, paged. When the project open could not read the issue types, `GET /rest/api/3/issue/createmeta/{key}/issuetypes` comes first. | The project's open epics. Typing narrows them locally. |
| Add existing opens, and each text typed in its box | `POST /rest/api/3/search/jql` with `jql: project = {key} AND issuetype in (<standard type ids>) [AND <text clause>] AND statusCategory != Done ORDER BY key ASC` and the candidate fields, token paged to 1,000 rows | The candidates that match the text, outside the epic's own children. |
| Sprint picker, once per open | `GET /rest/agile/1.0/board?projectKeyOrId={key}`, then `GET /rest/agile/1.0/board/{boardId}/sprint?state=active,future&startAt=<n>` for the first board when it is scrum, paged until `isLast` | The sprints the issue can move to. Typing narrows them locally. |

Writes from the detail pane:

| Action | Request |
| --- | --- |
| Edit the title, description, a paragraph or text field, a number, a date, a user, a select, a multi-select, priority, components or versions | `PUT /rest/api/3/issue/{key}` with `fields: {<fieldId>: <value>}`, in the value shape the field research lists. Description and paragraph fields send ADF. Answers 204. |
| Add or remove labels | `PUT /rest/api/3/issue/{key}` with `update: {labels: [{add: "x"}]}` or `{remove: "x"}`. |
| Set the epic | `PUT /rest/api/3/issue/{key}` with `fields: {parent: {key: "CASE-100"}}`. |
| Clear the epic | `PUT /rest/api/3/issue/{key}` with `fields: {parent: null}`. A team-managed project answers 204 to `update: {parent: [{set: {none: true}}]}` and keeps the parent. A company-managed project is unchecked. |
| Change status | `POST /rest/api/3/issue/{key}/transitions` with `transition: {id}`. Answers 204. A transition with a required field and no default is not sent, and the browser is offered. |
| Pick a sprint | `POST /rest/agile/1.0/sprint/{sprintId}/issue` with `issues: [key]`, or `POST /rest/agile/1.0/backlog/issue` for Backlog. |
| Add existing child, remove a child | `PUT /rest/api/3/issue/{childKey}` setting or clearing `parent`, one call per child. |
| After any write | `GET /rest/api/3/issue/{key}?fields=<the changed field>,updated` | Confirms the value Jira kept and the new `updated` time. |

## Command palette

| When | Request | What it gives |
| --- | --- | --- |
| Commands, Go to project, and Go to issue with an empty box | none | The palette lists registered commands, the sidebar's projects, and the loaded issues most recently updated. |
| Go to issue, a text with a letter or a digit, after a 300 ms pause | `POST /rest/api/3/search/jql` with `project = <KEY> AND <text clause> ORDER BY updated DESC`, `maxResults` 20, the row fields and `project`, no page token | At most 20 matches of the whole project in any status, newest change first. One search per pause, never a second page. A 400 on a text that reads as a key asks again without the key. Any failure shows its status and a Try again option. |
| Go to issue, a complete key that no loaded issue holds, at once | `GET /rest/api/3/issue/{key}?fields=<row fields>,project` | The issue and its project. One read per key for as long as the palette stays open. A 404, or a project the sidebar does not list, reads as no issue under that key. Any other status shows a Try again row. |

## Create dialog

| When | Request | What it gives |
| --- | --- | --- |
| The dialog opens, and each time a type is chosen, a return to a type read before included | `GET /rest/api/3/issue/createmeta/{key}/issuetypes/{typeId}?startAt=0&maxResults=200` | The create screen's fields in order, with `required`, `schema`, `allowedValues`, `hasDefaultValue` and `defaultValue`. The app pages until `total` and keeps no earlier answer, so every choice reads again (book decision `a-create-screen-is-read-on-every-choice`). |
| A user, label, select or epic field opens | The same reads as the detail pane, with `project={key}` in place of `issueKey` for the assignee | The picker's options. |
| Create | `POST /rest/api/3/issue` with `fields: {project: {key}, issuetype: {id}, summary, description (ADF), <each filled field>}` | Answers 201 with `id` and `key`. A 400 maps `errors` to fields and `errorMessages` to the dialog. |
| After 201 | `GET /rest/api/3/issue/{key}?fields=<row fields>` | The new row, inserted into the open view. |

The dialog sends Epic Name only when createmeta lists it as required. It sends the Sprint field only when the create screen holds it. The app finds the Sprint field by `schema.custom` `com.pyxis.greenhopper.jira:gh-sprint`, never by name.

## Board view

| When | Request | What it gives |
| --- | --- | --- |
| Open a scrum board | `GET /rest/agile/1.0/board/{boardId}/sprint?state=active`, then `GET /rest/software/1.0/sprint/{sprintId}/issue?jql=project = <KEY> AND status in (<statuses of every column>)&fields=<card fields>&maxResults=100`, token paged | The first active sprint, then its cards of this project in rank order. No active sprint sends no issue read. |
| A filter of the bar, 300 ms after the last key and at once for a removed value or Clear filters | The same issue read, restarted with `AND <filter clauses>` after the status clause, in the order type, epic, label, assignee, priority, status, text | The cards that match, token paged to 1,000. A text that holds an issue key also asks for it, and a 400 asks again without the key. |
| Open a kanban board | `GET /rest/software/1.0/board/{boardId}/issue?jql=status in (<statuses of the visible columns>)&fields=<row fields>&maxResults=100` | The cards outside the backlog. The list ignores the board's kanban sub-filter, so a configuration with a `subQuery.query` adds `AND (<subQuery.query>)` to the `jql`. |
| Drop a card on a column | `GET /rest/api/3/issue/{key}/transitions?expand=transitions.fields`, then `POST /rest/api/3/issue/{key}/transitions`, then after a 204 `GET /rest/api/3/issue/{key}?fields=status,updated` | The offer read is sent once, with no 429 retry. The target is the first status of the column, in configuration order, that an offered transition reaches. The read-back settles the card. |
| Open or refresh the Board view | `GET /rest/agile/1.0/board?projectKeyOrId={key}`, then `&startAt=<boards read>` until a page says `isLast: true` or adds no new board | Every board of the project, for the picker. |
| Switch boards | `GET /rest/agile/1.0/board/{boardId}/configuration`, then for a scrum board `GET /rest/agile/1.0/board/{boardId}/sprint?state=active`, then the issue pages above. No board list. | The other board's columns and cards. |

## Backlog tab

| When | Request | What it gives |
| --- | --- | --- |
| Open on a scrum board | `GET /rest/agile/1.0/board/{boardId}/sprint?state=active,future`, then `&startAt=<sprints read>` until a page says `isLast: true` or adds no new sprint | The active sprints, then the future ones, each with its name, dates and goal. |
| Open on a scrum board | `GET /rest/software/1.0/sprint/{sprintId}/issue?jql=project = <KEY>&fields=<row fields>&maxResults=100`, token paged, for each active and future sprint | One section per sprint, in rank order. |
| Open on a scrum board | `GET /rest/software/1.0/board/{boardId}/backlog?jql=project = <KEY>&fields=<row fields>&maxResults=100`, token paged | The Backlog section. |
| A filter of the bar | The same section reads, each restarted with `AND <filter clauses>`, one search per section and one for the kanban backlog, which sends the clauses to its fallback search too | The rows that match in each section, token paged to 1,000. One refused read changes no section. |
| Open on a kanban board | `GET /rest/agile/1.0/board/{boardId}/configuration`, then `GET /rest/software/1.0/board/{boardId}/backlog?fields=<row fields>&maxResults=100`, token paged, with no `jql` | The issues of the Backlog column, in rank order. A column with no status sends no list read. |
| Open on a kanban board, when the column holds two or more statuses and the Issues view has not read the project's | `GET /rest/api/3/project/{key}/statuses`, beside the list read | The names of the column's statuses, for a status no row holds too. A failure does not fail the load. |
| The kanban backlog list answers 400 on its first page | `GET /rest/api/3/filter/{filterId}`, then `POST /rest/api/3/search/jql` with `jql: (<filter jql without its ORDER BY>) AND status in (<backlog column status ids>) ORDER BY Rank ASC`, the row fields and `maxResults: 100`, token paged | The same rows. On `CASE1`, with its backlog off, the list answered 400 on 2026-11-29 and this search answered 200. UNCONFIRMED: what the list answers with the backlog on. |
| Move one issue to a sprint, by drag, Move to or M | `POST /rest/agile/1.0/sprint/{sprintId}/issue` with `issues: [key]`, one call naming one key, never retried | Answers 204. The app then reads the source section's list and the destination's again. A refused call moves nothing. |
| Move one issue to the backlog, by drag, Move to or M | `POST /rest/agile/1.0/backlog/issue` with `issues: [key]`, one call naming one key, never retried | The same answer and the same two reads. |
| Move to board, kanban | The transition reads and write of the board drop | The issue's status becomes the first board column's status. |

## Requests the app never makes

- `GET /rest/api/3/search` and `GET /rest/api/3/issue/createmeta` with `expand`. Both are removed or deprecated.
- `/rest/agile/1.0/board/{id}/issue`, `/board/{id}/backlog` and `/sprint/{id}/issue`. The `/rest/software/1.0/` lists replace them.
- `/rest/agile/1.0/epic/...` calls, the Epic Link and Parent Link fields, and Rank. Rank is internal to Jira Software.
- Any request that creates or edits a project, a board, a sprint, a field, a screen or a version.
