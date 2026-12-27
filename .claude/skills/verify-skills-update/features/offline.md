# No internet, or nothing to do

One message instead of twenty failures, and a plain sentence when there is nothing.

## Sub-features

- `offline-all` no internet
- `offline-none` no skills
- `offline-no-agent` no agent at all
- `offline-gone` an agent that was removed

## How to get to it (user POV)

- Type `skills-update` without a connection, or on a new computer.

## Driving it with drive

Preconditions: the usual home; an empty one; one without tools.

- **No internet.** 

  ```sh
  make empty
  add claude data/sql-coach 1.0.0 2.0.0
  add codex shell-safety 1.0.0 2.0.0
  add gemini map-maker 1.0.0 2.0.0
  add skills type-hints 1.0.0 2.0.0
  offline
  skills-update   # exit 1 first " No internet, so nothing was updated" has "Your 4 skills are as they were." lines 2
  picture offline
  disk   # is sql-coach 1.0.0 is map-maker 1.0.0
  ```

- **No skills.** 

  ```sh
  make empty
  skills-update   # first " No skills to update" has "Claude Code, Codex and Gemini CLI are installed. None of them has a plugin or a skill"
  picture none
  ```

- **No agent.** 

  ```sh
  make empty
  remove-tool claude codex gemini gh pnpm npx git
  skills-update   # first " No skills to update" has "No agent such as Claude Code or Codex was found on this computer."
  ```

- **An agent that was removed.** Its skills are still there, and nobody can update them. That is said once.

  ```sh
  make
  calm
  skills-update   # has "updated"
  remove-tool gemini
  skills-update   # exit 1 has " 2 failed" has "unit-names   gemini is no longer on this computer."
  picture gone
  skills-update   # first " Nothing new" has "2 skipped"
  skills-update show unit-names   # has "Skipped"
  ```

## Gotchas

- A single tool without a connection is an ordinary failure of its skills.
