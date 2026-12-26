# skills-update

One command that updates the skills and plugins of every coding agent on your computer, and says in one screen what
changed and what failed.

![A run with two failures and three updates, in a dark and a light terminal](docs/answer.png)

What failed comes first, with the command that repairs it. Then what changed. The rest is only counted. Color is never
needed to read it, and `NO_COLOR` or a pipe leaves it out.

## What it promises

- **One broken tool never stops the others.** Every tool runs beside the others, with a time limit.
- **No skill is left half updated.** What a tool may change is copied first. If the tool fails, hangs or is killed, the
  old version is put back. If the whole computer goes down, the next look or run does it.
- **It never says fine about something that failed or was not tried.** It looks at the disk, not only at what the tool
  says.
- **Skills you edited stay as they are.** For what tells it that you did, see the table.

[docs/VERIFIED.md](docs/VERIFIED.md) says how each of these was checked, and what was not.

## What it updates

| What | With | Your own edits |
| --- | --- | --- |
| Claude Code plugins | `claude plugin` | replaced by the next version |
| Codex marketplaces | `codex plugin marketplace` | replaced |
| Gemini CLI extensions | `gemini extensions` | replaced |
| Skills that are git clones | `git` | kept, the skill is skipped |
| Skills from `gh skill install` | `gh skill` | kept after the first run, the skill is skipped |
| Skills from the [`skills`](https://github.com/vercel-labs/skills) program | `pnpm dlx` or `npx` | kept after the first run, the skill is skipped |

It looks in the skill folders of Claude Code, Codex, Gemini CLI, OpenCode, Cursor, GitHub Copilot, Windsurf and
Antigravity, and in `~/.agents/skills`. Agents that are not installed are left out. So are the plugins that are built into
Claude Code, which come with Claude Code itself. Skills you wrote yourself have no source and are not touched.

## Install

It needs [Rust](https://rustup.rs) to build and nothing else to run.

```bash
git clone https://github.com/sxxrfx/skills-update.git
cd skills-update
cargo build --release
cp target/release/skills-update ~/.local/bin/
```

If you have the version before this one, [docs/TRY-IT.md](docs/TRY-IT.md) says how to switch.

## Use

```
skills-update              update everything
skills-update NAME         update one, or more than one
skills-update last         see the last run again
skills-update show NAME    what changed, or the whole error
skills-update all          every skill and its version
skills-update daily 10:00  run by itself every day
skills-update daily off    only when you ask
skills-update nudge        one line, and only if something needs you
--json                     after any of these: the answer for a program
```

It ends with 0 when all is well, 1 when something failed, and 2 when it did not understand you.

**Every day.** `skills-update daily 10:00` makes a launch agent that starts this program and nothing else, so an update of
Node or anything else can't break it. Put `skills-update nudge` in your `~/.zshrc`, and a new terminal tells you in one
line when a skill needs you or the daily run has stopped. Otherwise it says nothing. Without launchd it prints a line for
`crontab -e`.

**For an agent.** `skills-update --json` gives `failed` with `why`, `fix` and `needsYou`, `updated` with `from` and `to`,
and `skipped`, `notChecked` and `unchanged`.

Its notes are in `~/.local/state/skills-update`.

## Work on it

```bash
cargo test --features steps                       # with stand-ins for every tool, and no network
.claude/skills/verify-skills-update/drive run     # every feature in a terminal of its own, with pictures
.claude/skills/verify-never-half/check            # the TLA+ model of the promise
.claude/skills/verify-never-half/broken           # each guard taken out, which the tests have to notice
tools/measure.py                                  # old and new in turn
```

Set `SKILLS_UPDATE_PATH` and `HOME` when you try it by hand, or it updates your real skills.
`.claude/skills/verify-skills-update/drive launch` makes a home to play in.

[docs/DECISIONS.md](docs/DECISIONS.md) has the reasons, [docs/BUDGET.md](docs/BUDGET.md) the numbers.

MIT
