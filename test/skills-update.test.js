// Runs the command with an empty home folder and stand-in CLIs, so nothing real is updated or scheduled.
const assert = require("node:assert");
const { execFileSync, spawnSync } = require("node:child_process");
const { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { afterEach, beforeEach, test } = require("node:test");

const SCRIPT = process.env.SCRIPT ?? join(__dirname, "../bin/skills-update");
let home, bin;

beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "skills-update-"));
  bin = join(home, "stand-ins & co");
  mkdirSync(bin);
  symlinkSync(process.execPath, join(bin, "node"));
});
afterEach(() => rmSync(home, { recursive: true, force: true }));

function cli(name, body) {
  writeFileSync(join(bin, name), `#!/bin/sh\necho "$0 $*" >> "${home}/calls"\n${body}\n`);
  chmodSync(join(bin, name), 0o755);
}
function update(...args) {
  const env = { HOME: home, PATH: `${bin}:/usr/bin:/bin`, GIT_CONFIG_GLOBAL: "/dev/null" };
  const r = spawnSync(process.execPath, [SCRIPT, ...args], { encoding: "utf8", env });
  return { code: r.status, out: r.stdout + r.stderr };
}
const git = (cwd, ...args) =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-C", cwd, ...args], { encoding: "utf8", stdio: "pipe" });

test("built-in plugins are left out, and warnings on stderr do not hide a result", () => {
  cli("claude", `case "$*" in
    "plugin list --json") echo "a warning" >&2; echo '[{"id":"a@m","scope":"user"},{"id":"b@builtin","scope":"user"}]';;
    "plugin update a@m"*) echo "a warning" >&2; echo '{"outcome":"ok","oldVersion":"1","newVersion":"2"}';;
    "plugin update"*) echo "not found"; exit 1;;
  esac`);
  const r = update();
  assert.match(r.out, /↑ Claude Code plugin a@m \(user\): 1 → 2/);
  assert.doesNotMatch(r.out, /builtin/);
  assert.equal(r.code, 0, r.out);
});

test("a failure names the error, not the last progress line", () => {
  cli("claude", `case "$*" in
    "plugin list --json") echo '[]';;
    *) echo "Error: no network"; printf 'Progress: 0\\rProgress: 1\\n'; exit 1;;
  esac`);
  const r = update();
  assert.match(r.out, /✗ Claude Code marketplaces: exit 1: Error: no network/);
  assert.equal(r.code, 1);
});

test("git skills: pulled, or skipped when changed or without an upstream", () => {
  const origin = join(home, "origin");
  const skills = join(home, ".claude/skills");
  mkdirSync(origin);
  mkdirSync(skills, { recursive: true });
  git(origin, "init", "-q");
  git(origin, "commit", "-q", "--allow-empty", "-m", "one");
  for (const name of ["clean", "changed"]) git(skills, "clone", "-q", origin, name);
  git(origin, "commit", "-q", "--allow-empty", "-m", "two");
  writeFileSync(join(skills, "changed/SKILL.md"), "mine");
  mkdirSync(join(skills, "own"));
  git(join(skills, "own"), "init", "-q");
  git(join(skills, "own"), "commit", "-q", "--allow-empty", "-m", "mine");
  const r = update();
  assert.match(r.out, /↑ Claude Code git skill ~\/\.claude\/skills\/clean/);
  assert.match(r.out, /– .*skills\/changed: local changes/);
  assert.match(r.out, /– .*skills\/own: no upstream branch/);
  assert.equal(r.code, 0, r.out);
});

test("the skills CLI is downloaded and run only when it has installed something", () => {
  cli("pnpm", "echo '✓ Updated 1 skill(s)'");
  assert.match(update().out, /– skills CLI: no tracked global skills/);
  assert.ok(!existsSync(join(home, "calls")));
  mkdirSync(join(home, ".agents"));
  writeFileSync(join(home, ".agents/.skill-lock.json"), "{}");
  assert.match(update().out, /↑ skills CLI: ✓ Updated 1 skill/);
});

test("a gh without the skill command is not a failure", () => {
  cli("gh", `echo 'unknown command "skill" for "gh"' >&2; exit 1`);
  assert.match(update().out, /– gh skill: this gh has no `skill` command/);
});

test("auto on writes a schedule that survives a Node upgrade", { skip: process.platform !== "darwin" }, () => {
  cli("launchctl", `[ "$1" = bootstrap ] && [ ! -e "${home}/tried" ] && { touch "${home}/tried"; exit 5; }; exit 0`);
  assert.match(update("auto", "on", "--at", "08:30").out, /daily at 08:30/, "a first bootstrap that fails is tried again");
  const plist = join(home, "Library/LaunchAgents/local.skills-update.plist");
  const read = (key) => execFileSync("/usr/bin/plutil", ["-extract", key, "raw", plist], { encoding: "utf8" }).trim();
  assert.equal(read("ProgramArguments.0"), join(bin, "node"));
  assert.ok(read("EnvironmentVariables.PATH").split(":").includes(bin), "the PATH it was set up with, & and all");
  for (const at of ["8", "25:00", "10:5", ""]) assert.equal(update("auto", "on", "--at", at).code, 2, at);
});

test("auto status shows an unfinished run and a missing node", { skip: process.platform !== "darwin" }, () => {
  cli("launchctl", "exit 0");
  update("auto", "on");
  rmSync(join(bin, "node"));
  mkdirSync(join(home, "Library/Logs"), { recursive: true });
  writeFileSync(join(home, "Library/Logs/skills-update.log"),
    "skills-update A\n0 updated, 6 current, 0 skipped, 0 failed\nskills-update B\n✗ gh skill: exit 1\n");
  const { out } = update("auto", "status");
  assert.match(out, /cannot start: .* is gone/);
  assert.match(out, /Last run: B \(did not finish\)\n {2}✗ gh skill: exit 1/);
  assert.ok(readFileSync(join(home, "Library/LaunchAgents/local.skills-update.plist"), "utf8").includes("&amp;"));
});
