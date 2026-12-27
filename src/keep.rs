//! A skill is never half updated and never lost.
//!
//! Before a tool may write, everything it can change is copied, and a note of that is put on the disk. The tool writes
//! either in the real place or in the copy, never in both. Afterwards the disk is looked at. What is whole stays, and
//! anything else is put back. When the program is killed in between, the note is still there and the next run puts it
//! back. Every step can be done twice, because a kill can come right after it.
use crate::sys::{self, System};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// A folder the tool writes in place.
    Folder,
    /// A folder the tool sees only as a copy, which takes its place when it is whole.
    Staged,
    /// A file that is put back as a whole, because its parts belong together.
    File,
    /// One entry of a JSON file that other programs may be writing too.
    Entry,
}

/// One thing a tool can change.
#[derive(Clone, Debug)]
pub struct Part {
    kind: Kind,
    place: PathBuf,
    keys: Vec<String>,
}

pub fn folder(place: impl Into<PathBuf>) -> Part {
    Part { kind: Kind::Folder, place: place.into(), keys: vec![] }
}
pub fn staged(place: impl Into<PathBuf>) -> Part {
    Part { kind: Kind::Staged, place: place.into(), keys: vec![] }
}
pub fn file(place: impl Into<PathBuf>) -> Part {
    Part { kind: Kind::File, place: place.into(), keys: vec![] }
}
pub fn entry(place: impl Into<PathBuf>, keys: &[&str]) -> Part {
    Part { kind: Kind::Entry, place: place.into(), keys: keys.iter().map(ToString::to_string).collect() }
}

/// A part with its copy, as the note on the disk describes it.
struct Kept {
    part: Part,
    copy: PathBuf,
    /// Stands for the original. Nothing when there was no original.
    mark: Option<String>,
    /// Which folder on the disk the original was, whatever its name is now.
    ino: u64,
}

/// Copies of everything one command may change.
pub struct Job<'a> {
    s: &'a dyn System,
    dir: PathBuf,
    kept: Vec<Kept>,
    /// The parts that could not be put back.
    behind: RefCell<Vec<usize>>,
}

const NOTE: &str = "note.json";
const TOOL: &str = "tool";
/// How a folder for a copy on another disk starts.
const BESIDE: &str = ".skills-update-";

impl<'a> Job<'a> {
    /// Notes what is copied where, makes the copies, and gives the folder its final name last. A job with that name is
    /// complete, and only then may a tool start.
    pub fn open(s: &'a dyn System, state: &Path, name: &str, parts: Vec<Part>) -> io::Result<Job<'a>> {
        if let Some(p) = parts.iter().find(|p| still_open(s, state, p)) {
            return Err(io::Error::other(format!("the version before it still has to be put back in {}", p.place.display())));
        }
        let start: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
        let dir = state.join("open").join(format!("{start}-{}", sys::number_of(name)));
        let new = dir.with_extension("new");
        clear(s, &new)?;
        match copy_all(s, &dir, &new, parts).and_then(|kept| s.rename(&new, &dir).map(|()| kept)) {
            Ok(kept) => Ok(Job { s, dir, kept, behind: RefCell::default() }),
            Err(e) => {
                // What cannot be deleted now is in nobody's way, and the next run tries again.
                let _ = clear(s, &new);
                Err(e)
            }
        }
    }

    /// Where the copy of a part is.
    pub fn copy(&self, i: usize) -> &Path {
        &self.kept[i].copy
    }

    /// Where a tool's process notes its number before it becomes the tool, so the next run can end it if this one is
    /// killed.
    pub fn tool_note(&self) -> PathBuf {
        self.dir.join(TOOL)
    }

    /// Moves a finished copy into its place. False when the skill was changed by someone else meanwhile, and then
    /// their version stays.
    pub fn take(&self, i: usize) -> io::Result<bool> {
        let k = &self.kept[i];
        self.s.swap(&k.copy, &k.part.place)?;
        // If the original is not what was copied, someone edited it in between, and it goes back to its place.
        if sys::mark(self.s, &k.copy).ok() == k.mark {
            return Ok(true);
        }
        self.put_back(i)?;
        Ok(false)
    }

    /// Makes a part what it was before the tool ran.
    pub fn put_back(&self, i: usize) -> io::Result<()> {
        self.kept[i].put_back(self.s).inspect_err(|_| self.behind.borrow_mut().push(i))
    }

    /// Whether the disk still has exactly what was there before.
    pub fn untouched(&self, i: usize) -> bool {
        self.kept[i].in_place(self.s)
    }

    /// Forgets the copies, but not of what could not be put back: those stay for the next look. False when it is still
    /// open for anything else.
    pub fn close(self) -> bool {
        let behind = self.behind.take();
        if behind.is_empty() {
            close(self.s, &self.dir).is_ok() || !self.s.exists(&self.dir)
        } else {
            write_note(self.s, &self.dir, behind.iter().map(|i| &self.kept[*i])).is_ok()
        }
    }
}

/// Notes in `new` what is copied where, and makes the copies. The note names them as they are once `new` is `dir`.
fn copy_all(s: &dyn System, dir: &Path, new: &Path, parts: Vec<Part>) -> io::Result<Vec<Kept>> {
    s.make_dirs(new)?;
    let disk = s.follow(new)?.disk;
    let mut kept = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        let there = s.look(&part.place).ok();
        let mark = if there.is_some() { Some(sys::mark(s, &part.place)?) } else { None };
        let name = part.place.file_name().unwrap_or_default();
        // On another disk the copy lives beside the original, in a folder with nothing else in it.
        let far = there.as_ref().is_some_and(|m| m.is_dir() && m.disk != disk);
        let own = if far {
            part.place.with_file_name(format!("{BESIDE}{}", sys::number_of(&format!("{i} {name:?}"))))
        } else {
            dir.join(i.to_string())
        };
        let copy = own.join(name);
        kept.push(Kept { copy, mark, ino: there.map_or(0, |m| m.ino), part });
    }
    write_note(s, new, kept.iter())?;
    for k in &kept {
        let to = k.copy.strip_prefix(dir).map_or(k.copy.clone(), |short| new.join(short));
        s.make_dirs(to.parent().unwrap_or(new))?;
        if k.mark.is_some() {
            s.copy(&k.part.place, &to)?;
            if Some(sys::mark(s, &to)?) != k.mark {
                return Err(io::Error::other("it is being changed right now"));
            }
        }
    }
    Ok(kept)
}

fn write_note<'a>(s: &dyn System, dir: &Path, all: impl Iterator<Item = &'a Kept>) -> io::Result<()> {
    sys::write_whole(s, &dir.join(NOTE), &Value::from(all.map(Kept::to_note).collect::<Vec<_>>()).to_string())
}

impl Kept {
    /// What a person calls it.
    fn name(&self) -> String {
        let last = self.part.place.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.part.keys.last().map_or(last, |k| k.split('@').next().unwrap_or(k).to_string())
    }

    fn to_note(&self) -> Value {
        json!({"kind": format!("{:?}", self.part.kind), "place": self.part.place, "keys": self.part.keys, "copy": self.copy, "mark": self.mark, "ino": self.ino})
    }

    fn from_note(note: &Value) -> Option<Kept> {
        let kind = [Kind::Folder, Kind::Staged, Kind::File, Kind::Entry].into_iter().find(|k| note["kind"] == format!("{k:?}"))?;
        let keys = note["keys"].as_array()?.iter().filter_map(|k| k.as_str().map(str::to_string)).collect();
        let part = Part { kind, place: note["place"].as_str()?.into(), keys };
        Some(Kept {
            part,
            copy: note["copy"].as_str()?.into(),
            mark: note["mark"].as_str().map(str::to_string),
            ino: note["ino"].as_u64()?,
        })
    }

    fn in_place(&self, s: &dyn System) -> bool {
        sys::mark(s, &self.part.place).ok() == self.mark
    }

    /// After a swap the original is where the copy was.
    fn swapped(&self, s: &dyn System) -> bool {
        self.mark.is_some() && s.look(&self.copy).is_ok_and(|m| m.ino == self.ino)
    }

    fn put_back(&self, s: &dyn System) -> io::Result<()> {
        let place = &self.part.place;
        match (self.part.kind, &self.mark) {
            (Kind::Staged, _) if self.swapped(s) => s.swap(&self.copy, place),
            (Kind::Staged, _) => Ok(()),
            (Kind::Entry, _) => self.put_entry_back(s),
            _ if self.in_place(s) => Ok(()),
            (_, None) => s.remove(place),
            (_, Some(mark)) if sys::mark(s, &self.copy).ok().as_ref() != Some(mark) => Err(io::Error::other("its copy is not whole")),
            (kind, Some(_)) => {
                let above = place.parent().unwrap_or(place);
                s.make_dirs(above)?;
                if kind == Kind::File {
                    return sys::write_whole(s, place, &s.text(&self.copy)?);
                }
                let moved = if s.look(place).is_err() { s.rename(&self.copy, place) } else { s.swap(&self.copy, place) };
                // A write-protected folder can't go into another folder, but a copy of it can be made there. The copy
                // here stays whole meanwhile, so this too can be done again.
                moved.or_else(|e| if s.may_change(above) { s.copy(&self.copy, place) } else { Err(e) })
            }
        }
    }

    fn put_entry_back(&self, s: &dyn System) -> io::Result<()> {
        let place = &self.part.place;
        let text = if self.mark.is_some() { Some(s.text(&self.copy)?) } else { None };
        let old: Value = text.as_deref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        let now = s.text(place).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let Some(mut now) = now.filter(Value::is_object) else {
            // Half written: nothing in it can be trusted, so all of it goes back.
            return text.map_or_else(|| s.remove(place), |t| sys::write_whole(s, place, &t));
        };
        let path: Vec<&str> = self.part.keys.iter().map(String::as_str).collect();
        let was = at(&old, &path);
        if at(&now, &path) == was {
            return Ok(());
        }
        let strange = || io::Error::other("its list has a shape this program does not know");
        let (last, above) = path.split_last().ok_or_else(strange)?;
        let mut spot = now.as_object_mut().ok_or_else(strange)?;
        for key in above {
            spot = spot.entry(*key).or_insert_with(|| Value::Object(Map::new())).as_object_mut().ok_or_else(strange)?;
        }
        match was {
            Some(v) => drop(spot.insert((*last).to_string(), v.clone())),
            None => drop(spot.shift_remove(*last)),
        }
        sys::write_whole(s, place, &serde_json::to_string_pretty(&now)?)
    }
}

pub fn at<'a>(all: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().try_fold(all, |v, k| v.get(k))
}

fn read_note(s: &dyn System, dir: &Path) -> io::Result<Vec<Kept>> {
    let note: Value = serde_json::from_str(&s.text(&dir.join(NOTE))?)?;
    let all: Option<Vec<Kept>> = note.as_array().and_then(|a| a.iter().map(Kept::from_note).collect());
    all.ok_or_else(|| io::Error::other("its note cannot be read"))
}

/// The folders of jobs, without the notes the Finder leaves there. One with an ending is not open.
fn jobs(s: &dyn System, state: &Path) -> impl Iterator<Item = PathBuf> {
    s.list(&state.join("open")).into_iter().flatten().filter(|d| s.is_dir(d))
}

/// Whether anything was left behind by an earlier run.
pub fn any_open(s: &dyn System, state: &Path) -> bool {
    jobs(s, state).next().is_some()
}

/// Whether a copy of this folder has to live beside it.
pub fn is_far(s: &dyn System, state: &Path, place: &Path) -> bool {
    s.follow(state).and_then(|mine| Ok(s.follow(place)?.disk != mine.disk)).unwrap_or(false)
}

/// Whether another job may still have to put this back. Two entries of one file do not get in each other's way.
fn still_open(s: &dyn System, state: &Path, part: &Part) -> bool {
    let open = jobs(s, state).filter(|d| d.extension().is_none());
    open.flat_map(|d| read_note(s, &d).unwrap_or_default())
        .any(|k| k.part.place == part.place && (k.part.kind != Kind::Entry || k.part.keys == part.keys))
}

/// Deletes a job that is not open, and any copy it had to keep on another disk.
fn clear(s: &dyn System, dir: &Path) -> io::Result<()> {
    for k in read_note(s, dir).unwrap_or_default() {
        if let Some(own) = k.copy.parent().filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(BESIDE))) {
            s.remove(own)?;
        }
    }
    s.remove(dir)
}

/// The folder loses its name first, so a kill while deleting never looks like an open job.
fn close(s: &dyn System, dir: &Path) -> io::Result<()> {
    let old = dir.with_extension("old");
    clear(s, &old)?;
    s.rename(dir, &old)?;
    clear(s, &old)
}

/// Something that could not be put back. Its copy is kept.
#[derive(Clone, Debug)]
pub struct Stuck {
    pub name: String,
    pub dir: PathBuf,
    pub why: String,
}

impl std::fmt::Display for Stuck {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "The version before it could not be put back: {}. Its copy is in {}.", self.why.trim_end_matches('.'), self.dir.display())
    }
}

/// Finishes what an earlier run left behind.
pub fn recover(s: &dyn System, state: &Path) -> Vec<Stuck> {
    let (open, closed): (Vec<PathBuf>, Vec<PathBuf>) = jobs(s, state).partition(|d| d.extension().is_none());
    // These are only in the way of a new job of the same name, and that one says so.
    closed.iter().for_each(|d| drop(clear(s, d)));
    let mut stuck: Vec<Stuck> = Vec::new();
    for dir in open {
        let here = |name: String, e: &io::Error| Stuck { name, dir: dir.clone(), why: e.to_string() };
        let all = match end_leftover(s, &dir).and_then(|()| read_note(s, &dir)) {
            Ok(all) => all,
            Err(e) => {
                let names = read_note(s, &dir).unwrap_or_default();
                stuck.push(here(names.first().map_or_else(|| "A marketplace".into(), Kept::name), &e));
                continue;
            }
        };
        let behind: Vec<(Kept, io::Error)> = all.into_iter().filter_map(|k| k.put_back(s).err().map(|e| (k, e))).collect();
        let put_away = if behind.is_empty() { close(s, &dir) } else { write_note(s, &dir, behind.iter().map(|(k, _)| k)) };
        stuck.extend(behind.iter().map(|(k, e)| here(k.name(), e)));
        if let (Err(e), true) = (put_away, behind.is_empty()) {
            stuck.push(here("A skill".into(), &e));
        }
    }
    stuck.dedup_by(|a, b| a.name == b.name && a.dir == b.dir);
    stuck
}

/// The tool may have outlived the run that started it. It has to stop writing before anything is put back.
fn end_leftover(s: &dyn System, dir: &Path) -> io::Result<()> {
    let text = s.text(&dir.join(TOOL)).unwrap_or_default();
    let Some((Ok(pid), Ok(then))) = text.split_once(' ').map(|(p, t)| (p.parse::<i32>(), t.parse::<u64>())) else { return Ok(()) };
    match s.began(pid) {
        // The number belongs to another program by now, so the tool and everything it started are gone.
        Some(now) if now != then => Ok(()),
        _ if !s.group_lives(pid) || s.end_group(pid) => Ok(()),
        _ => Err(io::Error::other("the tool that was updating it does not stop")),
    }
}
