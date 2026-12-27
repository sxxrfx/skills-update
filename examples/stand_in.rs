//! Plays a tool as a real program on the real disk, by the name it is started under. `STAND_IN` names the folder with
//! what the servers have and what goes wrong. Started under its own name it makes and judges homes:
//!
//!   stand_in make DIR SCENE            SCENE is empty, all or usual
//!   stand_in add DIR KIND NAME FROM TO
//!   stand_in rule DIR TEXT
//!   stand_in check DIR
#[path = "../tests/stand_ins/mod.rs"]
mod stand_ins;

use stand_ins::real::{Real, git_program, hang};
use stand_ins::{Rules, TOOLS};
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::time::Duration;

fn append(file: &Path, line: &str) {
    use std::io::Write;
    let mut f = fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
    f.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = Path::new(&args[0]).file_name().unwrap().to_string_lossy().into_owned();
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    if !TOOLS.contains(&name.as_str()) {
        return control(&rest);
    }
    let world = PathBuf::from(std::env::var_os("STAND_IN").expect("STAND_IN"));
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let line = format!("{name} {}", rest.join(" "));
    append(&world.join("calls"), &line);
    let rules = Rules::of(&Real, &world, &line);
    if rules.has("stubborn") {
        unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
    }
    if let Some(ms) = rules.number("slow") {
        std::thread::sleep(Duration::from_millis(ms));
    }
    if rules.has("hang") {
        hang();
    }
    if name == "git" {
        // The real git, unless a rule says otherwise.
        if let Some(text) = rules.get("fail") {
            eprintln!("{text}");
            exit(128);
        }
        panic!("{}", Command::new(git_program()).args(&rest).exec());
    }
    exit(stand_ins::play(&Real, &world, &home, &rules, &name, &rest));
}

fn control(args: &[&str]) {
    let at = |i: usize| args.get(i).copied().unwrap_or_else(|| panic!("see the comment at the top of examples/stand_in.rs"));
    let dir = Path::new(at(1));
    match at(0) {
        "make" => stand_ins::make(&Real, dir, args.get(2).copied().unwrap_or("empty"), &std::env::current_exe().unwrap()),
        "add" => stand_ins::add(&Real, dir, at(2), at(3), at(4), at(5)),
        "rule" => append(&dir.join("world/rules"), at(2)),
        // What a tool leaves behind and what goes on writing.
        "help-in" => loop {
            append(&dir.join("late"), "x");
            std::thread::sleep(Duration::from_millis(10));
        },
        "check" => println!("{:#}", stand_ins::check(&Real, dir)),
        other => panic!("unknown: {other}"),
    }
}
