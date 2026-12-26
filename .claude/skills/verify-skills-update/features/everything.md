# Update everything

Every plugin and skill of every agent is brought up to date side by side, and one screen says what failed, what changed, and how many did not.

## Sub-features

- `everything-failed` what failed comes first, with a reason and the next step
- `everything-updated` old and new version of each
- `everything-counts` the rest is a count
- `everything-progress` a bar while it works
- `everything-again` a second run has nothing new
- `everything-many` a long list is cut to one screen, with the way to the rest

## How to get to it (user POV)

- Type `skills-update`.

## Driving it with drive

Preconditions: the usual home: 20 skills, three with a new version, one behind a password, one whose server is away, one the user edited.

- **Run.** The bar shows how far it is and is gone at the end.

  ```sh
  make
  rule "gemini => slow 700"
  start skills-update
  wait " of 20"   # has "█"
  picture running
  end   # exit 1 first " 2 failed" has "team-handbook   GitHub asked for a password. gh auth login" has "map-maker       Its server did not answer." has " 3 updated" has "sql-coach       1.4.0   → 1.5.0" has "Restart Claude Code and Codex to use them." has "14 unchanged, 1 skipped because you edited it." no "█" no "of 20"
  picture everything
  disk   # is sql-coach 1.5.0 is release-notes 2.1.0 is tidy-tests two is team-handbook 3.2.0 is map-maker 0.8.2
  ```

- **Again, when all is well.** Nothing is left to do except the one the user edited.

  ```sh
  calm
  skills-update   # has " 1 updated" has "team-handbook   3.2.0 → 3.3.0" has "18 unchanged, 1 skipped"
  skills-update   # first " Nothing new" has "19 unchanged, 1 skipped because you edited it."
  picture nothing-new
  ```

- **Many at once.** Twenty new ones do not fill two screens.

  ```sh
  make empty
  add claude data/skill-a 1.0.0 1.1.0
  add claude data/skill-b 1.0.0 1.1.0
  add claude data/skill-c 1.0.0 1.1.0
  add claude data/skill-d 1.0.0 1.1.0
  add claude data/skill-e 1.0.0 1.1.0
  add claude data/skill-f 1.0.0 1.1.0
  add claude data/skill-g 1.0.0 1.1.0
  add claude data/skill-h 1.0.0 1.1.0
  add claude data/skill-i 1.0.0 1.1.0
  add claude data/skill-j 1.0.0 1.1.0
  add claude data/skill-k 1.0.0 1.1.0
  add claude data/skill-l 1.0.0 1.1.0
  add claude data/skill-m 1.0.0 1.1.0
  add claude data/skill-n 1.0.0 1.1.0
  add claude data/skill-o 1.0.0 1.1.0
  add claude data/skill-p 1.0.0 1.1.0
  add claude data/skill-q 1.0.0 1.1.0
  add claude data/skill-r 1.0.0 1.1.0
  add claude data/skill-s 1.0.0 1.1.0
  add claude data/skill-t 1.0.0 1.1.0
  skills-update   # has " 20 updated" has "and 4 more skills-update all" has "Restart Claude Code to use them." lines 22
  picture many
  skills-update last | cat   # has "skill-t" no "more"
  ```

## Gotchas

- The order is by name inside each part; what needs the user comes before what is tried again by itself.
- Into a pipe nothing is cut.
