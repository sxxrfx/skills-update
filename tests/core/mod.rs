//! Tests of the whole program on a computer made of plain data. They start no process, touch no file of this computer
//! and never wait, so all of them together take less time than one real start of a tool.
use crate::sys::System;
use computer::{Computer, DIR, Film, Said};
use serde_json::Value;
use stand_ins::Host;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Once, OnceLock};

mod answers;
mod computer;
mod disk;
mod git;
mod kills;
mod processes;
mod same;
#[path = "../stand_ins/mod.rs"]
mod stand_ins;

/// One skill of every kind.
const EACH: [(&str, &str); 6] = [
    ("claude", "data/sql-coach"),
    ("codex", "shell-safety"),
    ("gemini", "map-maker"),
    ("clone", ".codex/skills/tidy-tests"),
    ("gh", ".claude/skills/colour-check"),
    ("skills", "type-hints"),
];

/// A made-up home on a made-up computer.
struct World(Computer);

impl World {
    fn new(scene: &str) -> World {
        static HOOK: Once = Once::new();
        HOOK.call_once(|| {
            let usual = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |fault| {
                let planned = fault.payload_as_str().is_some_and(|t| t == "a fault that was planned");
                if planned { crate::run::note_fault(fault) } else { usual(fault) }
            }));
        });
        let w = World(Computer::new());
        stand_ins::make(&w.0.hand(), Path::new(DIR), scene, &Path::new(DIR).join("program"));
        w
    }

    /// One skill of every kind, each with a new version waiting.
    fn one_of_each() -> World {
        static FIRST: OnceLock<World> = OnceLock::new();
        World(FIRST.get_or_init(|| World::with(&EACH, "1.0.0", "2.0.0")).0.again())
    }

    fn with(skills: &[(&str, &str)], from: &str, to: &str) -> World {
        let w = World::new("empty");
        skills.iter().for_each(|(kind, name)| w.add(kind, name, from, to));
        w
    }

    fn add(&self, kind: &str, name: &str, from: &str, to: &str) {
        stand_ins::add(&self.0.hand(), Path::new(DIR), kind, name, from, to);
    }

    fn at(&self, path: &str) -> PathBuf {
        Path::new(DIR).join(path)
    }
    fn read(&self, path: &str) -> Option<String> {
        self.0.hand().read(&self.at(path))
    }
    #[track_caller]
    fn text(&self, path: &str) -> String {
        self.read(path).unwrap_or_else(|| panic!("{path} is not there"))
    }
    fn put(&self, path: &str, text: &str) {
        let (h, file) = (self.0.hand(), self.at(path));
        h.make_dirs(file.parent().unwrap());
        h.write(&file, text);
    }
    fn there(&self, path: &str) -> bool {
        self.0.hand().there(&self.at(path))
    }
    fn is_link(&self, path: &str) -> bool {
        self.0.hand().is_link(&self.at(path))
    }
    fn drop(&self, path: &str) {
        self.0.hand().remove(&self.at(path));
        assert!(!self.there(path), "{path} is still there");
    }
    /// The same in a folder that nobody may change.
    fn drop_closed(&self, path: &str) {
        let above = self.at(path).parent().unwrap().to_path_buf();
        let was = self.0.disk().node(&above, true).unwrap().mode;
        self.0.change(|d| d.node_mut(&above).mode = 0o755);
        self.drop(path);
        self.0.change(|d| d.node_mut(&above).mode = was);
    }
    fn rename(&self, from: &str, to: &str) {
        let (h, to) = (self.0.hand(), self.at(to));
        h.make_dirs(to.parent().unwrap());
        h.rename(&self.at(from), &to).unwrap();
    }
    fn link(&self, to: &str, at: &str) {
        self.0.hand().link(Path::new(to), &self.at(at)).unwrap();
    }
    /// A copy with the same times.
    fn copy(&self, from: &str, to: &str) {
        self.0.hand().make_dirs(self.at(to).parent().unwrap());
        self.0.copy(&self.at(from), &self.at(to)).unwrap();
    }
    fn mode(&self, path: &str, mode: u32) {
        self.0.change(|d| d.node_mut(&self.at(path)).mode = mode);
    }
    /// Locks a file or lets it go, as the Finder does.
    fn locked(&self, path: &str, locked: bool) {
        self.0.change(|d| d.node_mut(&self.at(path)).locked = locked);
    }
    /// Says that this folder is on a disk of its own.
    fn far(&self, path: &str) {
        self.0.change(|d| d.far = std::sync::Arc::new([&d.far[..], &[self.at(path)]].concat()));
    }

    /// The first rule that fits a command counts.
    fn rule(&self, text: &str) {
        self.put("world/rules", &format!("{}{text}\n", self.read("world/rules").unwrap_or_default()));
    }
    fn unreachable(&self, name: &str, why: &str) {
        self.put("world/unreachable", &format!("{}{name} {why}\n", self.read("world/unreachable").unwrap_or_default()));
    }
    fn calm(&self) {
        self.0.hand().remove(&self.at("world/rules"));
        self.0.hand().remove(&self.at("world/unreachable"));
    }
    #[track_caller]
    fn git(&self, dir: &str, args: &[&str]) {
        let (good, said) = self.0.hand().git(&self.at(dir), args);
        assert!(good, "{args:?}: {said}");
    }

    /// An edit of the person's own.
    fn edit(&self, skill: &str) {
        self.put(&format!("home/{skill}/guide/a.md"), "my own words\nVersion 1.0.0\n");
    }
    #[track_caller]
    fn still_mine(&self, skill: &str, note: &str) {
        assert!(self.text(&format!("home/{skill}/guide/a.md")).contains("my own words"), "the edit in {skill} is lost: {note}");
    }
    /// Puts version 2.0.0 at the source of a skill that `skills` or `gh` installed as 1.0.0.
    fn newer(&self, source: &str) {
        for f in ["SKILL.md", "guide/a.md", "guide/b.md", "run-1.0.0.sh"] {
            let old = format!("world/newest/{source}/{f}");
            let text = self.text(&old).replace("Version 1.0.0", "Version 2.0.0");
            self.drop(&old);
            self.put(&old.replace("1.0.0", "2.0.0"), &text);
        }
    }

    /// Runs the program. Whatever happened, it leaves no tool running and does not keep the lock.
    #[track_caller]
    fn run(&self, args: &[&str]) -> Said {
        self.0.run(args)
    }
    #[track_caller]
    fn run_with(&self, args: &[&str], key: &str, value: &str) -> Said {
        self.0.set(key, Some(value));
        let said = self.run(args);
        self.0.set(key, None);
        said
    }
    fn film(&self, args: &[&str]) -> (Said, Film) {
        self.0.film(args)
    }

    /// What is on the disk, by a judge that shares no code with the program: the version of each skill, or BROKEN.
    fn disk(&self) -> BTreeMap<String, String> {
        serde_json::from_value(stand_ins::check(&self.0.hand(), Path::new(DIR))).unwrap()
    }
    #[track_caller]
    fn all_whole(&self, note: &str) {
        let disk = self.disk();
        assert!(disk.values().all(|v| !v.starts_with("BROKEN")), "{note}: {disk:?}");
        assert!(!disk.is_empty(), "{note}: nothing is there");
    }
    #[track_caller]
    fn all_are(&self, version: &str, note: &str) {
        let disk = self.disk();
        assert!(!disk.is_empty() && disk.values().all(|v| v == version), "{note}: {disk:?}");
    }
    #[track_caller]
    fn nothing_left(&self, note: &str) {
        let left = self.0.hand().list(&self.at("home/.local/state/skills-update/open"));
        assert!(left.iter().all(|n| n == ".DS_Store"), "{note}: {left:?}");
        assert!(!self.there("home/.local/state/skills-update/running"), "{note}: it is still called running");
    }
}

impl Said {
    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_str(&self.out).unwrap_or_else(|e| panic!("{e}: {}{}", self.out, self.err))
    }
    #[track_caller]
    fn names(&self, list: &str) -> Vec<String> {
        self.json()[list].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    }
    /// The code, and how many were updated, unchanged, skipped and failed.
    #[track_caller]
    fn counts(&self) -> (Option<u8>, [usize; 4]) {
        let all = self.json();
        let of = |list: &str| all[list].as_array().map_or_else(|| usize::try_from(all[list].as_u64().unwrap()).unwrap(), Vec::len);
        (self.code, ["updated", "unchanged", "skipped", "failed"].map(of))
    }
}
