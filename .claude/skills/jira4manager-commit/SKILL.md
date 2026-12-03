---
name: jira4manager-commit
description: "Load before you stage, commit or push anything. The procedure every finished change lands under: look at the tree first, one concern per commit, the gate before the commit, staging by explicit path and never `-A`, a Conventional Commits subject release-please can read with the scope vocabulary and the story-id footer, and the commit kept local on the current branch."
metadata:
  name: commit
  generated_by: farrier
  source: library/skills/method/commit/SKILL.md
  resolve: "farrier source .claude/skills/jira4manager-commit/SKILL.md"
  do_not_edit: "generated — run the `resolve` command below for this machine's editable source path, edit that, then `make agent-install` to regenerate"
  tags: [git, process]
---

# Commit

Land the work that is finished right now. Not the session's whole diff — the
concern that just became complete.

## 1. Look at the tree before you touch it

```bash
git status --porcelain
git diff
```

Someone else may be writing here. A concurrent agent, a background run, or the
human may own some of these paths. Anything you did not change is not yours to
commit — leave it, and say so if it blocks you.

## 2. Split into one concern per commit

If what is uncommitted spans a fix, a refactor and a doc change, that is three
commits, not one. The reason is mechanical, not aesthetic: release-please reads
one type per commit, so a batch ships under whichever label you picked and the
other concerns ship under a version that does not describe them — or do not ship
at all.

Split first, then label.

## 3. Run the gate, before the commit

Run the repo's gate, not just the test you were staring at:

```bash
make lint
```

plus the affected test package.

Run `ruff format` only when the repo's gate runs it. On a tree that is not formatted
with it, the formatter rewraps unrelated lines. Use `ruff check --fix` instead.

A change that touches only comments, docstrings or markdown runs `make lint` and no test
suite, because a prose edit cannot change behaviour.

## 4. Stage by explicit path

```bash
git add path/to/changed.py path/to/test_changed.py
```

When the index already holds entries that are not yours, such as another agent's renames,
a plain `git commit` takes the whole index. Commit with `git commit --only -- <paths>` and
check `git show --stat HEAD` afterwards.

Never `git add -A`, `git add .`, or `git commit -a`. Those sweep in whatever else
is in the tree — and in a repo several processes are editing, that silently takes
someone else's half-finished work and makes it vanish from *their* `git status`.

## 5. Write the subject release-please can read

```
<type>(<scope>): <lowercase imperative description>

<optional body, wrapped at 72 columns, explaining why — not what>

Story: <story id>
```

| Subject                                           | Effect on the package named by the scope |
| ------------------------------------------------- | ---------------------------------------- |
| `feat:`                                           | minor bump                               |
| `fix:` / `perf:` / `refactor:`                    | patch bump                               |
| `<type>!:` or a `BREAKING CHANGE:` body paragraph | major bump                               |
| `docs:` `test:` `build:` `ci:` `chore:`           | **no release at all**                    |

- **types**: `feat` `fix` `perf` `refactor` `docs` `test` `build` `ci` `chore`
  `revert`. Pick by what the change *is*, not how large it is — a rename, a move
  or an extraction is `refactor`, never `feat`.
- **scope**: the *package* that gets released, not the module inside it. One
  tracked top-level directory — the repo's tracked top-level directories — or one of
  `deps`, `release`, `ci`. Omit the parentheses
  entirely for a repo-wide change.
- Subject ≤ 72 characters, no capital first word, no trailing period.
- **story id**: every commit that answers a tracked piece of work carries its
  identifier as a footer at the **end of the message**, spelled exactly as the
  block above and nowhere else. Not in the subject — those 72 characters belong
  to the type, the scope and the description release-please reads, and a
  bracketed id both eats a fifth of them and says the same thing twice. One
  spelling is the whole point: the footer is a key git itself parses
  (`git log --format=%(trailers:key=Story)`), it is what tooling joins a commit
  to its story by, and a second copy in another shape is a second thing to keep
  in sync. The link then survives a rebase, a squash and a changelog render, and
  the commit is findable from the story months later without a full-text search.
  Do not invent one: a change with no story behind it — a drive-by typo fix, a
  release chore — omits the footer rather than making an id up, because a wrong
  id points a reader at somebody else's work.
- **no angle-bracket token**: the subject and a `BREAKING CHANGE:` paragraph hold no
  `<name>`. release-please copies both into the release pull request and reads the
  token as an HTML tag, and every package listed after it can lose its tag and its
  upload. Write `NAME` or `{name}`. The body and the trailers may keep them.
- **trailer block stays contiguous**: a trailer added after the story id, such
  as an attribution line like `Co-Authored-By:`, goes directly under it with no
  blank line in between. Git's trailer parser reads only the last contiguous
  run of `key: value` lines in the message. A blank line before
  `Co-Authored-By:` ends that run one line early, so the story id trailer above
  it stops parsing, even though it still reads fine on the page.

A repaired defect labelled `chore:` ships to nobody, and the omission surfaces
weeks later as a bug report against a version that never contained the fix.

The `commit-msg` hook derives those scopes from the tracked top-level
directories, so a new package needs no edit, and it rejects a subject that
violates any of this. A generated message — an editor's *Generate commit
message*, an agent's — only ever biases toward the format; the hook is what
makes it hold. `--no-verify` is not a way to get a commit in; it is a way to get
an unreleasable commit in.

## 6. Stay on the branch you are on

Do not create a branch, switch branches, or open a PR unless you were asked to.
The work goes onto whatever branch is checked out.

When you land a branch onto main, rebase it onto main's tip, run the gate on the rebased
tip and fast-forward with `git merge --ff-only`. Make no merge commit, because many
agents land work concurrently and merge commits braid the history. If main moves again,
rebase again. Rebase stacked branches in dependency order.

## 7. Keep your commit local by default

You may be working in a local repository or one with a remote so keep your commit local by default.
