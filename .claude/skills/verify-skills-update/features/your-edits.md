# Your own edits stay

A skill the user changed is never written over.

## Sub-features

- `your-edits-clone` a clone with changes
- `your-edits-packed` a skill from `gh` or `npx skills`
- `your-edits-undone` it is updated again once the change is gone

## How to get to it (user POV)

- Change a file of a skill, then run `skills-update`.

## Driving it with drive

Preconditions: a home with a skill in git, one from `gh` and one from `npx skills`.

- **Edit all three.** 

  ```sh
  make empty
  add clone .codex/skills/tidy-tests one one
  add gh .claude/skills/colour-check one one
  add skills type-hints one one
  skills-update   # first " Nothing new" has "3 unchanged"
  edit .codex/skills/tidy-tests/guide/a.md
  edit .claude/skills/colour-check/guide/a.md
  edit .agents/skills/type-hints/guide/a.md
  newer .codex/skills/tidy-tests .claude/skills/colour-check type-hints
  skills-update   # first " Nothing new" has "3 skipped because you edited them."
  picture edited
  cat .codex/skills/tidy-tests/guide/a.md   # has "my own words"
  cat .claude/skills/colour-check/guide/a.md   # has "my own words"
  cat .agents/skills/type-hints/guide/a.md   # has "my own words"
  ```

## Gotchas

- For `gh` and `npx skills` the program compares with what it saw in its last run, so an edit made before its very first run is not noticed.
