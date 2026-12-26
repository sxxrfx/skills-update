# Every skill and its version

The whole list by agent.

## Sub-features

- `all-list` name, version, and what became of it
- `all-empty` no skills yet

## How to get to it (user POV)

- Type `skills-update all`.

## Driving it with drive

Preconditions: the usual home after a run.

- **The list.** 

  ```sh
  make
  skills-update   # exit 1
  skills-update all   # has " Claude Code" has " Codex" has " OpenCode" has " Cursor" has " Gemini CLI" has " Shared" has "my-notes       " has "skipped  You edited it" has "failed  Its server did not answer." has "pdf-tools      1.0.0"
  picture all
  skills-update all --json   # is length 20
  ```

- **Before any run.** 

  ```sh
  make empty
  skills-update all   # has " No skills to update"
  ```

## Gotchas

- *Shared* is `~/.agents/skills`, which more than one agent reads.
- It is as old as the last run; it asks nobody.
