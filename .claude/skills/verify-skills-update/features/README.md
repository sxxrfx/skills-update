# Everything a user can reach

Each file says what the feature is, how a user gets there, and the steps that drive it. `drive` reads the steps out of these files, so they are always what was run.

| File | Feature | Sub-features |
| --- | --- | --- |
| [all](all.md) | Every skill and its version | all-list, all-empty |
| [by-name](by-name.md) | Update one, or some | by-name-one, by-name-some, by-name-same, by-name-wrong, by-name-command |
| [cut-off](cut-off.md) | A run that was cut off | cut-off-look, cut-off-nudge, cut-off-again |
| [daily](daily.md) | Run by itself every day | daily-on, daily-see, daily-off, daily-run, daily-older, daily-stopped, daily-no-launchd |
| [everything](everything.md) | Update everything | everything-failed, everything-updated, everything-counts, everything-progress, everything-again, everything-many |
| [help](help.md) | Help and mistakes | help-list, help-version, help-wrong |
| [json](json.md) | For another program | json-run, json-state, json-others, json-errors |
| [last](last.md) | See the last run again | last-same, last-daily, last-never |
| [looks](looks.md) | Color, width and pipes | looks-no-color, looks-basic, looks-narrow, looks-pipe |
| [nudge](nudge.md) | One line in a new terminal | nudge-quiet, nudge-one, nudge-days |
| [offline](offline.md) | No internet, or nothing to do | offline-all, offline-none, offline-no-agent, offline-gone |
| [show](show.md) | One skill in full | show-updated, show-failed, show-skipped, show-unchanged |
| [stop](stop.md) | Stop it halfway | stop-whole, stop-says, stop-last |
| [two-runs](two-runs.md) | Two at the same time | two-runs-wait, two-runs-share |
| [your-edits](your-edits.md) | Your own edits stay | your-edits-clone, your-edits-packed, your-edits-undone |

## The words of a step

`skills-update …` runs the program in a terminal of its own, 88 columns wide, or `COLS=40`. `| cat` gives it a pipe instead. `NAME=VALUE` in front goes into its environment. Everything else sets the scene:

| Word | What it does |
| --- | --- |
| `make [usual\|empty]` | a new throwaway home |
| `add KIND NAME FROM TO` | installs a skill with version FROM, while its source has TO |
| `newer NAME…` | gives these a new version at their source |
| `rule "TOOL => ACTION"`, `calm`, `offline` | what goes wrong, nothing, everything |
| `edit FILE`, `days-ago N`, `remove-tool NAME…`, `old-daily-job` | what the user or time did |
| `start …`, `wait TEXT`, `until-half NAME`, `until-calls TOOL`, `press ctrl-c`, `kill`, `end` | a run that is still going |
| `pause SECONDS` | two runs in the same second have the same time |
| `disk` | the version of every skill, by a judge that shares no code with the program |
| `cat FILE`, `calls TOOL`, `forget-calls`, `no-calls` | what was written and which tools were asked |
| `picture NAME` | the screen in a dark and a light terminal |

Behind `   # `: `exit N` (0 if not given), `has`, `no`, `first`, `lines N`, `widest N`, `plain`, `nothing`, and `is KEY VALUE` for JSON.
