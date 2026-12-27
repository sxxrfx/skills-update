//! What the program asks of the computer it runs on. Everything goes through `System`, so that a test can hand in a
//! computer made of plain data, with its own disk, clock and tools, and stop it at any moment.
use std::any::Any;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod mac;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Folder,
    File,
    Link,
    /// A socket or another thing no skill has.
    Other,
}

/// What the disk says about one thing on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Found {
    pub kind: Kind,
    pub size: u64,
    /// When it was last written, in seconds and billionths.
    pub changed: (i64, i64),
    /// Which one it is, whatever its name is now.
    pub ino: u64,
    pub disk: u64,
    pub mode: u32,
    /// Locked in the Finder, so that nobody can change or delete it.
    pub locked: bool,
}

impl Found {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Folder
    }
}

/// One start of another program.
pub struct Call<'a> {
    pub program: &'a Path,
    pub args: &'a [&'a str],
    pub dir: &'a Path,
    pub settings: &'a [(String, String)],
    /// The folder for its output.
    pub scrap: &'a Path,
    /// Files in which its process writes its own number before it becomes the program.
    pub notes: &'a [PathBuf],
    pub limit: Duration,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// It ended by itself, with this number.
    Exit(i32),
    /// Something else ended it.
    Killed,
    /// It was given up after the time limit.
    TooLong,
    /// The person stopped the run.
    Stopped,
    /// It is not on this computer.
    Missing,
    /// It could not be started, or it left something running that does not stop.
    Stuck,
}

pub struct Ended {
    pub end: End,
    pub out: String,
    pub err: String,
}

pub trait System: Sync {
    /// The thing itself, also when it is a link.
    fn look(&self, place: &Path) -> io::Result<Found>;
    /// What a link leads to.
    fn follow(&self, place: &Path) -> io::Result<Found>;
    fn read(&self, file: &Path) -> io::Result<Vec<u8>>;
    /// The full names of what is in a folder.
    fn list(&self, dir: &Path) -> io::Result<Vec<PathBuf>>;
    /// The place without any link in its name.
    fn real(&self, place: &Path) -> io::Result<PathBuf>;
    /// The words in a link.
    fn leads_to(&self, link: &Path) -> io::Result<PathBuf>;
    /// Whether this person may put things in a folder and take them out.
    fn may_change(&self, dir: &Path) -> bool;

    fn make_dirs(&self, dir: &Path) -> io::Result<()>;
    /// Writes a file and waits until the disk has it.
    fn write(&self, file: &Path, text: &str, mode: Option<u32>) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Puts each of the two folders in the other's place, in one move that nothing can interrupt halfway.
    fn swap(&self, a: &Path, b: &Path) -> io::Result<()>;
    /// Copies a file or a whole folder with its times, in place of whatever is there.
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Removes a file, a link or a folder, also a locked one, and is content when there is nothing.
    fn remove(&self, place: &Path) -> io::Result<()>;

    /// Takes the lock, or says that someone else has it. The lock is let go when this program ends, however it ends.
    fn lock(&self, file: &Path) -> io::Result<Option<Box<dyn Any + Send>>>;
    fn me(&self) -> i32;
    /// When a process began, so that a number used again is not mistaken for it.
    fn began(&self, pid: i32) -> Option<u64>;
    fn group_lives(&self, group: i32) -> bool;
    /// Ends a tool and everything it started. False when something is still there afterwards.
    fn end_group(&self, group: i32) -> bool;
    fn run(&self, call: &Call) -> io::Result<Ended>;
    /// What `diff` says about two folders.
    fn diff(&self, old: &Path, new: &Path) -> String;

    fn var(&self, key: &str) -> Option<String>;
    fn user(&self) -> u32;
    /// Where the program can be found tomorrow. A link stays a link, so that a new version behind it is used at once.
    fn this_program(&self) -> io::Result<PathBuf>;
    fn now(&self) -> i64;
    fn sleep(&self, time: Duration);
    /// From now on Ctrl-C is a request to stop, and no longer the end.
    fn listen_for_stop(&self);
    /// Whether the person pressed Ctrl-C, or the system wants the program to leave.
    fn stopping(&self) -> bool;

    /// The width of the terminal, or nothing when the text goes to a file or another program.
    fn width(&self) -> Option<usize>;
    /// Whether what `warn` says is seen at once, so that the program can show how far it is.
    fn watched(&self) -> bool;
    fn say(&self, text: &str);
    fn warn(&self, text: &str);

    /// Runs all of the work, by itself side by side.
    fn beside(&self, work: Vec<Box<dyn FnOnce() + Send + '_>>) {
        std::thread::scope(|s| work.into_iter().for_each(|w| drop(s.spawn(w))));
    }

    fn is_dir(&self, place: &Path) -> bool {
        self.follow(place).is_ok_and(|f| f.is_dir())
    }
    fn exists(&self, place: &Path) -> bool {
        self.follow(place).is_ok()
    }
    fn is_link(&self, place: &Path) -> bool {
        self.look(place).is_ok_and(|f| f.kind == Kind::Link)
    }
    fn text(&self, file: &Path) -> io::Result<String> {
        String::from_utf8(self.read(file)?).map_err(io::Error::other)
    }
}

/// Writes a file so that a reader finds the old text or the new text, never a part.
pub fn write_whole(s: &dyn System, file: &Path, text: &str) -> io::Result<()> {
    let real = s.real(file).unwrap_or_else(|_| file.to_path_buf());
    let near = real.with_file_name(format!(".{}.skills-update", real.file_name().unwrap_or_default().to_string_lossy()));
    s.write(&near, text, s.follow(&real).ok().map(|f| f.mode))?;
    s.rename(&near, &real)
}

/// Whether everything in a folder can be deleted. Someone may have locked a file, or closed a folder to writing.
pub fn can_empty(s: &dyn System, place: &Path) -> bool {
    let Ok(found) = s.look(place) else { return false };
    !found.locked && (!found.is_dir() || s.may_change(place) && s.list(place).is_ok_and(|all| all.iter().all(|p| can_empty(s, p))))
}

/// Every file below a folder with its details, sorted, links not followed.
pub fn files(s: &dyn System, dir: &Path) -> io::Result<Vec<(PathBuf, Found)>> {
    let mut found = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(d) = queue.pop() {
        for path in s.list(&d)? {
            // What went away since the folder was listed is not part of it.
            let details = match s.look(&path) {
                Err(gone) if gone.kind() == io::ErrorKind::NotFound => continue,
                details => details?,
            };
            if details.is_dir() {
                queue.push(path)
            } else if path.file_name().is_some_and(|n| n != ".DS_Store") {
                found.push((path, details))
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

/// A number that stands for a folder or a file as it is now: names, sizes and times of change. A copy has the same one.
/// Git's own index is left out, because looking at a clone is enough to rewrite it.
pub fn mark(s: &dyn System, place: &Path) -> io::Result<String> {
    let mut hash = Hash::new();
    let own = |p: &Path| p.starts_with(".git") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("index"));
    let itself = s.look(place)?;
    let all = if itself.is_dir() { files(s, place)? } else { vec![(place.to_path_buf(), itself)] };
    for (path, found) in all {
        let short = path.strip_prefix(place).unwrap_or(&path);
        if !own(short) {
            hash.add(short.as_os_str().as_encoded_bytes());
            hash.add(format!("{} {} {}", found.size, found.changed.0, found.changed.1).as_bytes());
        }
    }
    Ok(hash.text())
}

/// A number that stands for what the files say, whenever they were written.
pub fn words_of(s: &dyn System, dir: &Path) -> io::Result<String> {
    let mut hash = Hash::new();
    for (path, found) in files(s, dir)? {
        hash.add(path.strip_prefix(dir).unwrap_or(&path).as_os_str().as_encoded_bytes());
        match found.kind {
            Kind::Link => hash.add(s.leads_to(&path)?.as_os_str().as_encoded_bytes()),
            Kind::File => hash.add(&s.read(&path)?),
            _ => {}
        }
    }
    Ok(hash.text())
}

/// A short name for a long one, without letters that a disk may refuse.
pub fn number_of(text: &str) -> String {
    let mut hash = Hash::new();
    hash.add(text.as_bytes());
    hash.text()
}

struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Hash(0xcbf2_9ce4_8422_2325)
    }
    fn add(&mut self, bytes: &[u8]) {
        bytes.iter().chain(&[0xff]).for_each(|b| self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    }
    fn text(&self) -> String {
        format!("{:016x}", self.0)
    }
}

/// The date and time where the person is.
pub fn local(at: i64) -> libc::tm {
    // SAFETY: plain data, filled in by the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    unsafe { libc::localtime_r(&raw const at, &raw mut tm) };
    tm
}
