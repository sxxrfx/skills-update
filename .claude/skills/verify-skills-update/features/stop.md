# Stop it halfway

Ctrl-C ends the tool that is running, puts its skill back, and says how far it was.

## Sub-features

- `stop-whole` every skill is whole
- `stop-says` how many were checked
- `stop-last` the ones left are named as not checked

## How to get to it (user POV)

- Press Ctrl-C while it runs.

## Driving it with drive

Preconditions: one skill of each kind; Gemini CLI hangs after it has cleared the old folder.

- **Stop.** 

  ```sh
  make empty
  add claude data/sql-coach 1.0.0 2.0.0
  add codex shell-safety 1.0.0 2.0.0
  add gemini map-maker 1.0.0 2.0.0
  rule "gemini => hang-at 4"
  start skills-update
  wait "2 of 3"
  until-half map-maker
  press ctrl-c
  end   # exit 130 has "Stopped. 2 of 3 were checked. The others are as they were."
  picture stopped
  disk   # is sql-coach 2.0.0 is shell-safety 2.0.0 is map-maker 1.0.0
  skills-update last   # has "1 not checked, because the run was stopped. skills-update"
  skills-update show map-maker   # has "Not checked, because the last run was stopped."
  ```

- **Go on.** 

  ```sh
  calm
  skills-update   # has " 1 updated" has "map-maker" has "2 unchanged"
  ```

## Gotchas

- A tool that ignores a polite request to stop is killed two seconds later, with everything it started.
