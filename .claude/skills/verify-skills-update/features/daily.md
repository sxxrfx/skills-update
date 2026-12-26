# Run by itself every day

launchd starts the program itself at a set time. Nothing else has to be there, Node least of all.

## Sub-features

- `daily-on` on, at 10:00 or another time
- `daily-see` when it runs, and the last 14 days
- `daily-off` off
- `daily-run` the run itself says nothing
- `daily-older` does not start beside the job of the older version
- `daily-stopped` a daily run that no longer runs is said
- `daily-no-launchd` a line for cron instead

## How to get to it (user POV)

- Type `skills-update daily`, `skills-update daily 08:30` or `skills-update daily off`.

## Driving it with drive

Preconditions: the usual home, with a stand-in for `launchctl`.

- **On.** The job starts this program and nothing else.

  ```sh
  make
  skills-update daily   # first " Runs every day at 10:00" has "skills-update nudge" has "skills-update daily off"
  cat Library/LaunchAgents/local.skills-update.daily.plist   # has "release/skills-update</string>" has "--daily" has "<integer>10</integer>" no "node"
  skills-update daily 8:30   # first " Runs every day at 08:30"
  skills-update --daily   # exit 1 nothing
  skills-update daily   # has "14 days: 3 updated, something failed on 1 day" has "█"
  picture daily
  skills-update daily --json   # is at 08:30
  ```

- **It stopped.** Five days later the first line of every answer says so.

  ```sh
  days-ago 5
  skills-update last   # exit 1 first " The daily run stopped 5 days ago" has "skills-update daily 08:30"
  picture stopped
  skills-update nudge   # has "Your skills have not updated for 5 days. skills-update last"
  ```

- **Off.** 

  ```sh
  skills-update daily off   # has "Off. It runs only when you ask."
  skills-update daily --json   # is at null
  ```

- **Beside the older version.** 

  ```sh
  make
  old-daily-job
  skills-update daily   # exit 1 has "The older version of this program still runs every day, and both" has "launchctl bootout"
  picture older
  ```

- **Wrong time, and no launchd.** 

  ```sh
  make
  skills-update daily 25:00   # exit 2 has "25:00 is not a time."
  remove-tool launchctl
  skills-update daily   # exit 1 has "This system has no launchd." has "crontab -e" has "0 10 * * *"
  ```

## Gotchas

- Only ever driven with the stand-in for `launchctl`. The real launchd was not asked.
