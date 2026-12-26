# Codex repository rules

## Build safety (mandatory)

The build host has limited memory and can crash when builds run concurrently.
These rules apply to Codex and any subagents working in this repository.

- Always execute commands that may compile code through the shared runner:
  `scripts/run-build.sh <command> [args...]`, from the intended build directory
  (use the runner's absolute path when working in a subdirectory). For example:
  `scripts/run-build.sh cargo check` or `scripts/run-build.sh pnpm build:front`.
  The runner enforces the branch check, non-blocking shared lock, and
  `CARGO_BUILD_JOBS=1`. Do not override its job limit, bypass the runner, or start
  parallel/background builds inside the invoked command or script.
- `.codex/hooks.json` connects Codex's `PreToolUse` Bash hook to
  `scripts/guard-build.sh`, also used by Claude Code. New or changed Codex hooks
  must be reviewed and trusted by the user before they run; see `.codex/README.md`.
  The guard detects common build commands, not arbitrary script internals or
  aliases. These build rules apply even when hooks are unavailable or untrusted.

- Locally (including self-hosted runners), run compilation only when the current Git branch is
  exactly `develop`. Immediately before running one, verify the branch with
  `git branch --show-current`. If it is not `develop` (including detached HEAD),
  do not run the command; report that verification was skipped because of this
  rule. Do not switch branches merely to bypass the restriction.
- Never run more than one build or compilation-producing command at a time. Do
  not start one in the background, delegate one to a subagent, or launch build
  commands in parallel tool calls.
- Serialize builds across Codex sessions by holding the shared lock
  `/tmp/yuuka-codex-build.lock` for the entire command. Use a non-blocking lock;
  if the lock is already held, skip the build and report that another build is
  active. The shared runner uses the equivalent of:

  ```bash
  flock -n /tmp/yuuka-codex-build.lock -c '<build command>'
  ```

- Treat any command that may compile code as a build for these rules, including
  `cargo build`, `cargo check`, `cargo test`, `cargo clippy`, frontend/package
  build scripts, and compilation invoked indirectly by
  `xtask` or another script.
- For Rust compilation, also limit compiler parallelism to one job, for example
  with `CARGO_BUILD_JOBS=1` or `--jobs 1`.

## Isolated PR validation on GitHub Actions

- `.github/workflows/ci.yml` may compile on GitHub-hosted Ubuntu runners for
  `pull_request` events targeting `develop` / `main`, and pushes to those branches.
  The shared runner recognizes `GITHUB_ACTIONS=true`,
  `RUNNER_ENVIRONMENT=github-hosted`, an allowed event/ref, and HEAD equal to
  `GITHUB_SHA`. Never set these variables locally to bypass branch restrictions.
- PR validation checks the default synthetic merge commit in detached HEAD.
  Never rename a branch to `develop` or check out only the PR head to pass the guard.
- CI still invokes compilation through `scripts/run-build.sh`, uses the shared
  non-blocking lock on its VM, and sets `CARGO_BUILD_JOBS=1`. All compilation steps
  within a validation run are serial. Separate hosted VMs do not share memory.
- CI is a lightweight gate: fmt, cargo-deny, frontend typecheck/lint/tests and
  schema regressions only. Rust clippy/test/build, desktop/Android and frontend
  bundle builds are not run in CI; verify them on `develop` after merging, through
  the shared runner, and fix breakage promptly.
- For PRs targeting `develop`, steps unrelated to the changed files may be omitted
  inside `validate`, as selected by `scripts/ci-scope.sh`. Such omissions do not count
  as skipped validation. Unclassified paths, pushes, and PRs targeting `main` run
  everything. Never use workflow `paths` filters or skip the `validate` job itself.
  When adding a CI step or a new kind of file, update `scripts/ci-scope.sh` too.
- The rules above on `paths` filters and compilation apply to `ci.yml`. Release builds are separate; see below.
- `pr-gate` must run for every PR. Only `validate=success` passes; failure,
  cancellation, skipped, and missing results must not permit merging.
- Require `pr-gate` and an up-to-date branch in GitHub branch protection before
  enabling automated merging. A green gate does not replace CL's review.

## Release builds on GitHub Actions

- `.github/workflows/release.yml` may run release builds on GitHub-hosted Ubuntu runners for
  pushes of `β*` tags, and for PRs that change the packaging files listed in its `paths`
  (build and smoke test only, nothing is published). The shared runner accepts these tags
  under the same conditions as other hosted CI runs.
- Compilation still goes through `scripts/run-build.sh` with `CARGO_BUILD_JOBS=1`, serially.
  Tag builds must not restore a build cache.
- Never attach locally built binaries to a release. Creating tags, publishing releases and
  merging to `main` require the user's explicit approval each time.
- User-visible changes, new settings and migrations need an entry under 「未リリース」 in
  `CHANGELOG.md` in the same PR. See `CONTRIBUTING.md` 「リリース」 for the procedure.
