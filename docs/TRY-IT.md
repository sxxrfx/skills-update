# Try it, and switch over

Nothing here has been done for you. The old command and its daily job stay as they are until you do these steps.

## Look at it without touching your skills

```bash
cargo build --release
cargo build --features steps --example stand_in
.claude/skills/verify-skills-update/drive launch
```

The last command makes a home with made-up skills and prints the line that runs the program in it.

## Switch from the old one

**Do this before you pull the new version into the folder where the old one lives.** The old command and its daily job
start `bin/skills-update` in that folder, and the new version no longer has that file.

1. Switch the old daily job off. The new one refuses to start its own while the old one is on, so that two programs never
   update the same skills.

   ```bash
   launchctl bootout gui/$(id -u)/local.skills-update
   rm ~/Library/LaunchAgents/local.skills-update.plist
   ```

2. Put the new program in the place of the old link.

   ```bash
   rm ~/.local/bin/skills-update
   cp target/release/skills-update ~/.local/bin/
   ```

3. Run it once by hand. This is the first run on your real skills. It also remembers where your tools are, which the
   daily job can't find out by itself.

   ```bash
   skills-update
   ```

4. Switch the daily run on, and let new terminals tell you when something needs you.

   ```bash
   skills-update daily 10:00
   echo 'skills-update nudge' >> ~/.zshrc
   ```

`launchctl kickstart gui/$(id -u)/local.skills-update.daily` runs the daily job at once, and `skills-update last` shows
what it did.

The job starts `~/.local/bin/skills-update` and nothing else. It needs no Node, so an upgrade of Node does not stop it. If
the program is moved, the next terminal says so.

## Go back

```bash
skills-update daily off
rm ~/.local/bin/skills-update
git checkout pre-v2-2026-12-25
ln -s "$PWD/bin/skills-update" ~/.local/bin/skills-update
skills-update auto on
```

The skills themselves stay as they are. The notes of the new one are in `~/.local/state/skills-update` and can be deleted.
