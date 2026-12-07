# AGENTS.md

Hard rules for humans and coding agents in this repo.

- Never build, test or run emulators or simulators on a developer's machine. GitHub Actions compiles and tests everything. Commit, push to `master`, and read the results with `gh run`.
- The main branch is `master`.
- Commit small changes with a short conventional message. No attribution lines.
- Comments are 1-2 lines and state a non-obvious constraint.
- Docs read like a competent human wrote them: direct, concrete, no marketing filler.
- Dead code is deleted. No speculative abstractions.
- Every behaviour change needs a test. A test is seen to fail once before it counts.
- An operation resolves exactly once: success, a coded failure, or a cancel. It never hangs.
- Status claims in README and docs must match what CI runs. A claim with no passing run is unverified.

## Firebase invariants

- The pure tier and the native tier stay separate. A product that only exists natively fails with `core/unavailable` in the pure tier; it never fakes an answer.
- The Rust crates and the TSX package keep the same codes, names and behavior. A behavior change lands in both, with a test in both.
- No real credentials, project ids, or SDK configs. Tests use the `demo-nsh` emulator suite and the fake fixtures in `fixtures/`; `native/` reads only those.
- Never log tokens, passwords, API keys, or message bodies. Error messages name codes, not secrets.
- The TSX package's nshm manifest is `tsx/nsh.json` because the workspace root is not a Cargo package and `nsh add` requires a `#[native_module]` at a Cargo crate root. The root `nsh.json` stays the repository export map; keep the two export maps identical.
- `examples/demo` is the user-facing app. `examples/tsx-app` is the test harness and `examples/rust-app` is the Rust app. Do not turn the demo into a test harness.

## Releasing

Add a `## [X.Y.Z] - YYYY-MM-DD` entry at the top of `CHANGELOG.md` and push to `master`. The Changelog Release workflow bumps the versions, tags `vX.Y.Z`, creates the GitHub release with that entry as its notes and publishes the 13 crates to crates.io. Do not bump versions or push tags by hand. A crates.io version cannot be replaced, so CI must be green before the entry lands. To finish a release that stopped halfway: `gh workflow run changelog-release.yml`, or `gh workflow run publish.yml -f tag=vX.Y.Z` for an older tag.
