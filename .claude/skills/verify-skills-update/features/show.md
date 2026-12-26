# One skill in full

What changed inside a skill, or the whole error of the tool.

## Sub-features

- `show-updated` the changes, file by file
- `show-failed` reason, next step, and what the tool said
- `show-skipped` why it was left alone
- `show-unchanged` its version

## How to get to it (user POV)

- Type `skills-update show NAME`.

## Driving it with drive

Preconditions: the usual home after a run.

- **Each kind.** 

  ```sh
  make
  skills-update   # exit 1
  skills-update show sql-coach   # has "Updated today at" has "1.4.0 → 1.5.0" has "-Version 1.4.0" has "+Version 1.5.0" has "skills/sql-coach/SKILL.md"
  picture updated
  skills-update show team   # has "Failed GitHub asked for a password. gh auth login" has "claude plugin marketplace update team" has "skills-update team-handbook"
  picture failed
  skills-update show team-handbook | cat   # has "could not read Username for 'https://github.com': terminal prompts disabled"
  skills-update show my-notes   # has "Skipped You edited it, so your version stays."
  skills-update show pdf-tools   # has "Unchanged, 1.0.0"
  ```

- **Wrong.** 

  ```sh
  skills-update show   # exit 2 has "Which one? For example skills-update show sql-coach."
  skills-update show nothing-like-it   # exit 2 has "No skill is called nothing-like-it."
  ```

## Gotchas

- In a terminal long lines are cut at its edge; into a pipe they are whole.
