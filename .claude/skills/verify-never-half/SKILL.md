---
name: verify-never-half
description: Checks the one promise of skills-update, that a failing, hanging or killed tool never stops the others, never leaves a skill half updated or lost, and is never called fine. It has a TLA+ model, kills at every change of the disk on a computer made of data, real kills of the finished program, and faults planted in the program that the tests have to notice. Use before and after any change to src/keep.rs, src/ask.rs, src/run.rs, src/board.rs, src/sys or src/tools, to the order of copying, writing and putting back, or to what counts as updated, and whenever a skill was found damaged or an answer was wrong.
---

# No skill is left half updated

`NeverHalf.tla` has the promise in parts, under these names:

- **`NeverLost`**: at every moment a whole version is in its place, or a whole copy lies beside a note that the next run follows.
- **`StagedIsAlwaysWhole`**: a skill in git or from `gh` is never half, not even for a moment.
- **`WholeAfterLooking`**: once a run, or a look at the last one, has begun, everything is whole and nobody writes any more.
- **`SaysWhatIsSo`**: *updated* means the new version is there, *unchanged* that its source was asked and had nothing newer. Everything else is a failure, and what could not be put back is named.
- **`EditsStay`**: what the user changed is still theirs.
- **`NeverStuck`**: what was left over can always be put back.
- **`NeverHangs`**, **`EveryRunEnds`**: no tool keeps a run for ever.

**Where whole at every moment can't be had, it is whole at the next look.** Claude Code, Codex, Gemini CLI and `npx skills` write into the real folder, and only into that. If everything is killed in the middle, the folder is half until the next run, `skills-update last`, or the line in a new terminal.

## Run

```bash
./check             # what a change can have touched since it last passed
./check --fresh     # everything
tests/planted       # 63 faults planted in a copy, one at a time, and which test notices each; minutes, so in `mission heavy`
```

Each of them says something the others can't:

| | |
| --- | --- |
| `.claude/skills/verify-never-half/check` | The order is right: the model keeps every promise, and breaks one without each of its guards |
| `tests/core/kills.rs` | The program keeps to that order. It runs in one process on a computer made of data. One run is filmed, and then the program, the tool or both are killed at every change it made, also with several lanes at once |
| `tests/core/same.rs`, `processes.rs` | The made-up disk, git and lock do what the real ones do, and real processes are started and ended as the made-up ones are |
| `tests/real.rs` | The finished program with real processes: one kill, hang, Ctrl-C and second run of each kind |
| `tests/planted` | The tests would notice. Under `guards` it has the guards of the model by the same names |

`tests/planted NAME...` tries only these. `.claude/skills/verify-never-half/check GUARD` prints the steps that break the model without that guard. It needs Java and `~/.cache/tla/tla2tools-1.7.4.jar` (or `TLA_JAR`), and downloads nothing.

## What stands for what

| In the model | In `src/` |
| --- | --- |
| `place`, `list` | a skill's folder; its line in the list of the tool |
| `kind` | `Folder` and `Staged` in `keep.rs` |
| `copy`, `listcopy`, `mark`, `job` | the folder `open/NAME` with `note.json`: `making` while it is called `NAME.new`, `closed` once it is `NAME.old` |
| `Copy`, `CopyList`, `Publish` | `Job::open` |
| `Begin`, `noted` | `pre_exec` in `Mac::run`, which writes the file `tool` |
| `GiveUp`, `SeeEnd`, `EndHelpers` | the loop in `Mac::run`, then `end_group` |
| `Judge` | what each file in `tools/` does with the answer and the disk |
| `UndoPlace`, `UndoList` | `Ctx::undo`, `Kept::put_back` |
| `Take`, `Taken` | `Job::take` |
| `Close`, `Clear` | `Job::close` |
| `Refuse`, `stuck` as an answer | a folder the disk won't let go of, such as one with a locked file: `behind` in `Job`, `Stuck` in `keep.rs` |
| `Start`, `EndLeftover` to `ClearLeftover` | `Store::lock`, `keep::recover` |
| `ToolWrites`, `HelperWrites` | a tool, and what it leaves running |
| `left` | an earlier update of Claude Code that broke off |
| `Edit` | the user |

| Guard | Without it | Where it is |
| --- | --- | --- |
| `CopyFirst` | the tool dies halfway, and there is nothing to put back | `Job::open` |
| `NoteAfterCopies` | killed while copying, and half a copy is put back | `Job::open`, the rename at its end |
| `Lock` | two runs write the same skill | `Mac::lock` |
| `RecoverFirst` | a half skill is copied as if it were whole | `keep::recover`, first in `run::update` |
| `EndLeftover` | a tool that outlived its run goes on writing | `end_leftover` |
| `NumberBeforeStart` | killed right after a start, and nobody knows the tool | `pre_exec` in `Mac::run` |
| `EndHelpers` | the tool has ended, its helper writes on | `group_lives` after the loop in `Mac::run` |
| `TimeLimit` | a hanging tool keeps the run for ever | `call.limit` in `Mac::run` |
| `JudgeByDisk` | a tool says *updated*, and nothing changed | `claude.rs`, `codex.rs`, `gemini.rs`, `judge` in `packed.rs` |
| `FillHoles` | Claude Code takes half a version from an earlier update as it is | `damaged` and `fill` in `claude.rs` |
| `AskSourceFirst` | *already the latest*, though its source was not reached | `good` in `claude.rs` |
| `UntriedIsFailed` | a skill nobody got to counts as unchanged | `Board::finish` |
| `EditsSeenInCopy` | an edit between the look and the copy is overwritten | `edited_since` in `packed.rs`, `status` in `clones.rs` |
| `KeepEdits` | an edit during the update is overwritten | `Job::take` |
| `LookBeforePutBack` | put back twice, which brings the half one back | `in_place` in `Kept::put_back` |
| `PutListBack` | the folder is old and the list says new | `Kept::put_entry_back` |
| `KeepWhatIsStuck` | the old version can't be put back, and its only whole copy is deleted | `behind` in `Job::close` |
| `RenameBeforeDelete` | killed while deleting the copy, which is then put back | `keep::close` |

The model has one skill, no locked files and no other disks, so these guards are only in `tests/planted`:

| Guard | Without it | Where it is |
| --- | --- | --- |
| `EveryJobKnows` | one tool updates several skills, and only the first note knows its number | the notes in `Asker::ask` |
| `MarketKnowsItsTool` | killed while Claude Code refreshes a marketplace, which it then goes on writing | `refreshed` in `claude.rs` |
| `OnlyWhatCanBeEmptied` | the skills program can't delete the old files, and copies the new ones in between | `sys::can_empty` in `packed.rs` |
| `CopyWhatCannotMove` | a write-protected folder can't trade places, so half of it stays | `Kept::put_back` |
| `LastLook` | an edit saved while the copies are made is overwritten | `untouched` in `with_skills` |
| `ClearHalfCopies` | a skill that can't be copied leaves half a copy behind | `Job::open` |
| `CloneKeepsLinks` | the copy of a link is what it leads to | `Mac::copy` |
| `UnlockToRemove` | a copy of something locked stays for ever | `Mac::remove` |

## Bounds

The model: one skill, the daily run and one by hand, three runs, two kills at any moment (of the run alone or with its tool), one edit, a tool that lies, fails, hangs or leaves a helper. The disk refuses once to put something back. Every order within these was tried. `KILLS` and `MOST_RUNS` set others.

The program on a computer made of data: one skill of each of the six kinds, eight skills of two tools, skills on other disks and write-protected ones. It is killed before every change that it or a tool makes, with and without the tool, in one order after another and in three where the lanes take turns by a fixed seed. Repairs are killed too, up to three times in a row. The disk refuses once at every change, and the program breaks once at every change. After each, one look, one quiet run, and a judge that shares no code with the program.

## What it takes for granted

- **The made-up computer does what the real one does.** `same.rs` compares the two after every step of 120 random runs, and in seven states of a clone.
- **A rename is one step**, also when a process is killed in it. That is what macOS promises for `rename` and `renamex_np` on APFS.
- **The stand-ins write in the order of the real tools.** `docs/VERIFIED.md` says how that was found out for each.
- **A power cut is not a kill.** Notes are written with `fsync`, but the copies are not.
- **Nobody else updates the same skill at that moment**, such as Claude Code by itself in the background.
- An edit made while a tool writes into the real folder is lost if that tool overwrites it.

## When something breaks

1. The failing test names the tool, the step and the seed. `check GUARD` prints the order that leads to it in the model.
2. Do the same in `tests/core/kills.rs` or `tests/core/answers.rs`. If it fails there, it is a real fault: keep the test, fix the program, then the model.
3. If the program doesn't do it, the model is wrong. Correct it and the table above. Never widen a promise to make it pass.
4. A new guard gets its name in `NeverHalf.tla` (`Guards` and `Has`), in `tests/planted` with the line that takes it out, and in the table.

## Record

What was last compared with the model, line by line. If one has changed since, compare it again, run `./check --fresh` and `tests/planted`, and only then move the commit.

```bash
git diff --stat 79c1ad1 -- src/keep.rs src/ask.rs src/run.rs src/board.rs src/sys src/tools
```

| Covered | Compared at |
| --- | --- |
| all of `keep.rs` and `ask.rs`; `lock`, `run`, `end_group` in `sys/mac.rs`; `update` and `lanes` in `run.rs`; `finish` in `board.rs`; `cut_off` in `state.rs`; `tools/*.rs` | 79c1ad1 |

Not covered: finding the skills, the words of the answer (`verify-skills-update`), and the real tools themselves.
