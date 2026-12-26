# For another program

`--json` after any command gives the same answer as data.

## Sub-features

- `json-run` a run
- `json-state` the state, without running
- `json-others` show, all, daily, nudge, help
- `json-errors` errors too

## How to get to it (user POV)

- Type `skills-update --json`.

## Driving it with drive

Preconditions: the usual home.

- **A run and the state.** 

  ```sh
  make
  skills-update state   # is when null
  skills-update --json | cat   # exit 1 is failed.length 2 is updated.length 3 is skipped.length 1 is unchanged 14 is failed.0.name team-handbook is failed.0.needsYou true is failed.0.fix "gh auth login" is failed.1.needsYou false
  skills-update state | cat   # exit 1 is failed.length 2 is updated.length 3 is unchanged 14
  ```

- **The others.** 

  ```sh
  skills-update all --json | cat   # is length 20
  skills-update show sql-coach --json | cat   # is 0.name sql-coach is 0.state updated is 0.from 1.4.0 is 0.to 1.5.0
  skills-update nudge --json | cat   # is needsYou.length 1 is dailyStopped null
  skills-update daily --json | cat   # is at null
  skills-update help --json | cat   # has "skills-update last"
  skills-update sql-coach --json | cat   # is updated.length 0 is unchanged 1
  ```

- **Errors.** 

  ```sh
  skills-update --json --what | cat   # exit 2 has "\"error\": \"There is no --what."
  ```

## Gotchas

- The progress bar goes to standard error and only in a terminal, so `skills-update --json > file` is clean.
- `daily --json` only looks; it never switches anything on.
