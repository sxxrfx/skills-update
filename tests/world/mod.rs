//! A throwaway home with stand-ins for every tool. No test touches the real home or the network.
#![allow(dead_code, reason = "each test file uses its own part of this")]
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How long one command may take.
fn longest() -> Duration {
    Duration::from_secs(std::env::var("TEST_LIMIT").map_or(60, |s| s.parse().unwrap()))
}

pub struct World {
    pub dir: PathBuf,
}

pub struct Said {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Said {
    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|e| panic!("{e}: {}{}", self.out, self.err))
    }

    pub fn names(&self, list: &str) -> Vec<String> {
        self.json()[list].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    }
}

fn stand_in() -> PathBuf {
    let bin = Path::new(env!("CARGO_BIN_EXE_skills-update"));
    bin.parent().unwrap().join("examples/stand_in")
}

/// Runs a command to its end, and gives up on one that takes too long.
fn finish(mut command: Command) -> Said {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::temp_dir().join(format!("skills-update-said-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let (out, err) = (base.with_extension("out"), base.with_extension("err"));
    let mut child =
        command.stdin(Stdio::null()).stdout(fs::File::create(&out).unwrap()).stderr(fs::File::create(&err).unwrap()).spawn().unwrap();
    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if began.elapsed() > longest() {
            child.kill().unwrap();
            panic!("{command:?} did not end");
        }
        std::thread::sleep(Duration::from_millis(3));
    };
    let read = |f: &Path| {
        let text = String::from_utf8_lossy(&fs::read(f).unwrap()).into_owned();
        fs::remove_file(f).unwrap();
        text
    };
    let said = Said { code: status.code(), out: read(&out), err: read(&err) };
    assert!(!said.out.ends_with("\n\n"), "{command:?} ends with an empty line:\n{}", said.out);
    said
}

impl World {
    fn place() -> World {
        static COUNT: AtomicUsize = AtomicUsize::new(100_000);
        let name = format!("skills-update-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        World { dir: fs::canonicalize(std::env::temp_dir()).unwrap().join(name) }
    }

    pub fn new(scene: &str) -> World {
        let w = World::place();
        w.control(&["make", w.dir.to_str().unwrap(), scene]);
        w
    }

    /// One skill of every kind, each with a new version waiting. Made once, and copied for each use.
    pub fn one_of_each() -> World {
        static FIRST: OnceLock<World> = OnceLock::new();
        let first = FIRST.get_or_init(World::make_one_of_each);
        let w = World::place();
        let copied = Command::new("/bin/cp").arg("-pPR").arg(&first.dir).arg(&w.dir).status().unwrap();
        assert!(copied.success());
        for file in ["home/.claude/plugins/installed_plugins.json", "home/.codex/skills/tidy-tests/.git/config"] {
            let text = fs::read_to_string(w.dir.join(file)).unwrap();
            fs::write(w.dir.join(file), text.replace(first.dir.to_str().unwrap(), w.dir.to_str().unwrap())).unwrap();
        }
        w
    }

    fn make_one_of_each() -> World {
        let w = World::new("empty");
        for (kind, name) in [
            ("claude", "data/sql-coach"),
            ("codex", "shell-safety"),
            ("gemini", "map-maker"),
            ("clone", ".codex/skills/tidy-tests"),
            ("gh", ".claude/skills/colour-check"),
            ("skills", "type-hints"),
        ] {
            w.add(kind, name, "1.0.0", "2.0.0");
        }
        w
    }

    fn control(&self, args: &[&str]) -> String {
        let mut command = Command::new(stand_in());
        command.args(args).env("GIT_CONFIG_GLOBAL", "/dev/null");
        let said = finish(command);
        assert_eq!(said.code, Some(0), "{args:?}: {}", said.err);
        said.out
    }

    pub fn add(&self, kind: &str, name: &str, from: &str, to: &str) {
        self.control(&["add", self.dir.to_str().unwrap(), kind, name, from, to]);
    }

    pub fn rule(&self, text: &str) {
        self.control(&["rule", self.dir.to_str().unwrap(), text]);
    }

    pub fn calm(&self) {
        let _ = fs::remove_file(self.dir.join("world/rules"));
        let _ = fs::remove_file(self.dir.join("world/unreachable"));
    }

    pub fn unreachable(&self, name: &str, why: &str) {
        let file = self.dir.join("world/unreachable");
        let old = fs::read_to_string(&file).unwrap_or_default();
        fs::write(file, format!("{old}{name} {why}\n")).unwrap();
    }

    pub fn home(&self, path: &str) -> PathBuf {
        self.dir.join("home").join(path)
    }

    /// Runs git in a folder of this world, for changes at the source.
    #[track_caller]
    pub fn git(&self, dir: &str, args: &[&str]) {
        let who = ["AUTHOR", "COMMITTER"].map(|w| [(format!("GIT_{w}_NAME"), "t"), (format!("GIT_{w}_EMAIL"), "t@example.com")]);
        let done = Command::new("/usr/bin/git")
            .arg("-C")
            .arg(self.dir.join(dir))
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .envs(who.into_iter().flatten())
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?} {}", String::from_utf8_lossy(&done.stderr));
    }

    pub fn state(&self) -> PathBuf {
        self.home(".local/state/skills-update")
    }

    pub fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir.join("world/calls")).unwrap_or_default().lines().map(str::to_string).collect()
    }

    pub fn forget_calls(&self) {
        let _ = fs::remove_file(self.dir.join("world/calls"));
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_skills-update"));
        c.args(args).current_dir(&self.dir).env_clear().env("HOME", self.dir.join("home")).env("STAND_IN", self.dir.join("world"));
        c.env("SKILLS_UPDATE_PATH", self.dir.join("bin"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("TMPDIR", std::env::temp_dir());
        c
    }

    pub fn run(&self, args: &[&str]) -> Said {
        finish(self.command(args))
    }

    pub fn run_with(&self, args: &[&str], env: &[(&str, &str)]) -> Said {
        let mut c = self.command(args);
        c.envs(env.iter().copied());
        finish(c)
    }

    /// What is on the disk, by a judge that shares no code with the program: the version of each skill, or BROKEN.
    pub fn disk(&self) -> BTreeMap<String, String> {
        serde_json::from_str(&self.control(&["check", self.dir.to_str().unwrap()])).unwrap()
    }

    /// Waits for something to happen, but not for ever.
    #[track_caller]
    pub fn until(&self, what: &str, happened: impl Fn() -> bool) {
        let began = Instant::now();
        while !happened() {
            assert!(began.elapsed() < Duration::from_secs(30), "waited too long for {what}: {:?}", self.disk());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[track_caller]
    pub fn all_whole(&self, note: &str) {
        let disk = self.disk();
        assert!(disk.values().all(|v| !v.starts_with("BROKEN")), "{note}: {disk:?}");
        assert!(!disk.is_empty(), "{note}: nothing is there");
    }

    #[track_caller]
    pub fn nothing_left(&self, note: &str) {
        let left: Vec<_> = fs::read_dir(self.state().join("open")).into_iter().flatten().flatten().map(|e| e.file_name()).collect();
        assert!(left.is_empty(), "{note}: {left:?}");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
