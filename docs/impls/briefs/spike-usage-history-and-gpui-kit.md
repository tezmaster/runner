# Mission brief: spike — token history for every runtime, and gpui-kit adoption

Branch `spike/usage-history-and-gpui-kit`, worktree
`/Users/terrynovis/runner-monitor-ui/.worktrees/spike-usage-history-and-gpui-kit`,
cut from `fork/main` (9754ef56).

This is a **spike**: answer two questions with evidence and a working
prototype where cheap. It does not ship. No PR, no push, no merge.

## Question 1: can Runner read per-session token use for every runtime?

### What exists

`crates/runner-daemon/src/ops/mission/budget.rs` works out a mission's share
of a plan allowance from tokens. It does this through the `TokenHistory`
interface in `crates/runner-daemon/src/runtimes/mod.rs`, which returns
`TokenScan { by_session, calls }`. Only **Muse** implements it today
(`runtimes/muse/mod.rs`). Claude Code, Codex, Antigravity and the rest have
`usage.rs` files that read plan windows, not per-session tokens.

`by_session` keyed by session is effectively per slot, because each mission
slot is one session. So the question is whether the other runtimes can fill
`TokenHistory`.

### Candidate

[ccusage](https://github.com/ccusage/ccusage) (MIT, Rust workspace under
`rust/`) parses local session logs with adapters for Claude, Codex, Copilot,
Gemini, Grok, OpenCode, pi, Antigravity and others, and ships pricing
snapshots.

### Do

1. Read ccusage's Rust crates (`ccusage-core`, `ccusage-adapter-all`, the
   `claude` and `codex` adapters, `ccusage-pricing-snapshots`).
   - Can they be used as a **library** from `runner-daemon` (API surface,
     dependencies, MSRV, licence of every transitive crate)?
   - Or should we port only the log formats?
2. For **Claude Code** and **Codex**, determine from real local logs:
   - where the session logs live;
   - how a log maps to the session key Runner already stores for a slot;
   - which token fields exist (input, output, cached read and write);
   - timestamps;
   - how compaction, resume and fork affect the totals.
3. **Prototype:** implement `TokenHistory` for Claude Code and Codex, either
   using ccusage or ported, behind the existing interface. Add unit tests on
   synthetic log fixtures. Never commit real log content; invented fixtures
   only.
4. **Validate** on this machine: for one real recent session per runtime,
   compare the prototype's totals with ccusage's CLI output (`npx ccusage` or
   the Rust binary). Record each difference and its cause.
5. Note which of Antigravity, Copilot, OpenCode and pi could follow the same
   route, and the effort for each.
6. Pricing: say whether ccusage's pricing snapshots could turn tokens into
   money per slot, how fresh they are, and how they would be updated.

### Answer with

- A table per runtime: feasible yes/no, accuracy against ccusage, gaps,
  effort.
- Library versus port recommendation, with dependency and licence findings.
- Whether Muse is missing from ccusage and should be offered upstream.

## Question 2: should Runner adopt gpui-kit?

### Candidate

[gpui-kit](https://github.com/longbridge/gpui-kit) (Apache-2.0) provides
GPUI components: dialog, table, virtual list, chart and plot, diff, tabs,
settings, stepper, progress, tag, notification and more. It pins
`gpui-pre =0.3.12`; Runner pins `=0.3.7`.

### Do

1. List what changed in `gpui-pre` between 0.3.7 and 0.3.12 that affects
   Runner (breaking API, platform crates, Windows and Linux).
2. Try the upgrade **in this worktree only**. Bump `gpui-pre` and its platform
   crates to 0.3.12, then run `cargo check --workspace`. Record every break,
   group them, and estimate the fix effort. Fix as far as is cheap. Do not
   chase it beyond a day of work; the size of the break is the finding.
3. Independently, assess **copying** the components we would need (table,
   dialog, chart, diff, stepper, tag) into Runner on 0.3.7. How much of
   gpui-kit's base and theme layer comes with them? How do they map onto
   Runner's `theme::` tokens and existing `ui::` components such as
   `ui::overlay::Modal`?
4. Check that gpui-kit's components respect light and dark themes and that
   their licence (Apache-2.0, and `LICENSE-DOCS.md`) allows copying with
   notice.

### Answer with

- Upgrade effort (none, small, medium or large) with the list of breaks.
- Copy effort per component, and the theme-mapping approach.
- A recommendation: upgrade, copy, or neither. Include risks to existing
  surfaces and to upstream merges, since upstream pins 0.3.7.

## Output

- **Write the findings to**
  `/Users/terrynovis/runner-monitor-ui/.private/product/spikes/usage-and-gpui-kit.md`.
  This path is outside the worktree and is not tracked by git; that is
  intended.
- Prototype code stays committed on this branch, which is local only. Do not
  push it or open a PR. Fold this brief into the first commit.
- Reviewer:
  - checks the findings against the code and the measured numbers;
  - checks licence claims, including transitive dependencies;
  - confirms no real log content entered fixtures or the findings;
  - confirms nothing was pushed.

## Rules

- **No app launch.** It isn't needed, and launching a rebuilt development app
  restarts the development daemon this mission runs on.
- Prefer `cargo check -p <crate>`. Run `make prune` after heavy builds.
- Copyleft code (GPL, AGPL, LGPL) must not be copied or added as a dependency.
- Read real local agent logs only to measure. Do not paste their contents into
  messages, fixtures or the findings; report counts and field names only.

## Authorisation

The crew is to be confirmed by Terry before start. It may commit on this
local branch only: no push, no PR, no merge, and no changes to other worktrees.
