//! What the program asks of the operating system, and nothing else.
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set when someone presses Ctrl-C or the system asks the program to leave.
pub static STOP: AtomicBool = AtomicBool::new(false);

pub fn listen_for_stop() {
    extern "C" fn stop(_: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic.
        unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) };
    }
}

pub fn stopping() -> bool {
    STOP.load(Ordering::Relaxed)
}

/// A place where a test may kill the program. It does nothing in a normal build.
#[cfg(not(feature = "steps"))]
pub fn step(_name: &str) {}

#[cfg(feature = "steps")]
pub fn step(name: &str) {
    use std::sync::atomic::AtomicUsize;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(log) = std::env::var_os("STEP_LOG") {
        let mut f = File::options().create(true).append(true).open(log).expect("the step log opens");
        f.write_all(format!("{n} {name}\n").as_bytes()).expect("the step log takes a line");
    }
    let here = |key: &str| std::env::var(key).is_ok_and(|v| v == n.to_string() || v == name);
    if here("STEP_KILL") {
        // SAFETY: ends this process.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    }
    assert!(!here("STEP_PANIC"), "a test asked for a fault at {name}");
    if here("STEP_WAIT") {
        let long = std::env::var("STEP_WAIT_MS").map_or(1500, |ms| ms.parse().expect("a number of milliseconds"));
        std::thread::sleep(Duration::from_millis(long));
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

fn done(code: libc::c_int) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Puts each of the two folders in the other's place, in one move that nothing can interrupt halfway.
pub fn swap(a: &Path, b: &Path) -> io::Result<()> {
    let (a, b) = (c_path(a)?, c_path(b)?);
    // SAFETY: both are valid C strings that outlive the call.
    #[cfg(target_os = "macos")]
    return done(unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) });
    // SAFETY: as above.
    #[cfg(not(target_os = "macos"))]
    return done(unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) });
}

/// Copies a file or a whole folder. On a Mac the copy shares its blocks with the original until one of them changes.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        // CLONE_NOFOLLOW in sys/clonefile.h.
        const NOFOLLOW: u32 = 1;
        let (a, b) = (c_path(from)?, c_path(to)?);
        // A file that goes away meanwhile ends the copy, so it gets a few tries.
        for _ in 0..3 {
            remove(to)?;
            // SAFETY: both are valid C strings that outlive the call.
            if done(unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), NOFOLLOW) }).is_ok() {
                return Ok(());
            }
        }
    }
    remove(to)?;
    let end = std::process::Command::new("/bin/cp").arg("-pPR").arg(from).arg(to).output()?;
    if end.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&end.stderr).trim().to_string())) }
}

/// Removes a file, a link or a folder, and is content when there is nothing. A copy of something locked is locked too,
/// so that is undone when it is in the way.
pub fn remove(path: &Path) -> io::Result<()> {
    let gone = || match fs::symlink_metadata(path) {
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    };
    let denied = |e: io::Error| if e.kind() == io::ErrorKind::PermissionDenied { unlock(path).and_then(|()| gone()) } else { Err(e) };
    gone().or_else(denied).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

fn unlock(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let m = fs::symlink_metadata(path)?;
    #[cfg(target_os = "macos")]
    if std::os::macos::fs::MetadataExt::st_flags(&m) != 0 {
        let path = c_path(path)?;
        // SAFETY: a valid C string that outlives the call.
        done(unsafe { libc::lchflags(path.as_ptr(), 0) })?;
    }
    if m.is_dir() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        fs::read_dir(path)?.try_for_each(|e| unlock(&e?.path()))?;
    }
    Ok(())
}

/// Whether everything in a folder can be deleted. Someone may have locked a file, or closed a folder to writing.
pub fn can_empty(place: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(place) else { return false };
    #[cfg(target_os = "macos")]
    if std::os::macos::fs::MetadataExt::st_flags(&m) & (libc::UF_IMMUTABLE | libc::UF_APPEND | libc::SF_IMMUTABLE | libc::SF_APPEND) != 0 {
        return false;
    }
    // SAFETY: a valid C string that outlives the call.
    let open = || c_path(place).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK | libc::X_OK) } == 0);
    !m.is_dir() || open() && fs::read_dir(place).is_ok_and(|mut all| all.all(|e| e.is_ok_and(|e| can_empty(&e.path()))))
}

/// Whether two folders can trade places, which only works on one disk.
#[cfg(not(feature = "steps"))]
pub fn on_disk(m: &fs::Metadata, disk: u64) -> bool {
    m.dev() == disk
}

#[cfg(feature = "steps")]
pub fn on_disk(m: &fs::Metadata, disk: u64) -> bool {
    m.dev() == disk && std::env::var_os("STEP_FAR").is_none()
}

/// Writes a file so that a reader finds the old text or the new text, never a part.
pub fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let near = real.with_file_name(format!(".{}.skills-update", real.file_name().unwrap_or_default().to_string_lossy()));
    let mut f = File::create(&near)?;
    f.write_all(text.as_bytes())?;
    if let Ok(old) = fs::metadata(&real) {
        f.set_permissions(old.permissions())?;
    }
    // SAFETY: the descriptor belongs to `f`.
    done(unsafe { libc::fsync(std::os::fd::AsRawFd::as_raw_fd(&f)) })?;
    fs::rename(&near, &real)
}

/// Every file below a folder with its details, sorted, links not followed.
pub fn files(dir: &Path) -> io::Result<Vec<(PathBuf, fs::Metadata)>> {
    let mut found = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(d) = queue.pop() {
        for e in fs::read_dir(d)? {
            let e = e?;
            // What went away since the folder was listed is not part of it.
            let (path, details) = match e.metadata() {
                Err(gone) if gone.kind() == io::ErrorKind::NotFound => continue,
                details => (e.path(), details?),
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
pub fn mark(place: &Path) -> io::Result<String> {
    let mut hash = Hash::new();
    let own = |p: &Path| p.starts_with(".git") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("index"));
    let all = if fs::symlink_metadata(place)?.is_dir() { files(place)? } else { vec![(place.to_path_buf(), fs::symlink_metadata(place)?)] };
    for (path, m) in all {
        let short = path.strip_prefix(place).unwrap_or(&path);
        if !own(short) {
            hash.add(short.as_os_str().as_bytes());
            hash.add(format!("{} {} {}", m.len(), m.mtime(), m.mtime_nsec()).as_bytes());
        }
    }
    Ok(hash.text())
}

/// A number that stands for what the files say, whenever they were written.
pub fn words_of(dir: &Path) -> io::Result<String> {
    let mut hash = Hash::new();
    for (path, m) in files(dir)? {
        hash.add(path.strip_prefix(dir).unwrap_or(&path).as_os_str().as_bytes());
        if m.is_symlink() {
            hash.add(fs::read_link(&path)?.as_os_str().as_bytes())
        } else if m.is_file() {
            hash.add(&fs::read(&path)?)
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

/// Takes the lock, or says that someone else has it. The system lets go of it when this program ends, however it ends.
pub fn lock(file: &Path) -> io::Result<Option<File>> {
    use std::os::fd::AsRawFd;
    let f = File::options().create(true).append(true).open(file)?;
    // SAFETY: the descriptor belongs to `f`.
    match done(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }) {
        Ok(()) => Ok(Some(f)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}

/// When a process began, in microseconds, so that a number used again is not mistaken for it.
pub fn began(pid: i32) -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: plain data, filled in by the call, whose size is passed along.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        // SAFETY: as above.
        let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
        (got == size).then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
    }
}

pub fn group_lives(group: i32) -> bool {
    // SAFETY: signal 0 only asks.
    unsafe { libc::kill(-group, 0) == 0 }
}

/// Ends a tool and everything it started, politely first. False when something is still there afterwards.
pub fn end_group(group: i32) -> bool {
    for (signal, wait) in [(libc::SIGTERM, 1500), (libc::SIGKILL, 3000)] {
        let until = Instant::now() + Duration::from_millis(wait);
        // SAFETY: the group was started by this program.
        unsafe { libc::kill(-group, signal) };
        while group_lives(group) {
            if Instant::now() > until {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    !group_lives(group)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().cast_signed())
}

pub fn local(at: i64) -> libc::tm {
    // SAFETY: plain data, filled in by the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    unsafe { libc::localtime_r(&raw const at, &raw mut tm) };
    tm
}

/// The width of the terminal, or nothing when the text goes to a file or another program.
pub fn terminal_width() -> Option<usize> {
    // SAFETY: plain data, filled in by the call.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: standard output is always a valid descriptor number.
    let tty = unsafe { libc::isatty(1) == 1 };
    // SAFETY: the pointer is valid for the call.
    let known = tty && unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &raw mut size) } == 0 && size.ws_col > 0;
    tty.then_some(if known { usize::from(size.ws_col) } else { 80 })
}
