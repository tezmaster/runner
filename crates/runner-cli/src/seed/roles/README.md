# Bundled crew briefs (PORT-08)

Source of truth: `runner-crew` repo, `roles/*.md`. These copies ship
with the CLI so `runner role seed-defaults` works offline.

When a brief changes upstream, copy it here and update the golden
handle list in `src/command/role_seed.rs` tests if (and only if) the
roster itself changed — content edits need no test changes.
