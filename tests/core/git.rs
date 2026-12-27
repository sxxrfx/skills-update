//! A git that keeps its history as JSON in `.git/made-up`, for the few commands the program gives and the stand-ins
//! need. What the real one prints is checked against the real one, in `tests/real.rs`.
use crate::tests::stand_ins::{Host, files, hash};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const HISTORY: &str = ".git/made-up";

struct Repo<'a> {
    h: &'a dyn Host,
    dir: PathBuf,
    /// Commits by their number, what is checked out, and where it came from.
    all: Value,
}

type Said = Result<String, (i32, String)>;

fn bad<T>(code: i32, text: &str) -> Result<T, (i32, String)> {
    Err((code, text.to_string()))
}

impl<'a> Repo<'a> {
    fn open(h: &'a dyn Host, dir: &Path) -> Option<Repo<'a>> {
        let all = serde_json::from_str(&h.read(&dir.join(HISTORY))?).unwrap();
        Some(Repo { h, dir: dir.to_path_buf(), all })
    }

    /// As the real one does: a new file beside it, which then takes its place.
    fn save(&self) {
        let (file, new) = (self.dir.join(HISTORY), self.dir.join(".git/made-up.lock"));
        self.h.write(&new, &self.all.to_string());
        self.h.rename(&new, &file).unwrap();
    }

    fn id(&self, name: &str) -> Option<String> {
        let id = match name {
            "HEAD" => self.all["head"].as_str(),
            "HEAD~1" => self.all["commits"][self.all["head"].as_str()?]["parent"].as_str(),
            "@{upstream}" => self.all["seen"].as_str(),
            id => Some(id),
        };
        id.filter(|id| !self.all["commits"][*id].is_null()).map(str::to_string)
    }

    fn is_before(&self, old: &str, new: &str) -> bool {
        let mut at = Some(new.to_string());
        while let Some(id) = at {
            if id == old {
                return true;
            }
            at = self.all["commits"][&id]["parent"].as_str().map(str::to_string);
        }
        false
    }

    /// The files of the commit that is checked out.
    fn committed(&self) -> Map<String, Value> {
        self.all["commits"][self.all["head"].as_str().unwrap_or_default()]["files"].as_object().cloned().unwrap_or_default()
    }

    fn on_disk(&self) -> Map<String, Value> {
        let all = files(self.h, &self.dir).into_iter();
        all.map(|f| (f.display().to_string(), json!(self.h.read(&self.dir.join(&f)).unwrap_or_default()))).collect()
    }

    /// Changed, missing and new files, each with the letters git gives it.
    fn changes(&self) -> Vec<(&'static str, String)> {
        let (old, new) = (self.committed(), self.on_disk());
        let mut all: Vec<(&str, String)> = old
            .iter()
            .filter(|(f, text)| new.get(*f) != Some(text))
            .map(|(f, _)| (if new.contains_key(f) { " M" } else { " D" }, f.clone()))
            .collect();
        all.extend(new.keys().filter(|f| !old.contains_key(*f)).map(|f| ("??", f.clone())));
        all
    }

    fn check_out(&mut self, id: &str) {
        let (old, new) = (self.on_disk(), self.all["commits"][id]["files"].as_object().unwrap().clone());
        for (f, text) in new.iter().filter(|(f, text)| old.get(*f) != Some(text)) {
            let file = self.dir.join(f);
            self.h.make_dirs(file.parent().unwrap());
            self.h.write(&file, text.as_str().unwrap());
        }
        for f in self.committed().keys().filter(|f| !new.contains_key(*f)) {
            self.h.remove(&self.dir.join(f));
        }
        self.h.write(&self.dir.join(".git/index"), id);
        self.all["head"] = json!(id);
        self.save();
    }

    fn commit(&mut self, words: &str, parent: &Value) {
        let files = self.on_disk();
        let id = hash(&format!("{words} {parent} {}", json!(files)));
        self.all["commits"][&id] = json!({"parent": parent, "files": files});
        self.all["head"] = json!(id);
        self.save();
    }
}

/// Runs one command in `dir`, and gives what it prints, or the number it ends with and why.
pub fn git(h: &dyn Host, dir: &Path, args: &[&str]) -> Said {
    match args {
        ["init", ..] => {
            h.make_dirs(&dir.join(".git"));
            Repo { h, dir: dir.into(), all: json!({"commits": {}, "head": null}) }.save();
            return Ok(String::new());
        }
        ["clone", "-q", from, to] => {
            let origin = Repo::open(h, Path::new(from)).unwrap();
            let to = Path::new(to);
            h.make_dirs(&to.join(".git"));
            let head = origin.all["head"].clone();
            let mut new =
                Repo { h, dir: to.into(), all: json!({"commits": origin.all["commits"], "head": null, "seen": head, "origin": from}) };
            new.check_out(head.as_str().unwrap());
            return Ok(String::new());
        }
        _ => {}
    }
    let Some(mut r) = Repo::open(h, dir) else { return bad(128, "fatal: not a git repository (or any of the parent directories): .git") };
    let origin = r.all["origin"].as_str().map(PathBuf::from);
    let head = r.all["head"].as_str().unwrap_or_default().to_string();
    match args {
        ["add", ..] => Ok(String::new()),
        ["commit", rest @ ..] => {
            let words = rest.last().unwrap();
            let parent = if rest.contains(&"--amend") { r.all["commits"][&head]["parent"].clone() } else { r.all["head"].clone() };
            r.commit(words, &parent);
            Ok(String::new())
        }
        ["status", "--porcelain=v2", "--branch"] => {
            let mut said = format!("# branch.oid {head}\n# branch.head main\n");
            if let Some(seen) = r.all["seen"].as_str() {
                let ahead = u32::from(!r.is_before(&head, seen));
                said += &format!("# branch.upstream origin/main\n# branch.ab +{ahead} -{}\n", u32::from(!r.is_before(seen, &head)));
            }
            for (letters, f) in r.changes() {
                let letters = letters.replace(' ', ".");
                said += &if letters == "??" {
                    format!("? {f}\n")
                } else {
                    let now = if letters == ".D" { "000000" } else { "100644" };
                    format!("1 {letters} N... 100644 100644 {now} {head} {head} {f}\n")
                };
            }
            Ok(said)
        }
        ["status", "--porcelain"] => Ok(r.changes().into_iter().map(|(letters, f)| format!("{letters} {f}\n")).collect()),
        ["for-each-ref", _, "refs/heads/main"] => Ok(if origin.is_some() { "origin refs/heads/main\n".into() } else { " \n".into() }),
        ["ls-remote", "origin", name] => {
            let Some(from) = origin.and_then(|o| Repo::open(h, &o)) else { return bad(128, "fatal: repository not found") };
            let head = from.all["head"].as_str().unwrap();
            Ok(if *name == "refs/heads/main" && from.all["gone"].is_null() { format!("{head}\t{name}\n") } else { String::new() })
        }
        [.., "@{upstream}"] if r.all["seen"].is_null() => bad(128, "fatal: no upstream configured for branch 'main'"),
        ["merge-base", "--is-ancestor", old, new] => match (r.id(old), r.id(new)) {
            (Some(old), Some(new)) if r.is_before(&old, &new) => Ok(String::new()),
            (Some(_), Some(_)) => bad(1, ""),
            _ => bad(128, "fatal: Not a valid commit name"),
        },
        ["rev-parse", "--show-toplevel"] => {
            Ok(r.all["elsewhere"].as_str().map_or_else(|| h.real(dir).unwrap().display().to_string(), str::to_string) + "\n")
        }
        ["rev-parse", "HEAD"] => Ok(format!("{head}\n")),
        ["pull", "--ff-only", "--quiet"] => {
            if h.there(&dir.join(".git/index.lock")) {
                return bad(128, "fatal: Unable to create '.git/index.lock': File exists.");
            }
            if origin.is_none() {
                return bad(
                    1,
                    "There is no tracking information for the current branch.\n\n    git branch --set-upstream-to=<remote>/<branch> main\n",
                );
            }
            let Some(from) = origin.and_then(|o| Repo::open(h, &o)) else { return bad(128, "fatal: repository not found") };
            for (id, commit) in from.all["commits"].as_object().unwrap() {
                r.all["commits"][id] = commit.clone();
            }
            r.all["seen"] = from.all["head"].clone();
            r.save();
            let seen = r.id("@{upstream}").unwrap();
            if !r.is_before(&head, &seen) {
                return bad(128, "fatal: Not possible to fast-forward, aborting.");
            }
            let (old, new) = (r.committed(), r.all["commits"][&seen]["files"].clone());
            let edited = |(letters, f): &(&str, String)| match *letters {
                " M" => new[f] != old[f],
                "??" => !new[f].is_null(),
                _ => false,
            };
            if let Some((_, f)) = r.changes().iter().find(|c| edited(c)) {
                return bad(
                    1,
                    &format!("error: Your local changes to the following files would be overwritten by merge:\n\t{f}\nAborting"),
                );
            }
            r.check_out(&seen);
            Ok(String::new())
        }
        ["reset", rest @ ..] => {
            let id = r.id(rest.last().unwrap()).unwrap();
            r.check_out(&id);
            Ok(String::new())
        }
        other => panic!("nobody plays git {other:?}"),
    }
}
