# Local CI

The local CI command reads [the workflow](../.github/workflows/ci.yml) and runs its checks with PowerShell 7. Use it only in a trusted checkout. No private runner or external data is provided.

## Running it

From the repository, with Git, rustup, Python 3.12+ and PowerShell 7 (`pwsh`) on `PATH`:

```powershell
git fetch origin                       # so the base below is current
python scripts/aoww.py ci --dry-run    # the jobs and steps that would run (needs PyYAML; downloads nothing)
python scripts/aoww.py ci              # every blocking job
python scripts/aoww.py ci --report     # the same, with the results shown on the pull request
```

- **What is tested:** the committed `HEAD`, in a separate clone. Uncommitted changes are left
  out (the script says so); your own checkout is never cleaned or switched.
- **Pull request or push:** with commits beyond `origin/master` it runs as a pull request whose
  base is their merge base: the commit-message check covers those commits, determinism runs
  `--short`, and the geiger scan runs only when the dependency graph changed. On `master` with
  nothing new, or with `--event push`, it runs as a push to master: every determinism case and
  the geiger scan. `--base REF` changes the base.
- **Choosing jobs:** `--job lint` (repeatable) runs only the named jobs; `--skip real-data-determinism`
  leaves one out. `coverage` is non-blocking on GitHub and runs only when named; `final-accept`
  is manual on GitHub and does not run here.
- **Real-data tests:** `real-data-tests` runs every test that reads the game data, only on a push
  to master. Before merging a change to the simulation, the save format or interface text, run it
  on the branch with `python scripts/aoww.py ci --event push --job real-data-tests`. Its full
  output is in `<work>\target\real-data-tests\real-data-tests.log`, not in the job log.
- **Game data:** `real-data-tests` and `real-data-determinism` need `AOWW_DATA_DIR` set in the shell, for example
  `$env:AOWW_DATA_DIR = 'D:\example-data\game-data'`. Without it that job fails with the same
  message as on the runner.
- **Result:** every step's output is shown live and also kept in `<work>\logs\<job>.log`. A
  summary lists each job as PASS, FAIL or SKIP with its time; the exit status is 0 when nothing
  failed, 1 when a job failed and 2 when the workflow or the setup could not be used.

## Showing the result on a pull request

`python scripts/aoww.py ci --report` also posts the results to GitHub as commit statuses on
`HEAD`, so the pull request lists them with its checks:

- `local-ci/<job>` for each job that runs: pending while it waits or runs, then success or
  failure with its time and, for a failure, the first failing step's name;
- `local-ci` for the whole run, posted only when every blocking job was selected (no `--job` or
  `--skip`), so a partial run never shows as a passing whole. Interrupting the run with Ctrl+C
  marks what had not finished as an error.

Commit statuses are not GitHub Actions, so they use no Actions minutes. Only the state, the job
name, the time and the failing step's name are sent; step output, logs and anything read from the
game data stay on this computer. It needs the GitHub CLI signed in (`winget install GitHub.cli`,
then `gh auth login`) and `HEAD` pushed, since GitHub only accepts a status for a commit it has.
If a post fails, the run carries on and stops posting, with one warning. A newer push gets no
status until you run it again for that commit.

To make merging wait for it, a branch rule on `master` can require the `local-ci` status
(Settings > Rules or Branches on GitHub); that is a repository setting this tool does not change.

## Running jobs side by side

Six jobs run at once by default. Each job has its own clone (`checkout-<job>\`) as well as its
own target directory, so the first run rebuilds the workspace crates. Step output goes to the logs
only; the screen shows each step's name, time and result. Jobs build with `--jobs 4` each, so
memory use grows with the number of jobs. Pass a smaller `--parallel` when other large programs are
running; `--parallel 1` runs them one at a time, in one clone, with the output on screen.

Measured on a 24-thread, 24 GB machine (2026-12-17, script-only changes): a run on a new commit
took about 12 minutes one job at a time and 6.1 minutes with three; repeating the same commit took
about 6 minutes against 1.9.

On the same machine, after a change to a low-level crate (one run each):

| `--parallel` | total | least free memory |
| --- | --- | --- |
| 3 | 6.8 min | 7.9 GB |
| 4 | 5.3 min | 8.0 GB |
| 6 | 4.4 min | 5.4 GB |

Raising each job to `--jobs 12` made no clear difference (6.5 min with 3, 4.4 min with 6).

A job builds in `checkout\` or `checkout-<job>\` depending on `--parallel`, with the same target. When the clone differs from the one that last built there, the tool updates the source file times first, so Cargo rebuilds instead of reusing the other clone's artifacts.

## Where things go

The work folder is `%SystemDrive%\aoww-local-ci` (set `AOWW_LOCAL_CI_DIR` or pass `--work` to move
it). It holds the same layout as the runner's `aoww-ci` folder, kept between runs so later runs
only rebuild what changed:

- `checkout-<job>\` (or `checkout\` with `--parallel 1`): the clone that a job checks out and cleans
  with `git clean -ffdx`;
- `cargo-home\`: a CI-only Cargo home (registry cache, `cargo-deny`, `cargo-geiger`), so your
  `~\.cargo` is not changed;
- `target\<job>\`: one Cargo target directory per job, as on the runner; together they take
  several GB;
- `python-<hash>\`: a virtual environment from `scripts/requirements-dev.txt`, built on the first
  run (it needs the network once);
- `temp\` and `logs\`.

`rustup` installs the pinned toolchain into your existing rustup if it is missing, as the
runner's setup action does. The first run also downloads the crates and builds `cargo-deny` and
`cargo-geiger`.

## Differences from GitHub

- GitHub tests a pull request merged into its base; this tests `HEAD` as committed. Rebase on
  `origin/master` first for the same result.
- `timeout-minutes` is not enforced, and the fork guard has nothing to check.
- Steps that upload artifacts are skipped.
- The script supports only what `ci.yml` uses today (`pwsh` steps, `actions/checkout`, the setup
  action, `actions/upload-artifact`, and the expressions in its conditions). Anything new in the
  workflow stops the run with a message naming it, instead of being skipped quietly;
  `scripts/test_local_ci.py` loads the real workflow, so CI catches that too.

To run it before every push, add `.git/hooks/pre-push` containing:

```sh
#!/bin/sh
exec python scripts/aoww.py ci
```

The hook runs before the commits reach GitHub, so it cannot post statuses; run
`aoww.py ci --report` after pushing for the checks on the pull request.

A full run takes as long as the runner's jobs back to back, so running it by hand before a
pull request may suit better.
