# Why it is built this way

**Rust, one file, two libraries.** The old one was a script for Node, and its daily job stopped at each upgrade of Node.
This one is a program of its own. `serde_json` reads the lists of the tools and keeps their order when an entry is put
back. `libc` is for swapping two folders in one step, for locks, and for ending a tool with everything it started.

**The tools still do the updating.** Each agent knows best where its plugins come from. This program starts the agent's own
command, and judges the result.

**It looks at the disk.** Claude Code calls a plugin up to date when its marketplace could not be reached. Gemini CLI says
the same when its check failed. `gh` can fail halfway through and has named only the first skill. So a skill counts as
updated when its files and its line in the tool's list changed together, and as unchanged when its source answered.

**One way to keep a skill whole, for every tool.** Copy everything the tool may change, write a note about it, let the tool
work, look, and keep the new version or put the copy back. The note stays if the program is killed, and the next look or
run follows it. On a Mac such a copy shares its blocks with the original, so it costs almost no time or space.

**Clones and `gh` skills are updated in the copy.** The finished copy then changes places with the original in one step, so
these are whole at every moment. Claude Code, Codex, Gemini CLI and `npx skills` only write to their own folder. After a
kill, those are whole again at the next look.

**Side by side, but not everywhere.** Each tool has a lane of its own, and marketplaces and clones are asked at the same
time. Claude Code updates one plugin after another, because it keeps them all in one list. `gh` and `npx skills` share a
list too and take turns.

**A plugin is not asked about twice.** When its marketplace is still at the commit for which Claude Code said *newest*, and
no file of it is missing, the answer is known. That saves one start of Claude Code for each plugin on most days.

**One lock for all runs.** The daily run and one by hand take turns. The second waits, and says so. The notes are always in
`~/.local/state/skills-update`, whatever `XDG_STATE_HOME` says, because launchd doesn't know that setting and both runs
have to meet at the same lock.

**The daily run remembers your terminal.** launchd starts it with almost no `PATH`. It uses the folders and the settings of
the last run in a terminal.

**It is quiet.** The daily run writes nothing you have to read. A new terminal shows one line, and only when a skill needs
you or the daily run has stopped. A server that didn't answer is tried again the next day without a word.

**The screen.** Violet plates for the two or three words that matter, everything else in the terminal's own colors. A plate
brings its own background, so it reads the same on black and on white. Without color the words and their order say the same.
The only thing that moves is the progress bar, and it is made of blocks and goes away.

**The computer is handed in.** The program sees the disk, the clock, other processes and the terminal only through one
trait, `System`. So the tests run the whole program in one process on a computer made of data, film every change of the
disk, and start again at each of them as if the program had been killed there. That takes seconds for thousands of kills.
A few tests compare the made-up computer with the real one, and ten use the finished program and real processes.

## What went

| In the old one | Now |
| --- | --- |
| A line for every step it takes | What failed, what changed, and a count |
| Refreshing marketplaces that no installed plugin comes from | Gone |
| `auto on`, `auto off`, `auto status` | `daily 10:00`, `daily off`, `daily` |
| `log` | `last`, and `show NAME` for one skill |
| A job that needs the Node it was made with | A job that starts the program itself |
| A clone that is a worktree of another is pulled like the rest | Skipped, and it says so |
