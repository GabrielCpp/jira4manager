# Commit

Load [jira4manager-commit](.claude/skills/jira4manager-commit/SKILL.md) before you stage or commit anything. It holds the
procedure: one concern per commit, the gate before the commit, staging by explicit
path, and a subject release-please can read. The `commit-msg` hook rejects a subject
that breaks it, and `--no-verify` only gets an unreleasable commit in.

---

## The book comes first

Each service has a book under `services/<repo>/<name>/` in the artifacts folder, or
`services/<name>/` in a repository that keeps its book (`book.home: repo`). Below,
`<module>` is `services.<repo>.<name>` or `services.<name>`. The book's Python
states what every endpoint, screen and command does, which rule refuses a call, and
which journeys a user lives through. Its `decisions/` folder says why. Read the book
before the code whenever the question is *what* something does, *why* it is so, or
*how a user reaches it*:

```bash
ostler search "<question>" [--root books,pages,manuals,systems,docs] [--service <module>] [--kind use-case|rule|endpoint|interaction|action|journey|screen|decision|company|team|product|question|event|outside]
ostler book explain <module> <ClassName>       # everything the book says of one element
ostler book decisions <module> [--story <id>]  # each decision and the story behind it
ostler book pages [--level company|team|product]      # the pages above every service, one line each
```

A use case from a manual says on its `status:` line whether the app keeps it. "nothing
found" means no page says it, so the behaviour is undecided. "could not search" means
the search broke, and says nothing about the product.

A grep over source that starts before a search over the book gets it wrong wherever
the code has a legacy twin. Read the code to learn *how it is implemented*. A story
writer and an implementer both read the decisions a story touches before they write.

Four books hold the rules: service, product, team and company. Agents write service
and product pages. People write team and company pages. When two disagree the order
of authority is company, team, product, service decision, story. Report a conflict
and settle neither side.

## A story is done when the book plays it

The story's delta lands in the book in the same change as the code. Finished means
all of:

- Every element the story changed states the new current behaviour.
- Every assumption or tradeoff settled for the story is a file under the
  book's `decisions/`, or a line in the decision that already covers it.
- `ostler book check <module> --app <code repo root>` passes.
- `ostler book run <module>` is green on the story's code.

A service with no book gets a book first, from the okf-book workflow
(`workhorse-okf-book run python_book`) or by hand. The `ostler-book` skill carries
where the book lives, how its branch lands, the format and the bar.

---

## Every build uses one folder

Run `make lint` and `make test` from the repository root. For a narrower build on
Linux, load the build settings first, also from the root:

```bash
root="$PWD"; . scripts/x11-build-env.sh; cargo test -p jira4manager-core --lib
```

Never set `CARGO_TARGET_DIR`, and never run `cargo build`, `test`, `clippy` or `run`
without those settings. Either one starts another full build of every dependency,
which takes minutes and gigabytes. Agents working in parallel share the folder too:
Cargo makes one wait for the other. The settings script deletes stale build output, so
a build needs no cleanup of its own.
