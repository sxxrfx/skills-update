# A run that was cut off

After a power cut or `kill -9`, the first look puts everything back.

## Sub-features

- `cut-off-look` `last` puts it back and says so
- `cut-off-nudge` so does the line in a new terminal
- `cut-off-again` the next run starts clean

## How to get to it (user POV)

- Kill the terminal window during a run, then type `skills-update last`.

## Driving it with drive

Preconditions: one Gemini extension; the tool hangs after it has cleared the old folder.

- **Kill it, then look.** 

  ```sh
  make empty
  add gemini map-maker 1.0.0 2.0.0
  rule "gemini => hang-at 4"
  start skills-update
  until-half map-maker
  kill
  skills-update last   # first " The last run was cut off" has "What it left half done has been put back."
  picture cut-off
  disk   # is map-maker 1.0.0
  calm
  skills-update   # has " 1 updated" has "1.0.0 → 2.0.0"
  ```

- **Kill it, then open a terminal.** 

  ```sh
  make empty
  add gemini map-maker 1.0.0 2.0.0
  rule "gemini => hang-at 4"
  start skills-update
  until-half map-maker
  kill
  skills-update nudge
  disk   # is map-maker 1.0.0
  ```

## Gotchas

- Every single step is killed in `tests/kills.rs`; see `verify-never-half`.
