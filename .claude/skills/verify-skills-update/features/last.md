# See the last run again

The same answer, with the time, without asking anyone. It also counts as having read the news.

## Sub-features

- `last-same` same screen as after the run
- `last-daily` what the daily run did, told once
- `last-never` before the first run

## How to get to it (user POV)

- Type `skills-update last`.

## Driving it with drive

Preconditions: the usual home.

- **Before the first run.** 

  ```sh
  make
  skills-update last   # has "It has not run yet. skills-update"
  ```

- **After the daily run.** No tool is called.

  ```sh
  skills-update --daily   # exit 1 nothing
  cat world:calls   # has "claude"
  forget-calls
  skills-update last   # exit 1 first " 2 failed" has "3 updated  today at" has "map-maker       Its server did not answer."
  picture last
  no-calls
  ```

- **What the daily run did is still told by the next run by hand.** 

  ```sh
  make
  skills-update --daily   # exit 1 nothing
  pause 1.1
  skills-update   # exit 1 has " 3 updated  today at"
  skills-update   # exit 1 no "updated"
  ```

- **Yesterday.** 

  ```sh
  make
  skills-update --daily   # exit 1 nothing
  days-ago 1
  skills-update last   # exit 1 has "yesterday at"
  ```

## Gotchas

- The exit code is the one of the run it shows, so a script can ask later.
