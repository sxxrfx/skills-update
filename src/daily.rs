//! The run that starts by itself every day. On a Mac launchd starts it, and it starts this program itself, so nothing
//! else has to be there.
use crate::ask::{Asker, End};
use crate::state::Store;
use crate::sys;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

const LABEL: &str = "local.skills-update.daily";
/// The job of the version before this one.
const OLDER: &str = "local.skills-update";

fn plist(home: &Path, label: &str) -> PathBuf {
    home.join("Library/LaunchAgents").join(format!("{label}.plist"))
}

pub struct Daily {
    pub at: (u32, u32),
    /// The program it starts.
    pub program: PathBuf,
}

pub fn read(home: &Path) -> Option<Daily> {
    let text = fs::read_to_string(plist(home, LABEL)).ok()?;
    let after = |key: &str, tag: &str| {
        let rest = text.split_once(&format!("<key>{key}</key>"))?.1.split_once(&format!("<{tag}>"))?.1;
        Some(rest.split_once(&format!("</{tag}>"))?.0.to_string())
    };
    let number = |key: &str| after(key, "integer")?.parse().ok();
    let program = after("ProgramArguments", "string")?.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    Some(Daily { at: (number("Hour")?, number("Minute")?), program: program.into() })
}

/// Whole days since everything was last tried, when that is longer than a daily run explains.
pub fn missed(daily: Option<&Daily>, full: i64, now: i64) -> Option<(i64, &'static str)> {
    let daily = daily?;
    let days = (now - full) / 86_400;
    let cause = if daily.program.exists() { "It is switched on, but did not run to its end." } else { "The program it starts was moved." };
    (full > 0 && days >= 2).then_some((days, cause))
}

pub fn time(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.split_once(':')?;
    let ok = |t: &str, most: u32| {
        (1..=2).contains(&t.len()).then(|| t.parse().ok()).flatten().filter(|_| t.bytes().all(|b| b.is_ascii_digit())).filter(|n| *n < most)
    };
    (m.len() == 2).then_some(())?;
    Some((ok(h, 24)?, ok(m, 60)?))
}

/// The older job, when launchd still starts it. Two programs that update the same skills would get in each other's way.
pub fn older(asker: &Asker, home: &Path) -> Option<String> {
    let file = plist(home, OLDER);
    let on = file.exists() && asker.ask("launchctl", &["print", &target(OLDER)], home, &[]).good();
    on.then(|| format!("launchctl bootout {} && rm {}", target(OLDER), quoted(&file)))
}

fn quoted(file: &Path) -> String {
    format!("'{}'", file.display())
}

fn domain() -> String {
    // SAFETY: it only asks who runs this program.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn target(label: &str) -> String {
    format!("{}/{label}", domain())
}

/// Where the program can be found tomorrow. A link stays a link, so that a new version behind it is used at once.
fn this_program() -> io::Result<PathBuf> {
    std::env::current_exe()
}

/// The line for systems without launchd.
pub fn cron_line(at: (u32, u32)) -> io::Result<String> {
    Ok(format!("{} {} * * * {} --daily", at.1, at.0, quoted(&this_program()?)))
}

pub fn has_launchd(asker: &Asker) -> bool {
    asker.find("launchctl").is_some()
}

pub fn on(asker: &Asker, store: &Store, home: &Path, at: (u32, u32)) -> io::Result<()> {
    let file = plist(home, LABEL);
    let safe = |p: &Path| p.display().to_string().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{LABEL}</string>
<key>ProgramArguments</key><array><string>{}</string><string>--daily</string></array>
<key>StartCalendarInterval</key><dict><key>Hour</key><integer>{}</integer><key>Minute</key><integer>{}</integer></dict>
<key>StandardErrorPath</key><string>{}</string>
</dict></plist>
"#,
        safe(&this_program()?),
        at.0,
        at.1,
        safe(&store.dir.join("daily.log")),
    );
    fs::create_dir_all(file.parent().unwrap_or(home))?;
    let old = fs::read_to_string(&file).ok();
    sys::write_whole(&file, &text)?;
    start(asker, home, &file).inspect_err(|_| {
        // What was on before stays on.
        let _ = match old {
            Some(old) => sys::write_whole(&file, &old).and_then(|()| start(asker, home, &file)),
            None => sys::remove(&file),
        };
    })
}

fn start(asker: &Asker, home: &Path, file: &Path) -> io::Result<()> {
    asker.ask("launchctl", &["bootout", &target(LABEL)], home, &[]);
    let mut last = String::new();
    // launchd takes a moment to let go of the old one, and says no until then.
    for _ in 0..25 {
        let answer = asker.ask("launchctl", &["bootstrap", &domain(), &file.to_string_lossy()], home, &[]);
        if answer.good() && asker.ask("launchctl", &["print", &target(LABEL)], home, &[]).good() {
            return Ok(());
        }
        last = match answer.end {
            End::Exit(n) => format!("launchctl ended with {n}. {}", answer.err.trim()),
            end => format!("launchctl: {end:?}"),
        };
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(io::Error::other(last.trim().to_string()))
}

pub fn off(asker: &Asker, home: &Path) -> io::Result<()> {
    if has_launchd(asker) {
        asker.ask("launchctl", &["bootout", &target(LABEL)], home, &[]);
        if asker.ask("launchctl", &["print", &target(LABEL)], home, &[]).good() {
            return Err(io::Error::other("launchd still has it"));
        }
    }
    sys::remove(&plist(home, LABEL))
}

/// Whether new terminals already show the one line.
pub fn nudges(home: &Path) -> bool {
    [".zshrc", ".zprofile", ".bashrc", ".bash_profile", ".config/fish/config.fish"]
        .iter()
        .any(|f| fs::read_to_string(home.join(f)).is_ok_and(|t| t.contains("skills-update nudge")))
}

pub fn to_json(daily: Option<&Daily>, older: Option<&str>) -> Value {
    json!({"on": daily.is_some(), "at": daily.map(|d| crate::answer::clock(d.at)), "program": daily.map(|d| &d.program), "olderJobIsOn": older.is_some()})
}
