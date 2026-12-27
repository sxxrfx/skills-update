# Two at the same time

The daily run and one by hand take turns. The second shows what the first did.

## Sub-features

- `two-runs-wait` the second says that it waits
- `two-runs-share` and does not do it all again

## How to get to it (user POV)

- Type `skills-update` while the daily run is busy.

## Driving it with drive

Preconditions: the usual home with a slow Gemini CLI.

- **Both.** 

  ```sh
  make
  rule "gemini => slow 900"
  start skills-update --daily
  until-calls gemini
  skills-update   # exit 1 has "Another update is running, so this one waits." has " 3 updated" has " 2 failed"
  picture waited
  calls gemini   # lines 2
  end   # exit 1 nothing
  disk   # is sql-coach 1.5.0
  ```

## Gotchas

- Named skills are done after waiting, because the first run may not have had them.
- Two and eight at once, killed and not, are in `tests/answers.rs` and `verify-never-half`.
