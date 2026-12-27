//! The made-up computer against the real one. What is proven on the first holds on the second only while both do the
//! same, so the same work is done on both and everything the program can see is compared.
use super::computer::{Computer, Dice};
use super::stand_ins::{Host, add, real::Real};
use crate::sys::{Kind, System, can_empty, mac::Mac, mark, words_of};
use crate::why::explain;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder on the real disk that is gone when the test is.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new() -> Place {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("skills-update-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        fs::create_dir_all(&dir).unwrap();
        Place(dir)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = Mac::default().remove(&self.0);
    }
}

/// What is different from one computer to the other: who sets things up, which the program never does.
struct Side<'a> {
    s: &'a dyn System,
    root: PathBuf,
    link: &'a dyn Fn(&Path, &Path) -> bool,
    mode: &'a dyn Fn(&Path, u32),
    locked: &'a dyn Fn(&Path, bool),
}

impl Side<'_> {
    fn at(&self, short: &str) -> PathBuf {
        self.root.join(short)
    }

    /// Everything below the root, one line for each thing, with all the program can see of it.
    fn all(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut queue = vec![self.root.clone()];
        while let Some(dir) = queue.pop() {
            let mut all = self.s.list(&dir).unwrap_or_default();
            all.sort();
            for p in all {
                let short = |p: &Path| p.strip_prefix(&self.root).unwrap_or(p).display().to_string();
                let f = self.s.look(&p).unwrap();
                let kind = |f: io::Result<crate::sys::Found>| f.map(|f| (f.kind, f.is_dir().then_some(f.mode))).map_err(|e| e.kind());
                lines.push(match f.kind {
                    Kind::Folder => {
                        queue.push(p.clone());
                        let hash = words_of(self.s, &p).ok();
                        format!("{} {:o} {} {} {} {hash:?}", short(&p), f.mode, f.locked, self.s.may_change(&p), can_empty(self.s, &p))
                    }
                    Kind::File => format!("{} {:o} {} {} {:?}", short(&p), f.mode, f.locked, f.size, self.s.text(&p).map_err(|e| e.kind())),
                    _ => {
                        let real = self.s.real(&p).map(|p| short(&p)).map_err(|e| e.kind());
                        format!("{} -> {} {real:?} {:?}", short(&p), short(&self.s.leads_to(&p).unwrap()), kind(self.s.follow(&p)))
                    }
                });
            }
        }
        lines.sort();
        lines
    }

    /// Does one thing, and gives what came of it.
    fn work(&self, what: usize, a: &str, b: &str, n: usize) -> String {
        let (s, x, y) = (self.s, self.at(a), self.at(b));
        let said = |r: io::Result<()>| format!("{:?}", r.map_err(|e| e.kind()));
        match what {
            0 | 1 => said(s.make_dirs(&x)),
            2..=4 => said(s.write(&x, &format!("text {n}"), [None, Some(0o600), Some(0o444)][n % 3])),
            // When both places are bad, the two may name a different one of them.
            5 | 6 => s.rename(&x, &y).is_ok().to_string(),
            7 => s.swap(&x, &y).is_ok().to_string(),
            8 | 9 => {
                let good = s.copy(&x, &y).is_ok();
                if good {
                    assert_eq!(mark(s, &x).unwrap(), mark(s, &y).unwrap(), "a copy with another mark");
                    if s.look(&y).is_ok_and(|f| f.kind == Kind::File && f.mode & 0o200 != 0 && !f.locked) {
                        s.write(&y, "text", None).unwrap();
                        assert_ne!(mark(s, &x).unwrap(), mark(s, &y).unwrap(), "written, and it has the same mark");
                    }
                } else {
                    // Part of it may be there, and the program throws that away.
                    let _ = s.remove(&y);
                }
                good.to_string()
            }
            10 => said(s.remove(&x)),
            11 => (self.link)(Path::new(["a", "b/c", "nowhere"][n % 3]), &x).to_string(),
            12 => (self.link)(&self.at(b), &x).to_string(),
            13 => {
                let there = s.look(&x).ok().filter(|f| f.kind != Kind::Link && !f.locked);
                if let Some(f) = there {
                    (self.mode)(&x, if f.is_dir() { [0o755, 0o555][n % 2] } else { [0o644, 0o444, 0o000][n % 3] });
                }
                there.is_some().to_string()
            }
            _ => {
                let there = s.look(&x).is_ok_and(|f| f.kind != Kind::Link);
                if there {
                    (self.locked)(&x, n.is_multiple_of(2));
                }
                there.to_string()
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn lock(place: &Path, locked: bool) {
    let name = std::ffi::CString::new(place.to_str().unwrap()).unwrap();
    let flags = if locked { libc::UF_IMMUTABLE } else { 0 };
    // SAFETY: a valid C string that outlives the call.
    assert_eq!(unsafe { libc::chflags(name.as_ptr(), flags) }, 0);
}

/// Other systems have no lock that a person sets in a file manager, so there the program never sees one.
#[cfg(not(target_os = "macos"))]
fn lock(_: &Path, _: bool) {}

#[test]
fn the_disk_made_of_data_does_what_the_real_one_does() {
    const NAMES: [&str; 10] = ["a", "b", "c", "a/a", "a/b", "b/c", "b/a", "a/b/c", "b/c/a", "c/b/a"];
    let place = Place::new();
    let mac = Mac::default();
    let locks = cfg!(target_os = "macos");
    for seed in 1..=120 {
        let mut dice = Dice(seed);
        let root = place.0.join(seed.to_string());
        fs::create_dir(&root).unwrap();
        let real = Side {
            s: &mac,
            root: root.clone(),
            link: &|to, at| std::os::unix::fs::symlink(to, at).is_ok(),
            mode: &|p, mode| fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap(),
            locked: &lock,
        };
        let c = Computer::new();
        let made_up = Side {
            s: &c,
            // The same place, because a link may hold it.
            root,
            link: &|to, at| c.hand().link(to, at).is_ok(),
            mode: &|p, mode| c.change(|d| d.node_mut(p).mode = mode),
            locked: &|p, locked| c.change(|d| d.node_mut(p).locked = locked),
        };
        c.make_dirs(&made_up.root).unwrap();
        let mut did = String::new();
        for n in 0..40 {
            // The same steps on every system, so that what fails on one can be tried on another.
            let (what, a, b) = (dice.roll(15), NAMES[dice.roll(10)], NAMES[dice.roll(10)]);
            if what == 14 && !locks {
                continue;
            }
            // Nothing in the program puts a folder into itself.
            if (5..=9).contains(&what) && (a.starts_with(b) || b.starts_with(a)) {
                continue;
            }
            let (x, y) = (real.work(what, a, b, n), made_up.work(what, a, b, n));
            did += &format!("{what} {a} {b} {n}: {x}\n");
            assert_eq!(x, y, "seed {seed}, the real one is on the left, after\n{did}");
            assert_eq!(real.all(), made_up.all(), "seed {seed}, the real one is on the left, after\n{did}");
        }
    }
}

/// `flock` lets one in, and lets go when its file is closed.
#[test]
fn a_lock_lets_one_in_on_both() {
    let (place, c) = (Place::new(), Computer::new());
    let mac = Mac::default();
    for (s, file) in [(&mac as &dyn System, place.0.join("lock")), (&c, "/w/lock".into())] {
        let first = s.lock(&file).unwrap();
        assert!(first.is_some() && s.lock(&file).unwrap().is_none());
        drop(first);
        assert!(s.lock(&file).unwrap().is_some());
    }
}

/// What git says about a clone in every state the program has to tell apart, with its long numbers left out.
fn git_says(s: &dyn System, h: &dyn Host, dir: &Path) -> Vec<String> {
    let (clone, origin) = (dir.join("home/.codex/skills/tidy-tests"), dir.join("world/origin/tidy-tests"));
    let mut all = Vec::new();
    let mut say = |title: &str, args: &[&str]| {
        let (good, text) = h.git(&clone, args);
        let text = if good { text } else { format!("{:?}", explain(&text)) };
        let long = |w: &str| w.len() == 40 && w.chars().all(|c| c.is_ascii_hexdigit());
        let words =
            text.split_inclusive(char::is_whitespace).map(|w| if long(w.trim()) { w.replace(w.trim(), "NUMBER") } else { w.into() });
        all.push(format!("{title}, {args:?}: {good} {}", words.collect::<String>().replace(dir.to_str().unwrap(), "DIR")));
    };
    let states: [(&str, &dyn Fn()); 7] = [
        ("with news", &|| {}),
        ("with an edit, a file more and one less", &|| {
            h.write(&clone.join("guide/a.md"), "my own words\n");
            h.write(&clone.join("more.md"), "more\n");
            h.remove(&clone.join("guide/b.md"));
        }),
        ("with a commit of its own", &|| {
            h.write(&clone.join("guide/a.md"), "my own words\n");
            assert!(h.git(&clone, &["commit", "-qam", "mine"]).0);
        }),
        ("with a source that was written anew", &|| assert!(h.git(&origin, &["commit", "-qa", "--amend", "-m", "anew"]).0)),
        ("with a source that is gone", &|| h.remove(&origin)),
        ("without a source", &|| {
            h.remove(&clone);
            h.make_dirs(&clone);
            h.write(&clone.join("SKILL.md"), "alone\n");
            for args in [&["init", "-q", "-b", "main"][..], &["add", "-A"], &["commit", "-qm", "alone"]] {
                assert!(h.git(&clone, args).0);
            }
        }),
        ("without a git", &|| h.remove(&clone.join(".git"))),
    ];
    add(h, dir, "clone", ".codex/skills/tidy-tests", "1.0.0", "2.0.0");
    for part in ["home", "world"] {
        s.copy(&dir.join(part), &dir.join(format!("{part} at first"))).unwrap();
    }
    for (title, change) in states {
        for part in ["home", "world"] {
            s.copy(&dir.join(format!("{part} at first")), &dir.join(part)).unwrap();
        }
        change();
        say(title, &["status", "--porcelain=v2", "--branch"]);
        if title == "without a git" {
            break;
        }
        say(title, &["status", "--porcelain"]);
        say(title, &["rev-parse", "--show-toplevel"]);
        say(title, &["merge-base", "--is-ancestor", "HEAD", "@{upstream}"]);
        say(title, &["for-each-ref", "--format=%(upstream:remotename) %(upstream:remoteref)", "refs/heads/main"]);
        say(title, &["ls-remote", "origin", "refs/heads/main"]);
        say(title, &["ls-remote", "origin", "refs/heads/other"]);
        for step in [&["pull", "--ff-only", "--quiet"][..], &["reset", "--hard", "--quiet", "@{upstream}"]] {
            say(title, step);
            say(title, &["rev-parse", "HEAD"]);
            say(title, &["status", "--porcelain=v2", "--branch"]);
            say(title, &["merge-base", "--is-ancestor", "HEAD", "@{upstream}"]);
        }
    }
    all
}

#[test]
fn the_git_made_of_data_says_what_the_real_one_says() {
    let (place, c) = (Place::new(), Computer::new());
    let real = git_says(&Mac::default(), &Real, &place.0);
    let made_up = git_says(&c, &c.hand(), Path::new("/w"));
    for (x, y) in real.iter().zip(&made_up) {
        assert_eq!(x, y, "the real one is on the left");
    }
    assert_eq!(real.len(), made_up.len());
}
