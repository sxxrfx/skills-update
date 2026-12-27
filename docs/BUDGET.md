# The numbers, and what limits them

The goal was a tenth of the old one. Old and new were timed in turn by `tools/measure.py`, in the same throwaway home with
20 skills and stand-ins for every tool, while the computer was at least half idle. Medians, with the range behind them.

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

Runs of each: 15 for the start, 5 with slow tools, 7 for the others. The processor was 51 to 71% idle before and after each
scene. All of this was at commit `3fb9d67`; the size and the lines are of today.

## What sets the time

- **A run with nothing new** is the starting of other programs. The old one started 34, one after another. The new one starts
  23, most of them side by side. What is left in a row is `git`, three times for each clone: what is here, where it comes
  from, and what is new there. One start of `git` took 26 ms, so that is most of the 92 ms.
- **Slow tools**: they run side by side, so the slowest one counts and not their sum. Claude Code and Codex are asked twice,
  one after the other: first for the list, then to refresh. With 250 ms for each call the floor is therefore 500 ms.
  Refreshing before the list is known would save half of that, and could read a list that is being rewritten.
- **The first run ever** also reads every skill once, to notice your edits later, and copies four skills before they change.
  Old and new both spread widely here. The likeliest reason is the disk, which other work was using too.
- **The start** is reading one file of 0.9 MB. The old one started Node first.

## What can't be a tenth

- **The program itself.** The old one was a script of 14.6 KB, and a program that needs no Node can't be that small. With the
  Node it needed, the old one took 80.4 MB.
- **Lines of code.** 302 before, 4,068 now. The old one took each tool's word for it and kept nothing safe. What the new
  ones are for:

| Lines | For |
| --- | --- |
| 1,299 | The promise: copies, notes, putting back, time limits, locks, and what is asked of the system |
| 1,107 | The six kinds of skills, and a proof from the disk for each |
| 1,205 | The answer, its JSON, the plain reasons, and the commands |
| 457 | What it remembers, and the daily run |

Every part has a guard or a feature that fails without it: see [VERIFIED.md](VERIFIED.md).
