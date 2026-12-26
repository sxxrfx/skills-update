//! Runs another program with a time limit, and ends it with everything it started.
use crate::keep::Job;
use crate::sys;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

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

pub struct Answer {
    pub end: End,
    pub out: String,
    pub err: String,
    /// The command as a person would type it, for `show`.
    pub line: String,
}

impl Answer {
    pub fn good(&self) -> bool {
        self.end == End::Exit(0)
    }

    pub fn all(&self) -> String {
        format!("{}\n{}", self.err, self.out)
    }
}

pub struct Asker {
    pub home: PathBuf,
    pub path: String,
    pub state: PathBuf,
    pub limit: Duration,
}

impl Asker {
    pub fn find(&self, tool: &str) -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        std::env::split_paths(&self.path)
            .map(|d| d.join(tool))
            .find(|f| fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
    }

    /// Runs `tool` and waits for it. Every job it may write in knows which process that is.
    pub fn ask(&self, tool: &str, args: &[&str], dir: &Path, jobs: &[&Job]) -> Answer {
        let line = format!("{tool} {}", args.join(" "));
        let ended = |end| Answer { end, out: String::new(), err: String::new(), line: line.clone() };
        if sys::stopping() {
            return ended(End::Stopped);
        }
        let Some(program) = self.find(tool) else { return ended(End::Missing) };
        match self.run(&program, args, dir, jobs) {
            Ok((end, out, err)) => Answer { end, out, err, line },
            Err(e) => Answer { err: e.to_string(), ..ended(End::Stuck) },
        }
    }

    fn run(&self, program: &Path, args: &[&str], dir: &Path, jobs: &[&Job]) -> io::Result<(End, String, String)> {
        // Files, not pipes: a helper that outlives the tool would keep a pipe open.
        let (mut out, mut err) = (self.scrap()?, self.scrap()?);
        let notes = jobs.iter().map(|j| File::create(j.tool_note())).collect::<io::Result<Vec<File>>>()?;
        let mut command = Command::new(program);
        command.args(args).current_dir(dir).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(err.try_clone()?);
        command
            .env("PATH", &self.path)
            .env("NO_COLOR", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_OPTIONAL_LOCKS", "0");
        if std::env::var_os("GIT_CONFIG_COUNT").is_none() {
            // Git tidies up in the background, which would go on after git has ended.
            let calm = [("gc.auto", "0"), ("maintenance.auto", "false")];
            command.env("GIT_CONFIG_COUNT", "2").envs(
                calm.iter()
                    .enumerate()
                    .flat_map(|(i, (k, v))| [(format!("GIT_CONFIG_KEY_{i}"), *k), (format!("GIT_CONFIG_VALUE_{i}"), *v)]),
            );
        }
        // SAFETY: only calls that are allowed between fork and exec: setsid, getpid, proc_pidinfo and write, with a
        // buffer on the stack.
        unsafe {
            command.pre_exec(move || {
                // A session of its own: there is no terminal to ask for a password, and it can be ended as one group.
                libc::setsid();
                let pid = libc::getpid();
                let mut text = [0_u8; 48];
                let mut rest = &mut text[..];
                write!(rest, "{pid} {}", sys::began(pid).unwrap_or(0))?;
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
        sys::step(if jobs.is_empty() { "started" } else { "writing" });
        let group = child.id().cast_signed();
        let (tell, told) = channel();
        let waiting = std::thread::spawn(move || tell.send(child.wait()));
        let began = Instant::now();
        let mut given_up = None;
        let status = loop {
            match told.recv_timeout(Duration::from_millis(50)) {
                Ok(status) => break status?,
                Err(RecvTimeoutError::Disconnected) => return Err(io::Error::other("lost sight of it")),
                Err(RecvTimeoutError::Timeout) if given_up.is_some() => {}
                Err(RecvTimeoutError::Timeout) => {
                    given_up = if sys::stopping() {
                        Some(End::Stopped)
                    } else if began.elapsed() > self.limit {
                        Some(End::TooLong)
                    } else {
                        None
                    };
                    if given_up.is_some() {
                        sys::end_group(group);
                    }
                }
            }
        };
        let _ = waiting.join();
        sys::step("ended");
        if sys::group_lives(group) && !sys::end_group(group) {
            return Err(io::Error::other("it left something running that does not stop"));
        }
        let end = given_up.unwrap_or_else(|| status.code().map_or(End::Killed, End::Exit));
        Ok((end, read(&mut out)?, read(&mut err)?))
    }

    /// A file without a name, so there is nothing to clean up.
    fn scrap(&self) -> io::Result<File> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let path = self.state.join(format!("out-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let f = File::options().create_new(true).read(true).append(true).open(&path)?;
        fs::remove_file(path)?;
        Ok(f)
    }
}

/// The last part of what a tool printed, which is where the result is.
fn read(f: &mut File) -> io::Result<String> {
    const MOST: u64 = 2_000_000;
    let len = f.metadata()?.len();
    f.seek(io::SeekFrom::Start(len.saturating_sub(MOST)))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok(plain(&String::from_utf8_lossy(&bytes)))
}

/// Text without colors, cursor moves and lines that were drawn over.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while chars.next().is_some_and(|c| c != '\u{7}' && c != '\u{1b}') {},
                _ => {}
            },
            '\r' if chars.peek() != Some(&'\n') => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}
