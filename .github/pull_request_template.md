## What and why

<!-- What does this change for the person using Moth, and why? Link the issue it closes. -->

## Areas touched

<!-- Which parts of Moth does this change (sync, connectors, watcher, frontend, Android, core logic,
build, ...)? Each one needs two clean review rounds before it merges into main (CONTRIBUTING.md). -->

## Review log

<!-- Maintainers: the review log lines (round and slice) for the areas above. -->

## Tests run

- [ ] `cargo test` (moth-core and src-tauri)
- [ ] `cargo clippy --all-targets -- -D warnings` (moth-core and src-tauri)
- [ ] `npm --prefix app run typecheck && npm --prefix app run lint && npm --prefix app test`
- [ ] Regenerated `app/src/bindings/` are committed (if Rust types changed)
- [ ] Tried in the running app (say where: Linux, Windows, Steam Deck, Android)

## Checklist

- [ ] Pure logic is in `moth-core`, with tests
- [ ] The crate README says why, where the code alone does not
- [ ] AI tools used for this change are named here (or none were used)
- [ ] I have signed the CLA (the bot asks on your first pull request)
