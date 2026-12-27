# Update one, or some

Only the named skills are asked about.

## Sub-features

- `by-name-one` one skill, by its name or an unmistakable beginning
- `by-name-some` more than one
- `by-name-same` says so when it did not change
- `by-name-wrong` a wrong name changes nothing and gets a suggestion
- `by-name-command` `--` for a skill that is called like a command

## How to get to it (user POV)

- Type `skills-update NAME`.
- Copy it from the answer, where it stands behind a failure.

## Driving it with drive

Preconditions: the usual home.

- **One.** The others stay on their old version.

  ```sh
  make
  skills-update sql-coach   # first " 1 updated" has "1.4.0 → 1.5.0" has "Restart Claude Code to use it." no "unchanged" no "team-handbook"
  picture one
  disk   # is sql-coach 1.5.0 is release-notes 2.0.1 is tidy-tests one
  skills-update sql-coach   # first " sql-coach did not change"
  ```

- **Some, one of them broken.** 

  ```sh
  skills-update tidy-tests map-maker   # exit 1 has " 1 failed" has " 1 updated"
  disk   # is tidy-tests two is map-maker 0.8.2 is release-notes 2.0.1
  ```

- **Edited.** It says why nothing happened.

  ```sh
  skills-update my-notes   # first " Left alone" has "my-notes was skipped. You edited it, so your version stays."
  ```

- **The beginning of a name.** Known from the last run.

  ```sh
  skills-update rel   # exit 2 has "No skill is called rel. skills-update all lists them."
  calm
  skills-update   # has " 2 updated"
  skills-update rel   # first " release-notes did not change"
  ```

- **Wrong names.** 

  ```sh
  skills-update sql-coch   # exit 2 has "No skill is called sql-coch. Did you mean skills-update sql-coach?"
  skills-update lst   # exit 2 has "Did you mean skills-update last?"
  skills-update qqqqqq   # exit 2 has "skills-update all lists them."
  skills-update -- last   # exit 2 has "No skill is called last."
  ```

## Gotchas

- The beginning of a name works only after a run that saw the skill. Before that the whole name is needed.
- Skills of one marketplace or repository are asked for together, but only the named one is changed.
