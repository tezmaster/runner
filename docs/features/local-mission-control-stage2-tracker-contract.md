# Local Mission Control — Stage 2: tracker contract

**Status: draft for review.** This is a local Markdown ticket with no GitHub
issue, like [Stage 1](local-mission-control-stage1.md). Nothing here is
approved for implementation until Terry signs it off.

## Motivation

Stage 1 reads a project's tickets by recognising one team's habits: files
named `issues/CR-*.md`, a `Status:` line, and the words that team uses. Run
live on the Refinement project, every one of 634 tickets landed in Backlog:
the reader expected `status:` at the start of a line, while the files say
`- Status: done`; it treated only `closed` as finished, while the tracker uses
`done` and `wontfix`; and it took the whole file name as the ticket id, so no
mission ever linked. A narrow fix taught the reader that dialect, but every
new user brings another one.

To offer Mission Control as a product, the board needs a contract instead of
guesses: a documented ticket format, a small per-project mapping for teams that
already have their own vocabulary, honest diagnostics when a file does not
meet the contract, tools that make adopting it easy, and a seam for trackers
that are not Markdown at all.

## Goals

- A new user can point Runner at a project and get a correct board, or a
  precise list of what to fix, within a minute.
- Existing Markdown trackers keep working without being rewritten.
- Agents create tickets in the contract format by default.
- No ticket silently lands in the wrong lane because a field was unreadable.
- GitHub Issues (and later others) can feed the same board without changing
  the snapshot the app consumes.

## Non-goals

- Editing tickets from the board, drag and drop, dispatch or answering
  questions. The board stays read-only; editing is a later stage with its own
  spec.
- A Runner-owned ticket database as the source of truth (see Decisions).
- Rewriting anyone's tickets without an explicit, previewed confirmation.

## Behaviour

### 1. Ticket format

A ticket is one Markdown file. Its structured fields live in YAML front
matter; the body is free-form Markdown shown in the details modal.

```markdown
---
id: CR-42
title: Widget is called twice
status: open            # mapped to a lane through the project's vocabulary
severity: should-fix    # free text; the vocabulary may rank it
blockers: []            # list of strings; empty means unblocked
ready: false            # optional explicit readiness
labels: [perf]          # optional
---

## Problem
...
```

Field rules:

| Field | Required | Notes |
| --- | --- | --- |
| `id` | No | Defaults to the id pattern applied to the file name. Must be unique. |
| `title` | No | Defaults to the first `# ` heading with a leading id and separator stripped. |
| `status` | Yes | Unknown values are a diagnostic, never a silent Backlog. |
| `severity` | No | Shown as a chip; ranked colour only when the vocabulary ranks it. |
| `blockers` | No | A non-empty list puts an open ticket in Blocked. |
| `ready` | No | `true` puts an open, unblocked ticket in Ready. |

**Legacy fallback.** A file without front matter is read with the Stage 1
rules as tightened in the board polish mission: case-insensitive `Name: value`
lines, allowing list markers and bold. The diagnostics mark such tickets as
"legacy format" (an info note, not a warning) so a team can see what
`migrate` would change. Front matter always wins when both are present.

### 2. Project configuration

An optional `.runner/tracker.toml` in the project root. With no file, the
defaults below apply and most projects need nothing.

```toml
[source]
kind = "markdown"              # "markdown" now; "github" in a later slice
paths = ["issues/*.md", "issues/archive/*.md"]
exclude = ["issues/README.md", "issues/ARCHIVE.md"]
archive = ["issues/archive"]   # anything here is Closed regardless of status

[ids]
pattern = "^(?<id>[A-Z]+-\\d+)"   # applied to the file stem when id is absent

[status]
closed  = ["closed", "done", "wontfix", "won't fix", "resolved"]
verify  = ["verify", "verification", "review", "land", "landing"]
ready   = ["ready", "todo"]
open    = ["open", "in-progress", "backlog", "new"]

[severity]
high   = ["critical", "blocker", "must-fix", "high", "major"]
medium = ["should-fix", "medium"]
low    = ["nit", "low", "minor", "consider"]
```

Rules:

- Matching is case-insensitive and ignores a trailing parenthetical
  (`done (landed)` is `done`).
- A status in none of the lists is a diagnostic ("unknown status `parked`"),
  and the ticket goes to Backlog with that warning on its card, never silently.
- `open` is listed only so known-open values do not raise diagnostics; it adds
  no lane of its own.
- The config is read on every snapshot; a malformed file is a source-health
  warning and the defaults apply, as with any other bad source.
- Lane precedence is unchanged from Stage 1. The vocabulary only decides which
  facts a ticket asserts; a pending Runner question is still the only way into
  Needs you.

### 3. Diagnostics

Every problem is a source-scoped health entry naming the file, the field and
what was expected. The board's bottom strip already lists them; Stage 2 adds a
per-card warning dot for tickets with their own diagnostics and an info count
for legacy-format files.

| Code | Severity | Example message |
| --- | --- | --- |
| `missing_status` | warning | `CR-12: no status field` |
| `unknown_status` | warning | `CR-12: unknown status "parked" (add it to [status] in .runner/tracker.toml)` |
| `duplicate_id` | warning | `CR-12 is defined by two files: a.md, b.md` (both shown, neither merged) |
| `bad_front_matter` | warning | `CR-12: front matter is not valid YAML (line 4)` |
| `id_unresolved` | warning | `notes.md: no id field and the file name does not match the id pattern` |
| `legacy_format` | info | `CR-12: legacy field lines, no front matter` |
| `config_invalid` | warning | `.runner/tracker.toml: [status].closed must be a list` |

### 4. CLI

All commands act on the project of the current directory, or `--project`.
They share the daemon's reader, so the CLI and the board can never disagree.

- `runner tracker check [--json]` lists every diagnostic and a lane summary.
  Exit status is non-zero when a warning exists, so it can run in CI.
- `runner tracker init` writes `.runner/tracker.toml` with defaults inferred
  from the existing files (paths, id pattern, the status and severity words it
  finds, each placed in the list it most likely belongs to, with a comment for
  anything it could not place). It never overwrites an existing config.
- `runner ticket new <title> [--severity …] [--status …]` writes the next free
  id as a contract-format file and prints its path.
- `runner tracker migrate` converts legacy-format files to front matter. It
  previews by default (a per-file diff summary and the total); `--write`
  applies it; nothing is changed without `--write`. It moves recognised field
  lines into front matter, leaves the body otherwise untouched, keeps the file
  name, and skips any file it cannot convert cleanly, listing it.

`init`, `new` and `migrate --write` are the only commands that write project
files, and only when a person or an agent explicitly runs them. The board and
`check` stay read-only.

### 5. Agent guidance

A bundled `runner-tickets` skill describes the format, the `runner ticket new`
command and `runner tracker check`, so agents in a mission create and update
tickets in the contract format and can validate their own edits.

### 6. Ticket sources

The daemon reads tickets through a `TicketSource` trait that yields records
(id, title, fields, source location) and diagnostics. The Markdown reader is
the first implementation. The snapshot, lanes and app are unchanged by which
source is configured.

A GitHub Issues source is the intended second implementation, in its own slice:
status from a configured label prefix or open/closed state, severity and
blockers from labels, read-only through the user's existing `gh` auth, with
rate limits and offline state reported as source health. It is listed here to
shape the trait, not approved for implementation.

## Decisions

- **Markdown stays the source of truth; no SQLite tracker.** The Refinement
  failure was a reader problem, not a storage problem. Markdown keeps tickets
  in git, reviewable with code, and editable by any agent with plain file
  writes. A database would make Runner the tracker's owner and force every
  agent through a Runner API. If large projects make snapshots slow, add a
  cache rebuilt from the files, never authoritative.
- **Front matter over a custom line syntax.** It is the common convention for
  structured Markdown, every editor and GitHub render it, and it removes the
  bullet, bold and spacing ambiguities that caused the Stage 1 failure.
- **Diagnostics over defaults.** An unreadable status is shown, not guessed.
- **Kanbots** remains an interaction reference; its SQLite store and editing
  model are not adopted.

## Open questions

1. Config location: `.runner/tracker.toml` in the project, or a project setting
   stored by Runner? The file is recommended because it travels with the repo
   and the team.
2. Should `init` and `migrate` be offered from the app (with the same preview)
   or stay CLI-only in Stage 2?
3. Is a GitHub Issues source wanted before editing, or after?
4. Severity ranks: are three levels enough, or should the vocabulary allow an
   ordered list?

## Implementation slices

1. Front matter parsing, the config file with defaults, the vocabulary, and the
   diagnostics model; legacy fallback preserved. Daemon and protocol only.
2. `runner tracker check` and `runner tracker init`.
3. Card-level diagnostic dots and the legacy-format info count in the app.
4. `runner ticket new`, `runner tracker migrate`, and the `runner-tickets` skill.
5. The `TicketSource` trait with Markdown behind it (a refactor of slice 1 if
   not done there).
6. Separately specified: GitHub Issues source.

## Validation

- Fixture projects for: contract format; legacy format (a synthetic copy of the
  Refinement shape, not the real files); mixed; a custom vocabulary; unknown
  status; duplicate ids; bad YAML; bad config; empty project.
- Unit tests for every diagnostic code and for config defaults.
- `migrate`: golden tests on the preview and the written output, an
  idempotency test (a second run changes nothing), and a test that it never
  writes without `--write`.
- `init`: inference tests on each fixture; never overwrites.
- CLI and board agree: a test that `tracker check --json` and the snapshot
  report the same lanes and diagnostics for each fixture.
- Live QA: a fresh project from `init` plus `ticket new`; a migrated legacy
  project before and after; the Refinement project read without migration
  showing correct lanes and legacy info notes.
