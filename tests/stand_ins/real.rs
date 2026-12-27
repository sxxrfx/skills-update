//! The real disk and the real git, for a stand-in that is a program of its own.
use super::{Host, Rules};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

pub struct Real;

/// The real git. On a Mac the one in /usr/bin only looks for it, which takes three times as long as git itself.
pub fn git_program() -> &'static Path {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    FOUND.get_or_init(|| {
        let known = std::env::var_os("STAND_IN_GIT").map(PathBuf::from);
        let look = || Command::new("/usr/bin/xcrun").args(["-f", "git"]).output().ok().filter(|o| o.status.success());
        let found = || look().map(|o| String::from_utf8(o.stdout).unwrap().trim().into());
        known.or_else(found).unwrap_or_else(|| "/usr/bin/git".into())
    })
}

pub fn hang() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

impl Host for Real {
    fn read(&self, file: &Path) -> Option<String> {
        fs::read_to_string(file).ok()
    }
    fn list(&self, dir: &Path) -> Vec<String> {
        let mut all: Vec<String> =
            fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }
    fn there(&self, place: &Path) -> bool {
        fs::symlink_metadata(place).is_ok()
    }
    fn is_dir(&self, place: &Path) -> bool {
        place.is_dir()
    }
    fn is_link(&self, place: &Path) -> bool {
        place.is_symlink()
    }
    fn real(&self, place: &Path) -> Option<PathBuf> {
        fs::canonicalize(place).ok()
    }
    fn make_dirs(&self, dir: &Path) {
        fs::create_dir_all(dir).unwrap();
    }
    fn write(&self, file: &Path, text: &str) {
        fs::write(file, text).unwrap();
    }
    fn remove(&self, place: &Path) {
        let _ = fs::remove_file(place).or_else(|_| fs::remove_dir_all(place));
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), String> {
        fs::rename(from, to).map_err(|e| e.to_string())
    }
    fn link(&self, to: &Path, at: &Path) -> Result<(), String> {
        std::os::unix::fs::symlink(to, at).map_err(|e| e.to_string())
    }
    fn out(&self, line: &str) {
        println!("{line}");
    }
    fn err(&self, line: &str) {
        eprintln!("{line}");
    }
    fn var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn step(&self, rules: &Rules, n: u32) {
        let at = |action: &str| rules.number(action) == Some(n.into());
        unsafe {
            if at("parent-at") || at("both-at") {
                libc::kill(libc::getppid(), libc::SIGKILL);
            }
            if at("die-at") || at("both-at") {
                libc::kill(libc::getpid(), libc::SIGKILL);
            }
        }
        if at("hang-at") {
            hang();
        }
        if let Some(ms) = rules.number("each") {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }

    #[expect(clippy::zombie_processes, reason = "it has to outlive this program")]
    fn helper(&self, dir: &Path) {
        Command::new(std::env::current_exe().unwrap()).arg("help-in").arg(dir).spawn().unwrap();
    }

    fn git(&self, dir: &Path, args: &[&str]) -> (bool, String) {
        let who = ["AUTHOR", "COMMITTER"].map(|w| [(format!("GIT_{w}_NAME"), "t"), (format!("GIT_{w}_EMAIL"), "t@example.com")]);
        let mut git = Command::new(git_program());
        git.arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").envs(who.into_iter().flatten());
        let done = git.output().unwrap();
        (done.status.success(), String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned())
    }

    fn give_up(&self, why: &str) -> ! {
        eprintln!("{why}");
        std::process::exit(1)
    }
}
