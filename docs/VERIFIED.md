# What was checked, and what was not

Checked on 27 December 2026 at commit `79c1ad1`, with Rust 1.98.1 on macOS 27.4 (arm64). Everything ran in throwaway homes with
stand-ins for `claude`, `codex`, `gemini`, `gh`, `pnpm`, `npx` and `launchctl`, and without network. `git` was the real one
in the tests of the finished program, with its sources on the same disk.

`./check` proves all of it again, and `./check --fresh` also what has not changed since.

## The promise

> One failing, hanging or killed tool never stops the others, never leaves a skill half updated or lost, and is never
> called fine.

| How | What came out | Again |
| --- | --- | --- |
| The TLA+ model: two runs, two kills at any moment, an edit, a disk that refuses, and a tool that lies, fails, hangs or leaves a helper | It holds in all 190,260 states, and each of its 18 guards taken out breaks a promise | `.claude/skills/verify-never-half/check` |
| The program on a computer made of data, killed before every change that it or a tool makes to the disk, with and without the tool | Whole again at the next look, at all 5,354 moments | `cargo test --bin skills-update kills::` |
| The same with a repair that is killed too, a disk that refuses, a fault in the program itself, and an edit saved, each at every change | Whole, and never called fine | the same command |
| The made-up disk, git and lock against the real ones | They agree after every step of 120 random runs, and in seven states of a clone | `cargo test --bin skills-update same::` |
| The finished program with real processes: tools that die, hang, leave helpers or outlive it, `kill -9`, Ctrl-C, four runs at once | Ten tests pass | `cargo test` |
| 63 faults planted in the program, among them every guard of the model | The tests noticed 57. The other six have a test since then ([below](#do-the-tests-notice)) | `tests/planted` |

The moments, by what was killed:

| | Moments |
| --- | --- |
| One skill of every kind, the program killed alone or with the tool | 1,535 |
| The same, with every agent on a disk of its own | 1,535 |
| Eight skills of two tools | 1,264 |
| Skills that are write-protected | 594 |
| Only the tool, which dies or hangs while the program goes on | 426 |

**Where whole at every moment can't be had.** Claude Code, Codex, Gemini CLI and `npx skills` write into the real folder and
only there. If the program is killed together with such a tool, that folder can be half until the next `skills-update`,
`skills-update last`, or new terminal with `skills-update nudge`. Clones and skills from `gh` are whole at every moment.

## Every feature

Each is tested in one process, in `tests/core`, and was driven once more on the release build, in a terminal of its own that
nobody sees, with `.claude/skills/verify-skills-update/drive run`. That keeps every answer, and a picture in a dark and a
light terminal.

| Feature | Steps | |
| --- | --- | --- |
| [Update everything](../.claude/skills/verify-skills-update/features/everything.md) | 38 | works |
| [Update one, or some](../.claude/skills/verify-skills-update/features/by-name.md) | 17 | works |
| [See the last run again](../.claude/skills/verify-skills-update/features/last.md) | 20 | works |
| [One skill in full](../.claude/skills/verify-skills-update/features/show.md) | 12 | works |
| [Every skill and its version](../.claude/skills/verify-skills-update/features/all.md) | 9 | works |
| [Run by itself every day](../.claude/skills/verify-skills-update/features/daily.md) | 25 | works |
| [One line in a new terminal](../.claude/skills/verify-skills-update/features/nudge.md) | 23 | works |
| [Your own edits stay](../.claude/skills/verify-skills-update/features/your-edits.md) | 15 | works |
| [Two runs at the same time](../.claude/skills/verify-skills-update/features/two-runs.md) | 10 | works |
| [Stop it halfway](../.claude/skills/verify-skills-update/features/stop.md) | 17 | works |
| [A run that was cut off](../.claude/skills/verify-skills-update/features/cut-off.md) | 21 | works |
| [No internet, or nothing to do](../.claude/skills/verify-skills-update/features/offline.md) | 27 | works |
| [Color, width and pipes](../.claude/skills/verify-skills-update/features/looks.md) | 20 | works |
| [Help and mistakes](../.claude/skills/verify-skills-update/features/help.md) | 9 | works |
| [JSON for another program](../.claude/skills/verify-skills-update/features/json.md) | 12 | works |
| All | 275 | |

## Every fault that was found

Each has a test in `tests/core` that failed before it was mended.

| Fault | Now | Test |
| --- | --- | --- |
| Killed while one tool updated several skills: only the first knew the tool, which went on writing into the others | The tool is ended before anything is put back | `a_run_is_killed_with_several_skills_of_one_tool` |
| When the old version could not be put back, its only copy was deleted | The copy stays, and the answer names the skill | `a_version_that_cannot_be_put_back_is_kept` |
| A locked file in a skill: the skills program can't delete it and mixes old and new files | The skill fails before anything is touched | `a_locked_file_stops_only_its_own_skill` |
| `gh` skills on another disk could not be swapped | The copy is made on that disk | `a_run_is_killed_with_skills_on_other_disks` |
| An edit was forgotten after a run without the tool, in a second folder, or behind a link | It stays | `an_edit_is_remembered_through_a_run_without_its_tool`, `an_edit_in_the_second_folder_of_a_skill_stays`, `a_skill_that_is_a_link_to_your_own_folder_stays` |
| Two runs with different `XDG_STATE_HOME` did not know of each other | One lock, whatever the terminal has set | `two_runs_take_turns_and_the_second_shows_the_first` |
| Lists that could not be read, errors in what Codex answers, and a plan of `gh` that was not carried out counted as fine | Failures | `a_list_that_cannot_be_read_is_a_failure`, `a_damaged_list_is_a_failure`, `an_error_in_what_codex_answers_is_a_failure`, `a_plan_is_not_a_result` |
| Two plugins with the same name were mixed up | Told apart by their marketplace | `plugins_with_the_same_name_are_told_apart` |
| A source that went back or was rewritten was never updated again | Followed | `a_source_that_was_rewritten` |
| Names with escape codes could steer the terminal | Shown as plain text | `nothing_in_a_skill_can_steer_the_terminal` |
| A dead link in a plugin, or a `.DS_Store` in the notes, looked like damage | Ignored | `a_dead_link_in_a_plugin_is_not_damage`, `a_note_of_the_finder_is_not_a_cut_off_run` |

The last seven were found by the tests on the computer made of data. The tests before them had not seen these:

| Fault | Now | Test |
| --- | --- | --- |
| Killed while Claude Code refreshed a marketplace: nobody knew that it still wrote | It has a note like every other tool | `a_run_is_killed_at_any_moment` |
| A write-protected skill can't trade places with its copy, so half of it stayed | The copy is copied back | `a_run_is_killed_with_write_protected_skills` |
| An edit saved while the copies were made was overwritten by the skills program | A last look before it starts | `an_edit_before_the_skills_program_starts_stays` |
| Half a copy stayed when a skill could not be copied | Thrown away | `a_skill_that_cannot_be_copied_is_left_alone` |
| A run that showed the answer of another one still counted as running | It ends like any other | `two_runs_take_turns_and_the_second_shows_the_first` |
| After Ctrl-C a clone gave a wrong reason | Not checked, because you stopped it | `stopping_leaves_everything_whole_and_says_how_far_it_was` |
| Progress lines of `pnpm` were given as the reason of a failure | The line with the error | `an_unknown_reason_is_the_line_that_names_the_error` |

## Do the tests notice?

63 faults were planted in a copy of the program, one at a time. For comparison the same faults went through the 56 tests of
the answers that these tests replace.

| | Planted | Noticed now | Noticed before |
| --- | --- | --- | --- |
| Guards of the promise | 26 | 24 | 9 |
| Update everything, by name, stop, offline | 11 | 11 | 10 |
| The last run, one skill, every skill, cut off | 7 | 5 | 5 |
| Daily, and the line in a new terminal | 6 | 6 | 6 |
| Your edits, two runs at once | 5 | 5 | 2 |
| Color, width, help and JSON | 8 | 6 | 4 |
| All | 63 | 57 | 36 |

- **Before, eight more ended in a time limit** on a busy computer. That shows nothing, so they aren't counted.
- **The old kill tests are not in the last column.** They noticed 19 of 20 guards, in runs of minutes.
- **The six that were missed have a test now, written after this run and not planted again:** `NumberBeforeStart`,
  `EveryJobKnows`, `FailedLooksFine`, `CutOffIsNotSaid`, `WideLettersCountOnce` and `CommandIsMissing`. To see it for
  yourself, run `tests/planted` with these names.

## How long the tests take

Each was timed once with `./check`, on a Mac that other work kept 74 to 87% busy, so on a calm one it takes less. The time
in the queue of that Mac isn't counted.

| | Before | Now |
| --- | --- | --- |
| Everything again, nothing changed | 291 s, without one part | 0.03 s |
| One line changed in `src/keep.rs` | Not timed | 15 s |
| From nothing: build, all tests, all features | 312 s, without that part | 100 s |

- **Before** is the sum of the parts at commit `3fb9d67`. Without that part: taking 20 guards out of the real program did not
  end in the time it had. `tests/planted` replaces it, and isn't in `./check` either.
- **0.03 s** is one comparison of all files with those of the last run that passed, which `mission once` on that Mac remembers.
  Without `mission` everything runs.
- **15 s** are building the tests, clippy, 88 tests in one process (5 s) and ten with real processes (4 s). The model and the
  comparison with the real disk don't read that file, so they don't run.
- **100 s** can't get much shorter: the model tries every order (19 s), 15 features are driven in a real terminal, and the rest
  is mostly the compiler.

## Numbers

| | Old | New | |
| --- | --- | --- | --- |
| A run with nothing new | 583 ms (533–744) | 92 ms (85–100) | 6× |
| The same, when every tool takes 250 ms | 5,151 ms (4,924–5,347) | 550 ms (539–590) | 9× |
| The first run ever, with four new | 1,112 ms (729–4,473) | 540 ms (369–2,176) | 2× |
| Start, `help` | 73.9 ms (68–122) | 2.5 ms (2.3–11.3) | 30× |
| Memory of the program itself | 43.2 MB (42.2–44.2) | 3.6 MB (3.6–3.6) | 12× |
| Installed, with the Node it needs | 80.4 MB | 0.87 MB | 92× |
| Installed, without Node | 0.015 MB | 0.87 MB | 60 times more |
| Lines of code | 302 | 4,068 | 13 times more |

The times and the memory were taken at commit `3fb9d67`, before the last seven faults were mended.
[BUDGET.md](BUDGET.md) says what limits each.

## How the stand-ins were made

They write to the disk in the order of the real tools. That order was found out in throwaway homes or from public source:

| Tool | How |
| --- | --- |
| Claude Code 2.1.354 | Run in a throwaway home with marketplaces on the same disk. It says *already at the latest version* when the marketplace was not reached or files are missing |
| Codex 0.169.0 | The same |
| `skills` 1.12.2 | Run with its source on the same disk, and its code read. It ignores an old folder it can't delete |
| `gh` 2.104 | Only its source read |
| Gemini CLI | Only its source read. It says *already up to date* also when the check failed |

## Not tested

- **It has never updated real skills.** The first run by hand is the first one that does.
- **No real server, and no real launchd.** The job file is read and a stand-in takes the orders.
- **`gh` and Gemini CLI themselves.** A change in their words or order would show as a failure of their skills.
- **A power cut.** Only processes were killed.
- **Another program at the same skill at the same moment**, such as Claude Code updating a plugin by itself.
- **Linux with real tools.** The same tests pass there, on a computer of GitHub. Without launchd it prints a line for `crontab`.

## Known limits

- Edits inside Claude Code plugins, Codex marketplaces and Gemini extensions are replaced by the next version, as those
  tools do themselves.
- For `gh` and `npx skills`, an edit made before the very first run is not noticed.
- An edit made in the second in which a tool rewrites that folder, or after a kill and before the next look, is lost.
- `gh` says nothing about a skill that was removed from its repository, so it counts as unchanged.
- Clones with an `includeIf "gitdir:"` setting or a submodule that moved are not updated. They fail, say so, and stay whole.
