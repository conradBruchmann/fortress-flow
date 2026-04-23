<!-- Thanks for opening a PR! A short summary helps the review go fast. -->

## Summary

<!-- One or two sentences: what changes and why. -->

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] Frontend still builds: `cd frontend && npm run build`
- [ ] If this touches public behavior: README / ARCHITECTURE.md updated
- [ ] If this adds a node kind: an example workflow in `examples/` is included

## Breaking changes

<!-- If this changes existing behavior in a way that affects users (workflow JSON shape, API endpoint, event schema), describe the migration path. Otherwise write "none". -->

## Notes for the reviewer

<!-- Optional: what parts are tricky, what feedback you're especially looking for, screenshots for UI changes. -->
