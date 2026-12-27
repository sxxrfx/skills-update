//! The real computer: a Mac, or a Linux with a disk that can swap two folders.
use super::{Call, End, Ended, Found, Kind, System};
use std::any::Any;
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, IsTerminal, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set when someone presses Ctrl-C or the system asks the program to leave.
static STOP: AtomicBool = AtomicBool::new(false);

pub struct Mac {
    /// How long a tool may take to end after a polite request, and after one it cannot refuse.
    pub patience: [Duration; 2],
}

impl Default for Mac {
    fn default() -> Mac {
        Mac { patience: [Duration::from_millis(1500), Duration::from_millis(3000)] }
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

fn done(code: libc::c_int) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

fn found(m: &fs::Metadata) -> Found {
    let kind = match m.file_type() {
        t if t.is_dir() => Kind::Folder,
        t if t.is_file() => Kind::File,
        t if t.is_symlink() => Kind::Link,
        _ => Kind::Other,
    };
    #[cfg(target_os = "macos")]
    let locked =
        std::os::macos::fs::MetadataExt::st_flags(m) & (libc::UF_IMMUTABLE | libc::UF_APPEND | libc::SF_IMMUTABLE | libc::SF_APPEND) != 0;
    #[cfg(not(target_os = "macos"))]
    let locked = false;
    Found { kind, size: m.len(), changed: (m.mtime(), m.mtime_nsec()), ino: m.ino(), disk: m.dev(), mode: m.mode() & 0o7777, locked }
}

fn unlock(path: &Path) -> io::Result<()> {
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

impl System for Mac {
    fn look(&self, place: &Path) -> io::Result<Found> {
        fs::symlink_metadata(place).map(|m| found(&m))
    }
    fn follow(&self, place: &Path) -> io::Result<Found> {
        fs::metadata(place).map(|m| found(&m))
    }
    fn read(&self, file: &Path) -> io::Result<Vec<u8>> {
        fs::read(file)
    }
    fn list(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        fs::read_dir(dir)?.map(|e| Ok(e?.path())).collect()
    }
    fn real(&self, place: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(place)
    }
    fn leads_to(&self, link: &Path) -> io::Result<PathBuf> {
        fs::read_link(link)
    }
    fn may_change(&self, dir: &Path) -> bool {
        // SAFETY: a valid C string that outlives the call.
        c_path(dir).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK | libc::X_OK) } == 0)
    }

    fn make_dirs(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)
    }

    fn write(&self, file: &Path, text: &str, mode: Option<u32>) -> io::Result<()> {
        let mut f = File::create(file)?;
        f.write_all(text.as_bytes())?;
        if let Some(mode) = mode {
            f.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        // SAFETY: the descriptor belongs to `f`.
        done(unsafe { libc::fsync(f.as_raw_fd()) })
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        let (a, b) = (c_path(a)?, c_path(b)?);
        // SAFETY: both are valid C strings that outlive the call.
        #[cfg(target_os = "macos")]
        return done(unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) });
        // SAFETY: as above.
        #[cfg(not(target_os = "macos"))]
        return done(unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) });
    }

    /// On a Mac the copy shares its blocks with the original until one of them changes.
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            // CLONE_NOFOLLOW in sys/clonefile.h.
            const NOFOLLOW: u32 = 1;
            let (a, b) = (c_path(from)?, c_path(to)?);
            // A file that goes away meanwhile ends the copy, so it gets a few tries.
            for _ in 0..3 {
                self.remove(to)?;
                // SAFETY: both are valid C strings that outlive the call.
                if done(unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), NOFOLLOW) }).is_ok() {
                    return Ok(());
                }
            }
        }
        self.remove(to)?;
        let end = Command::new("/bin/cp").arg("-pPR").arg(from).arg(to).output()?;
        if end.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&end.stderr).trim().to_string())) }
    }

    /// A copy of something locked is locked too, so that is undone when it is in the way.
    fn remove(&self, path: &Path) -> io::Result<()> {
        let gone = || match fs::symlink_metadata(path) {
            Err(e) => Err(e),
            Ok(m) if m.is_dir() => fs::remove_dir_all(path),
            Ok(_) => fs::remove_file(path),
        };
        let denied = |e: io::Error| if e.kind() == io::ErrorKind::PermissionDenied { unlock(path).and_then(|()| gone()) } else { Err(e) };
        gone().or_else(denied).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    }

    fn lock(&self, file: &Path) -> io::Result<Option<Box<dyn Any + Send>>> {
        let f = File::options().create(true).append(true).open(file)?;
        // SAFETY: the descriptor belongs to `f`.
        match done(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }) {
            Ok(()) => Ok(Some(Box::new(f))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn me(&self) -> i32 {
        std::process::id().cast_signed()
    }

    /// In microseconds.
    fn began(&self, pid: i32) -> Option<u64> {
        began(pid)
    }

    fn group_lives(&self, group: i32) -> bool {
        // SAFETY: signal 0 only asks.
        unsafe { libc::kill(-group, 0) == 0 }
    }

    fn end_group(&self, group: i32) -> bool {
        for (signal, wait) in [libc::SIGTERM, libc::SIGKILL].into_iter().zip(self.patience) {
            let until = Instant::now() + wait;
            // SAFETY: the group was started by this program.
            unsafe { libc::kill(-group, signal) };
            while self.group_lives(group) && Instant::now() <= until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        !self.group_lives(group)
    }

    fn run(&self, call: &Call) -> io::Result<Ended> {
        // Files, not pipes: a helper that outlives the tool would keep a pipe open.
        let (mut out, mut err) = (scrap(call.scrap)?, scrap(call.scrap)?);
        let notes = call.notes.iter().map(File::create).collect::<io::Result<Vec<File>>>()?;
        let mut command = Command::new(call.program);
        command.args(call.args).current_dir(call.dir).envs(call.settings.iter().map(|(k, v)| (k, v)));
        command.stdin(Stdio::null()).stdout(out.try_clone()?).stderr(err.try_clone()?);
        // SAFETY: only calls that are allowed between fork and exec: setsid, getpid, proc_pidinfo and write, with a
        // buffer on the stack.
        unsafe {
            command.pre_exec(move || {
                // A session of its own: there is no terminal to ask for a password, and it can be ended as one group.
                libc::setsid();
                let pid = libc::getpid();
                let mut text = [0_u8; 48];
                let mut rest = &mut text[..];
                write!(rest, "{pid} {}", began(pid).unwrap_or(0))?;
                let len = 48 - rest.len();
                for note in &notes {
                    if libc::write(note.as_raw_fd(), text.as_ptr().cast(), len) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(())
            })
        };
        let mut child = command.spawn()?;
        let group = child.id().cast_signed();
        let (tell, told) = channel();
        let waiting = std::thread::spawn(move || tell.send(child.wait()));
        let start = Instant::now();
        let mut given_up = None;
        let status = loop {
            match told.recv_timeout(Duration::from_millis(50)) {
                Ok(status) => break status?,
                Err(RecvTimeoutError::Disconnected) => return Err(io::Error::other("lost sight of it")),
                Err(RecvTimeoutError::Timeout) if given_up.is_some() => {}
                Err(RecvTimeoutError::Timeout) => {
                    given_up = if self.stopping() {
                        Some(End::Stopped)
                    } else if start.elapsed() > call.limit {
                        Some(End::TooLong)
                    } else {
                        None
                    };
                    if given_up.is_some() {
                        self.end_group(group);
                    }
                }
            }
        };
        let _ = waiting.join();
        if self.group_lives(group) && !self.end_group(group) {
            return Err(io::Error::other("it left something running that does not stop"));
        }
        let end = given_up.unwrap_or_else(|| status.code().map_or(End::Killed, End::Exit));
        Ok(Ended { end, out: last_part(&mut out)?, err: last_part(&mut err)? })
    }

    fn diff(&self, old: &Path, new: &Path) -> String {
        let mut command = Command::new("/usr/bin/diff");
        command.args(["-ruN", "-x", ".git", "-x", ".DS_Store", "-x", ".in_use"]).arg(old).arg(new);
        command.output().map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).unwrap_or_default()
    }

    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn user(&self) -> u32 {
        // SAFETY: it only asks who runs this program.
        unsafe { libc::getuid() }
    }

    fn this_program(&self) -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    fn now(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().cast_signed())
    }

    fn sleep(&self, time: Duration) {
        std::thread::sleep(time);
    }

    fn listen_for_stop(&self) {
        extern "C" fn stop(_: libc::c_int) {
            STOP.store(true, Ordering::Relaxed);
        }
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            // SAFETY: the handler only stores to an atomic.
            unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) };
        }
    }

    fn stopping(&self) -> bool {
        STOP.load(Ordering::Relaxed)
    }

    fn width(&self) -> Option<usize> {
        if !io::stdout().is_terminal() {
            return None;
        }
        // SAFETY: plain data, filled in by the call.
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: the pointer is valid for the call, and standard output is always a valid descriptor number.
        let known = unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &raw mut size) } == 0 && size.ws_col > 0;
        Some(if known { usize::from(size.ws_col) } else { 80 })
    }

    fn watched(&self) -> bool {
        io::stderr().is_terminal()
    }

    /// It does not mind when nobody reads to the end.
    fn say(&self, text: &str) {
        let _ = io::stdout().write_all(text.as_bytes());
    }

    fn warn(&self, text: &str) {
        let _ = io::stderr().write_all(text.as_bytes());
    }
}

fn began(pid: i32) -> Option<u64> {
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

/// A file without a name, so there is nothing to clean up.
fn scrap(dir: &Path) -> io::Result<File> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let path = dir.join(format!("out-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let f = File::options().create_new(true).read(true).append(true).open(&path)?;
    fs::remove_file(path)?;
    Ok(f)
}

/// The last part of what a tool printed, which is where the result is.
fn last_part(f: &mut File) -> io::Result<String> {
    const MOST: u64 = 2_000_000;
    let len = f.metadata()?.len();
    f.seek(io::SeekFrom::Start(len.saturating_sub(MOST)))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
