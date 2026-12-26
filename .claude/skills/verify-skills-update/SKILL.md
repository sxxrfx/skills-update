---
name: verify-skills-update
description: Drives skills-update in throwaway homes with stand-ins for claude, codex, gemini, gh, pnpm, git and launchctl, feature by feature, and keeps every answer and a picture of the terminal in dark and light. Use after any change to the program, before saying that a feature works, and when asked to run, try, screenshot or verify skills-update or to see its answer, its daily run or its JSON.
---

# Drive skills-update

The release build runs in a terminal of its own that nobody sees, in a home made for the occasion. `SKILLS_UPDATE_PATH` points it at stand-ins, so no real tool, no real `launchctl` and no server is ever asked. **Never run the program without it here**: it looks in the usual folders by itself and would update the real skills of whoever is logged in.

`features/` has one file for each feature, and those files are the script.

That no skill is left half updated or lost has a skill of its own: `verify-never-half`.

## Launch

```bash
cargo build --release && cargo build --example stand_in
.claude/skills/verify-skills-update/drive launch          # a home with 20 skills, and the line that runs the program in it
.claude/skills/verify-skills-update/drive launch empty    # one without any
```

`examples/stand_in.rs` says at its top how to add skills and make things go wrong.

## Doctor

```bash
.claude/skills/verify-skills-update/drive doctor
```

`ok` in front of every line, or it isn't worth driving.

## Drive

```bash
.claude/skills/verify-skills-update/drive run                # all, four at a time; about 20 seconds
.claude/skills/verify-skills-update/drive run daily nudge    # some
BIN=~/.local/bin/other .claude/skills/verify-skills-update/drive run    # another build
```

One line for each feature: `ok` or `BAD`, and for each step that failed what was wanted and what came. After each feature every skill on the disk has to be whole and no copy may be left over.

## Evidence

`target/evidence/FEATURE/`: `steps.txt` has every step with its whole answer, and the pictures lie beside it. Its first line names the program and the commit. **Look at the pictures** (`Read` them): a step sees words, not a column that is out of line. The folder isn't part of the repository.

## Cleanup

Each feature deletes its homes, also when it fails. After a `kill -9`:

```bash
.claude/skills/verify-skills-update/drive clean
```

## What can't be driven here

- **The real tools and their servers.** The stand-ins write to the disk in the same order as the real ones; `docs/VERIFIED.md` says how that was found out for each.
- **The real launchd.** The job file is read, and a stand-in takes the orders.
- **A power cut.** A killed process is not the same: what was written may still be in memory only.

Say so as "not proven" whenever one of these matters.
