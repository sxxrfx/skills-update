//! A whole computer made of plain data: a disk, a clock, processes, and tools that play the real ones. The program runs
//! on it as it is. Every change of the disk is a moment, and each moment can be started again as if the program had been
//! killed there.
use super::disk::{Disk, Node, Op, What};
use super::git::git;
use super::stand_ins::{self, Host, Rules};
use crate::sys::{Call, End, Ended, Found, System};
use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, ErrorKind};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub const DIR: &str = "/w";
/// Noon on the first day of 2026 in Greenwich, which is that day everywhere people live but on a few islands.
const START: i64 = 1_767_268_800;

/// Numbers that look like chance and are the same every time.
#[derive(Clone, Copy, Debug)]
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((x ^ (x >> 31)) % most as u64).unwrap()
    }
}

/// One change, with the disk before it and who made it: a tool by its number, or the program itself.
#[derive(Clone)]
pub struct Step {
    pub before: Disk,
    pub op: Op,
    pub who: Option<i32>,
}

/// One tool that ran, and between which steps.
#[derive(Clone, Debug)]
pub struct Ran {
    pub pid: i32,
    began: u64,
    pub from: usize,
    pub to: usize,
    /// How many of its first steps write down its number. Until then it still holds the lock of its run.
    pub notes: usize,
    pub line: String,
}

/// Everything one run did to the disk.
#[derive(Clone)]
pub struct Film {
    pub steps: Arc<Vec<Step>>,
    pub ran: Vec<Ran>,
    pub end: Disk,
    /// The step at which the run had the lock.
    pub locked: usize,
    state: Computer,
}

struct Proc {
    began: u64,
    /// What it still wants to do.
    rest: VecDeque<Op>,
    /// How many of these it does before it lets go of the lock.
    holds: usize,
}

/// Another run that goes on while this one is looked at, or that is killed on the way.
struct Other {
    film: Film,
    at: usize,
    until: usize,
}

/// Lanes that take turns, one change at a time.
struct Turns {
    alive: Vec<bool>,
    now: usize,
}

struct Inner {
    disk: Disk,
    clock: Duration,
    vars: BTreeMap<String, String>,
    me: i32,
    next: i32,
    procs: BTreeMap<i32, Proc>,
    locks: BTreeMap<PathBuf, i32>,
    other: Option<Other>,
    out: String,
    err: String,
    stop: bool,
    width: Option<usize>,
    watched: bool,
    calls: Vec<String>,
    film: Option<(Vec<Step>, Vec<Ran>, usize)>,
    /// The number of a change of its own at which the program breaks.
    fault: Option<usize>,
    /// The same for a disk that says no.
    refuse: Option<usize>,
    /// Someone else writes this file at that change.
    meddle: Option<(usize, Op)>,
    dice: Dice,
    /// One in how many calls gives the others a turn.
    slow: usize,
    turns: Option<Turns>,
    mixed: bool,
}

#[derive(Clone)]
pub struct Computer(Arc<(Mutex<Inner>, Condvar)>);

/// How a tool can end other than by itself.
#[derive(Clone, Copy)]
enum Stop {
    Died,
    Hung,
    /// The person pressed Ctrl-C meanwhile.
    Pressed,
    /// It found something it did not expect.
    Broke,
}

thread_local! {
    static LANE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

struct Held(Computer, PathBuf);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.inner().locks.remove(&self.1);
    }
}

pub struct Said {
    /// Nothing when the program broke.
    pub code: Option<u8>,
    pub out: String,
    pub err: String,
}

impl Inner {
    fn apply(&mut self, who: Option<i32>, op: Op) -> io::Result<()> {
        if let Some(other) = &self.other {
            let was = self.disk.clone();
            self.disk.apply(&op)?;
            assert!(
                matches!(op, Op::Dirs(_)) && self.disk.same_as(&was),
                "it changes the disk while another run is busy: {op:?} at {}",
                other.at
            );
            return Ok(());
        }
        let Some(film) = &mut self.film else { return self.disk.apply(&op) };
        let before = self.disk.clone();
        self.disk.apply(&op)?;
        film.0.push(Step { before, op, who });
        Ok(())
    }

    /// Whoever else is alive does a little of what they still want to do.
    fn others(&mut self, always: bool) {
        if self.procs.is_empty() && self.other.is_none() {
            return;
        }
        if !always && self.dice.roll(self.slow) != 0 {
            return;
        }
        if let Some(mut o) = self.other.take() {
            if o.at < o.until {
                o.at += 1;
                self.disk = o.film.steps.get(o.at).map_or(&o.film.end, |s| &s.before).clone();
                self.other = Some(o);
            } else {
                // It has ended or was killed here. Half of the time the tool it was waiting for lives on.
                self.locks.clear();
                self.procs.clear();
                if o.at % 2 == 0 {
                    o.film.leave_alone(self, o.at);
                }
            }
            return;
        }
        for (pid, p) in &mut self.procs {
            if let Some(op) = p.rest.pop_front() {
                let _ = self.disk.apply(&op);
                p.holds = p.holds.saturating_sub(1);
            }
            if p.holds == 0 {
                self.locks.retain(|_, who| who != pid);
            }
        }
    }
}

impl Computer {
    pub fn new() -> Computer {
        let vars = [("HOME", "/w/home"), ("PATH", "/usr/bin:/bin"), ("SKILLS_UPDATE_PATH", "/w/bin")];
        let c = Computer::with(Inner {
            disk: Disk::new(START),
            clock: Duration::from_secs(START.unsigned_abs()),
            vars: vars.map(|(k, v)| (k.to_string(), v.to_string())).into(),
            me: 100,
            next: 100,
            procs: BTreeMap::new(),
            locks: BTreeMap::new(),
            other: None,
            out: String::new(),
            err: String::new(),
            stop: false,
            width: None,
            watched: false,
            calls: vec![],
            film: None,
            fault: None,
            refuse: None,
            meddle: None,
            dice: Dice(1),
            slow: 1,
            turns: None,
            mixed: false,
        });
        let program = c.hand();
        program.make_dirs(Path::new(DIR));
        program.write(&Path::new(DIR).join("program"), "");
        c.inner().disk.node_mut(&Path::new(DIR).join("program")).mode = 0o755;
        c
    }

    fn with(inner: Inner) -> Computer {
        Computer(Arc::new((Mutex::new(inner), Condvar::new())))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same computer once more, with nothing running on it.
    pub fn again(&self) -> Computer {
        let i = self.inner();
        Computer::with(Inner {
            disk: i.disk.clone(),
            vars: i.vars.clone(),
            procs: BTreeMap::new(),
            locks: BTreeMap::new(),
            other: None,
            out: String::new(),
            err: String::new(),
            calls: vec![],
            film: None,
            meddle: None,
            turns: None,
            ..*i
        })
    }

    /// Someone who changes the disk without being watched: a person, an author, a server.
    pub fn hand(&self) -> Hand {
        Hand { c: self.clone(), tool: None }
    }

    pub fn disk(&self) -> Disk {
        self.inner().disk.clone()
    }
    pub fn change(&self, change: impl FnOnce(&mut Disk)) {
        change(&mut self.inner().disk);
    }
    pub fn set(&self, key: &str, value: Option<&str>) {
        let mut i = self.inner();
        match value {
            Some(v) => drop(i.vars.insert(key.into(), v.into())),
            None => drop(i.vars.remove(key)),
        }
    }
    pub fn wait_days(&self, days: u32) {
        let mut i = self.inner();
        i.clock += Duration::from_secs(86_400) * days;
        i.disk.now += 86_400 * i64::from(days);
    }
    pub fn screen(&self, width: Option<usize>) {
        let mut i = self.inner();
        (i.width, i.watched) = (width, width.is_some());
    }
    pub fn calls(&self) -> Vec<String> {
        self.inner().calls.clone()
    }
    pub fn forget_calls(&self) {
        self.inner().calls.clear();
    }
    pub fn break_at(&self, change: Option<usize>) {
        self.inner().fault = change;
    }
    pub fn refuse_at(&self, change: Option<usize>) {
        self.inner().refuse = change;
    }
    pub fn meddle(&self, change: usize, file: &Path, text: &str) {
        self.inner().meddle = Some((change, Op::Put(file.into(), text.into(), None)));
    }
    /// Lets the lanes take turns in an order that the number decides.
    pub fn mix(&self, seed: u64) {
        let mut i = self.inner();
        (i.mixed, i.dice) = (true, Dice(seed));
    }
    pub fn alive(&self) -> Vec<i32> {
        self.inner().procs.keys().copied().collect()
    }
    pub fn add_process(&self, pid: i32) {
        self.inner().procs.insert(pid, Proc { began: 7, rest: VecDeque::new(), holds: 0 });
    }

    /// Whoever is still alive does all they wanted to do.
    pub fn settle(&self) {
        let mut i = self.inner();
        while i.other.is_some() || i.procs.values().any(|p| !p.rest.is_empty()) {
            i.others(true);
        }
    }

    pub fn run(&self, args: &[&str]) -> Said {
        {
            let mut i = self.inner();
            i.next += 1;
            (i.me, i.stop) = (i.next, false);
            i.clock += Duration::from_secs(1);
            (i.disk.now, i.out, i.err) = (i.clock.as_secs().cast_signed(), String::new(), String::new());
        }
        let args = args.iter().map(ToString::to_string).collect();
        let code = catch_unwind(AssertUnwindSafe(|| crate::app::start(self, args)));
        let mut i = self.inner();
        let said = Said { code: code.as_ref().ok().copied(), out: std::mem::take(&mut i.out), err: std::mem::take(&mut i.err) };
        let planned = i.fault.is_some();
        drop(i);
        if let Err(fault) = code
            && !planned
        {
            resume_unwind(fault);
        }
        assert!(!said.out.ends_with("\n\n"), "it ends with an empty line:\n{}", said.out);
        said
    }

    /// Runs the program and keeps every moment of it.
    pub fn film(&self, args: &[&str]) -> (Said, Film) {
        let state = self.again();
        self.inner().film = Some((vec![], vec![], 0));
        let said = self.run(args);
        let mut i = self.inner();
        let (steps, ran, locked) = i.film.take().unwrap();
        let end = i.disk.clone();
        drop(i);
        (said, Film { steps: Arc::new(steps), ran, end, locked, state })
    }

    fn act(&self, tool: Option<&Tool>, op: Op) -> io::Result<()> {
        self.turn();
        let mut i = self.inner();
        if let Some((n, own)) = &mut i.meddle {
            *n -= 1;
            if *n == 0 {
                let own = own.clone();
                i.meddle = None;
                i.disk.apply(&own).unwrap();
            }
        }
        let due = |n: &mut Option<usize>| {
            *n = n.map(|n| n.wrapping_sub(1));
            *n == Some(0)
        };
        if tool.is_none() && due(&mut i.fault) {
            drop(i);
            panic!("a fault that was planned");
        }
        if tool.is_none() && due(&mut i.refuse) {
            return Err(ErrorKind::StorageFull.into());
        }
        i.apply(tool.map(|t| t.pid), op)
    }

    /// Lets another lane go on when the dice say so.
    fn turn(&self) {
        let Some(lane) = LANE.get() else { return };
        let mut i = self.inner();
        let Some(t) = &i.turns else { return };
        let alive: Vec<usize> = (0..t.alive.len()).filter(|l| t.alive[*l]).collect();
        let next = alive[i.dice.roll(alive.len())];
        self.give(&mut i, next);
        self.wait_for(i, lane);
    }

    fn give(&self, i: &mut Inner, next: usize) {
        let t = i.turns.as_mut().unwrap();
        if t.now != next {
            t.now = next;
            self.0.1.notify_all();
        }
    }

    fn wait_for(&self, mut i: MutexGuard<Inner>, lane: usize) {
        while i.turns.as_ref().unwrap().now != lane {
            i = self.0.1.wait(i).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn remove_all(&self, place: &Path) -> io::Result<()> {
        let node = self.disk().node(place, false)?.clone();
        if let What::Folder(kids) = &node.what {
            if node.mode & 0o400 == 0 {
                return Err(ErrorKind::PermissionDenied.into());
            }
            for name in kids.keys() {
                self.remove_all(&place.join(&**name))?;
            }
        }
        self.act(None, Op::Drop(place.into()))
    }

    fn free(&self, place: &Path, node: &Node) -> io::Result<()> {
        self.act(None, Op::Free(place.into()))?;
        if let What::Folder(kids) = &node.what {
            kids.iter().try_for_each(|(name, kid)| self.free(&place.join(&**name), kid))?;
        }
        Ok(())
    }

    fn piece(&self, node: &Node, to: &Path) -> io::Result<()> {
        self.act(None, Op::Piece(to.into(), node.bare()))?;
        if let What::Folder(kids) = &node.what {
            kids.iter().try_for_each(|(name, kid)| self.piece(kid, &to.join(&**name)))?;
        }
        Ok(())
    }
}

fn readable(node: &Node) -> bool {
    match &node.what {
        What::Folder(kids) => node.mode & 0o500 == 0o500 && kids.values().all(readable),
        What::File(_) => node.mode & 0o400 != 0,
        What::Link(_) => true,
    }
}

impl Film {
    /// The computer as it was before step `n`, right after the run was killed there. With `alone`, the tools it was
    /// waiting for live on, and do the rest of their work while others look.
    pub fn killed_at(&self, n: usize, alone: bool, seed: u64) -> Computer {
        let c = self.state.again();
        let mut i = c.inner();
        i.disk = self.steps.get(n).map_or(&self.end, |s| &s.before).clone();
        i.next += 1000;
        let mut dice = Dice(seed);
        i.slow = [1, 3, 9, 27][dice.roll(4)];
        (i.dice, i.mixed) = (dice, false);
        if alone {
            self.leave_alone(&mut i, n);
        }
        drop(i);
        c
    }

    /// The tools that were running at step `n`, without the run that started them.
    fn leave_alone(&self, i: &mut Inner, n: usize) {
        for r in self.ran.iter().filter(|r| r.from <= n && n < r.to) {
            let rest: VecDeque<Op> = self.steps[n..r.to].iter().filter(|s| s.who == Some(r.pid)).map(|s| s.op.clone()).collect();
            let done = self.steps[r.from..n].iter().filter(|s| s.who == Some(r.pid)).count();
            let holds = r.notes.saturating_sub(done);
            if holds > 0 {
                i.locks.insert(lock_file(), r.pid);
            }
            i.procs.insert(r.pid, Proc { began: r.began, rest, holds });
        }
    }

    /// Whether a tool was running at this moment.
    pub fn busy_at(&self, n: usize) -> bool {
        self.ran.iter().any(|r| r.from <= n && n < r.to)
    }

    /// The computer at step `n` with this run going on, until it ends or is killed at step `until`.
    pub fn going_on_at(&self, n: usize, until: usize, seed: u64) -> Computer {
        assert!(self.locked <= n && n <= until && until <= self.steps.len());
        let c = self.killed_at(n, false, seed);
        let mut i = c.inner();
        let me = i.me + 1;
        i.procs.insert(me, Proc { began: began(me), rest: VecDeque::new(), holds: usize::MAX });
        i.locks.insert(lock_file(), me);
        i.other = Some(Other { film: self.clone(), at: n, until });
        drop(i);
        c
    }

    /// What happened at a step, in words.
    pub fn about(&self, n: usize) -> String {
        let Some(s) = self.steps.get(n) else { return "the end".into() };
        let who = s.who.and_then(|pid| self.ran.iter().find(|r| r.pid == pid)).map_or("the program", |r| &r.line);
        let op: String = format!("{:?}", s.op).chars().take(160).collect();
        format!("step {n} of {}, before {who} does {op}", self.steps.len())
    }
}

fn lock_file() -> PathBuf {
    Path::new(DIR).join("home/.local/state/skills-update/lock")
}

fn began(pid: i32) -> u64 {
    1_000_000 + u64::from(pid.unsigned_abs())
}

impl System for Computer {
    fn look(&self, place: &Path) -> io::Result<Found> {
        let mut i = self.inner();
        i.others(false);
        i.disk.found(place, false)
    }
    fn follow(&self, place: &Path) -> io::Result<Found> {
        self.inner().disk.found(place, true)
    }
    fn read(&self, file: &Path) -> io::Result<Vec<u8>> {
        let mut i = self.inner();
        i.others(false);
        i.disk.read(file).map(|t| t.as_bytes().to_vec())
    }
    fn list(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        let mut i = self.inner();
        i.others(false);
        Ok(i.disk.list(dir)?.iter().map(|n| dir.join(&**n)).collect())
    }
    fn real(&self, place: &Path) -> io::Result<PathBuf> {
        self.inner().disk.real(place)
    }
    fn leads_to(&self, link: &Path) -> io::Result<PathBuf> {
        match &self.inner().disk.node(link, false)?.what {
            What::Link(to) => Ok(PathBuf::from(&**to)),
            _ => Err(ErrorKind::InvalidInput.into()),
        }
    }
    fn may_change(&self, dir: &Path) -> bool {
        self.inner().disk.node(dir, true).is_ok_and(|n| n.mode & 0o300 == 0o300 && !n.locked)
    }

    fn make_dirs(&self, dir: &Path) -> io::Result<()> {
        self.act(None, Op::Dirs(dir.into()))
    }
    fn write(&self, file: &Path, text: &str, mode: Option<u32>) -> io::Result<()> {
        self.act(None, Op::Put(file.into(), "".into(), None))?;
        self.act(None, Op::Put(file.into(), text.into(), mode))
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.act(None, Op::Move(from.into(), to.into()))
    }
    fn swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        self.act(None, Op::Swap(a.into(), b.into()))
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.remove(to)?;
        let node = self.disk().node(from, false)?.clone();
        if !readable(&node) || !self.may_change(to.parent().unwrap()) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        self.piece(&node, to)
    }
    fn remove(&self, place: &Path) -> io::Result<()> {
        let denied = |e: io::Error| {
            if e.kind() != ErrorKind::PermissionDenied {
                return Err(e);
            }
            let node = self.disk().node(place, false)?.clone();
            self.free(place, &node)?;
            self.remove_all(place)
        };
        self.remove_all(place).or_else(denied).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) })
    }

    fn lock(&self, file: &Path) -> io::Result<Option<Box<dyn Any + Send>>> {
        if self.disk().node(file, true).is_err() {
            self.act(None, Op::Put(file.into(), "".into(), None))?;
        }
        let mut i = self.inner();
        i.others(false);
        if i.locks.contains_key(file) {
            return Ok(None);
        }
        let me = i.me;
        i.locks.insert(file.into(), me);
        if let Some((steps, _, locked)) = &mut i.film {
            *locked = steps.len();
        }
        Ok(Some(Box::new(Held(self.clone(), file.into()))))
    }

    fn me(&self) -> i32 {
        self.inner().me
    }
    fn began(&self, pid: i32) -> Option<u64> {
        let mut i = self.inner();
        i.others(false);
        if pid == i.me { Some(began(pid)) } else { i.procs.get(&pid).map(|p| p.began) }
    }
    fn group_lives(&self, group: i32) -> bool {
        let mut i = self.inner();
        i.others(false);
        i.procs.contains_key(&group)
    }
    fn end_group(&self, group: i32) -> bool {
        let mut i = self.inner();
        // It gets a moment to end by itself, and may use it to go on.
        i.others(false);
        if i.vars.contains_key("NOTHING_ENDS") {
            return false;
        }
        i.procs.remove(&group);
        i.locks.retain(|_, who| *who != group);
        true
    }

    fn run(&self, call: &Call) -> io::Result<Ended> {
        for note in call.notes {
            self.act(None, Op::Put(note.clone(), "".into(), None))?;
        }
        self.turn();
        let name = call.program.file_name().unwrap().to_str().unwrap().to_string();
        let line = format!("{name} {}", call.args.join(" "));
        let rules = Rules::of(&self.hand(), &Path::new(DIR).join("world"), &line);
        let pid = {
            let mut i = self.inner();
            i.next += 1;
            let pid = i.next;
            i.calls.push(line.clone());
            i.clock += Duration::from_millis(1 + rules.number("slow").unwrap_or(0));
            if let Some((steps, ran, _)) = &mut i.film {
                ran.push(Ran { pid, began: began(pid), from: steps.len(), to: usize::MAX, notes: call.notes.len(), line });
            }
            pid
        };
        let tool = Tool {
            pid,
            settings: call.settings.to_vec(),
            rules,
            steps: std::cell::Cell::new(0),
            noted: std::cell::Cell::new(false),
            out: std::cell::RefCell::default(),
            err: std::cell::RefCell::default(),
        };
        let hand = Hand { c: self.clone(), tool: Some(tool) };
        let end = catch_unwind(AssertUnwindSafe(|| hand.play(call, &name)));
        let tool = hand.tool.unwrap();
        let mut i = self.inner();
        if let Some((steps, ran, _)) = &mut i.film {
            ran.iter_mut().find(|r| r.pid == pid).unwrap().to = steps.len();
        }
        let end = match end.map_err(|p| p.downcast::<Stop>()) {
            Ok(code) => End::Exit(code),
            Err(Ok(stop)) => match *stop {
                Stop::Died => End::Killed,
                Stop::Broke => End::Exit(101),
                Stop::Hung => {
                    i.clock += call.limit;
                    End::TooLong
                }
                Stop::Pressed => {
                    i.stop = true;
                    End::Stopped
                }
            },
            Err(Err(fault)) => {
                drop(i);
                resume_unwind(fault)
            }
        };
        if tool.rules.has("unstoppable") {
            return Err(io::Error::other("it left something running that does not stop"));
        }
        Ok(Ended { end, out: tool.out.into_inner(), err: tool.err.into_inner() })
    }

    fn diff(&self, old: &Path, new: &Path) -> String {
        let h = self.hand();
        let mut all = [stand_ins::files(&h, old), stand_ins::files(&h, new)].concat();
        all.sort();
        all.dedup();
        let mut text = String::new();
        for f in all {
            let (a, b) = (h.read(&old.join(&f)).unwrap_or_default(), h.read(&new.join(&f)).unwrap_or_default());
            if a != b {
                text += &format!("--- {}\t1\n+++ {}\t2\n", old.join(&f).display(), new.join(&f).display());
                text += &a.lines().filter(|l| !b.lines().any(|m| m == *l)).map(|l| format!("-{l}\n")).collect::<String>();
                text += &b.lines().filter(|l| !a.lines().any(|m| m == *l)).map(|l| format!("+{l}\n")).collect::<String>();
            }
        }
        text
    }

    fn var(&self, key: &str) -> Option<String> {
        self.inner().vars.get(key).cloned()
    }
    fn user(&self) -> u32 {
        501
    }
    fn this_program(&self) -> io::Result<PathBuf> {
        Ok(Path::new(DIR).join("program"))
    }
    fn now(&self) -> i64 {
        self.inner().clock.as_secs().cast_signed()
    }
    fn sleep(&self, time: Duration) {
        let mut i = self.inner();
        i.clock += time;
        assert!(i.clock.as_secs() < START.unsigned_abs() + 400 * 86_400, "it waits for ever");
        i.others(true);
    }
    fn listen_for_stop(&self) {}
    fn stopping(&self) -> bool {
        self.inner().stop
    }

    fn width(&self) -> Option<usize> {
        self.inner().width
    }
    fn watched(&self) -> bool {
        self.inner().watched
    }
    fn say(&self, text: &str) {
        self.inner().out += text;
    }
    fn warn(&self, text: &str) {
        self.inner().err += text;
    }

    /// One after the other, or taking turns at every change when that was asked for. Work inside of work stays in order.
    fn beside(&self, work: Vec<Box<dyn FnOnce() + Send + '_>>) {
        if LANE.get().is_some() || !self.inner().mixed || work.len() < 2 {
            return work.into_iter().for_each(|w| w());
        }
        self.inner().turns = Some(Turns { alive: vec![true; work.len()], now: 0 });
        std::thread::scope(|s| {
            for (lane, w) in work.into_iter().enumerate() {
                s.spawn(move || {
                    LANE.set(Some(lane));
                    self.wait_for(self.inner(), lane);
                    let end = catch_unwind(AssertUnwindSafe(w));
                    let mut i = self.inner();
                    let t = i.turns.as_mut().unwrap();
                    t.alive[lane] = false;
                    if let Some(next) = t.alive.iter().position(|a| *a) {
                        self.give(&mut i, next);
                    }
                    drop(i);
                    if let Err(fault) = end {
                        resume_unwind(fault);
                    }
                });
            }
        });
        self.inner().turns = None;
    }
}

struct Tool {
    pid: i32,
    settings: Vec<(String, String)>,
    rules: Rules,
    /// How many changes it has made, not counting its number.
    steps: std::cell::Cell<u64>,
    noted: std::cell::Cell<bool>,
    out: std::cell::RefCell<String>,
    err: std::cell::RefCell<String>,
}

/// What a tool, or someone else, does to the computer.
pub struct Hand {
    c: Computer,
    tool: Option<Tool>,
}

impl Hand {
    fn play(&self, call: &Call, name: &str) -> i32 {
        let tool = self.tool.as_ref().unwrap();
        for note in call.notes {
            self.act(Op::Put(note.clone(), format!("{} {}", tool.pid, began(tool.pid)).into(), None)).unwrap();
        }
        tool.noted.set(true);
        if tool.rules.has("hang") {
            resume_unwind(Box::new(Stop::Hung));
        }
        if name != "git" {
            let dir = Path::new(DIR);
            return stand_ins::play(self, &dir.join("world"), &dir.join("home"), &tool.rules, name, call.args);
        }
        if let Some(text) = tool.rules.get("fail") {
            self.err(text);
            return 128;
        }
        let ["-C", dir, args @ ..] = call.args else { panic!("git without -C") };
        match git(self, Path::new(dir), args) {
            Ok(text) => {
                tool.out.borrow_mut().push_str(&text);
                0
            }
            Err((code, text)) => {
                self.err(&text);
                code
            }
        }
    }

    /// A change that a real tool would end over when it goes wrong.
    fn must(&self, op: Op) {
        let what = format!("{op:?}");
        if let Err(e) = self.act(op) {
            assert!(self.tool.is_some(), "{what}: {e}");
            self.give_up(&format!("{e}: {}", what.chars().take(120).collect::<String>()));
        }
    }

    fn act(&self, op: Op) -> io::Result<()> {
        if let Some(t) = self.tool.as_ref().filter(|t| t.noted.get()) {
            t.steps.set(t.steps.get() + 1);
            for (rule, stop) in [("die-at", Stop::Died), ("hang-at", Stop::Hung), ("stop-at", Stop::Pressed)] {
                if t.rules.number(rule) == Some(t.steps.get()) {
                    resume_unwind(Box::new(stop));
                }
            }
        }
        if let Some(t) = &self.tool { self.c.act(Some(t), op) } else { self.c.inner().disk.apply(&op) }
    }
}

impl Host for Hand {
    fn read(&self, file: &Path) -> Option<String> {
        self.c.inner().disk.read(file).ok().map(|t| t.to_string())
    }
    fn list(&self, dir: &Path) -> Vec<String> {
        self.c.inner().disk.list(dir).unwrap_or_default().iter().map(ToString::to_string).collect()
    }
    fn there(&self, place: &Path) -> bool {
        self.c.inner().disk.node(place, false).is_ok()
    }
    fn is_dir(&self, place: &Path) -> bool {
        self.c.inner().disk.found(place, true).is_ok_and(|f| f.is_dir())
    }
    fn is_link(&self, place: &Path) -> bool {
        self.c.inner().disk.node(place, false).is_ok_and(|n| matches!(n.what, What::Link(_)))
    }
    fn real(&self, place: &Path) -> Option<PathBuf> {
        self.c.inner().disk.real(place).ok()
    }
    fn make_dirs(&self, dir: &Path) {
        if !self.is_dir(dir) {
            self.must(Op::Dirs(dir.into()));
        }
    }
    fn write(&self, file: &Path, text: &str) {
        self.must(Op::Put(file.into(), "".into(), None));
        if !text.is_empty() {
            self.must(Op::Put(file.into(), text.into(), None));
        }
    }
    /// It ignores what it cannot remove, as the tools do.
    fn remove(&self, place: &Path) {
        if self.is_dir(place) && !self.is_link(place) {
            self.list(place).iter().for_each(|n| self.remove(&place.join(n)));
        }
        let _ = self.act(Op::Drop(place.into()));
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), String> {
        self.act(Op::Move(from.into(), to.into())).map_err(|e| e.to_string())
    }
    fn link(&self, to: &Path, at: &Path) -> Result<(), String> {
        self.act(Op::Link(to.to_str().unwrap().into(), at.into())).map_err(|e| e.to_string())
    }
    fn out(&self, line: &str) {
        if let Some(t) = &self.tool {
            t.out.borrow_mut().push_str(&format!("{line}\n"));
        }
    }
    fn err(&self, line: &str) {
        if let Some(t) = &self.tool {
            t.err.borrow_mut().push_str(&format!("{line}\n"));
        }
    }
    fn var(&self, key: &str) -> Option<String> {
        let own = self.tool.iter().flat_map(|t| &t.settings).find(|(k, _)| k == key).map(|(_, v)| v.clone());
        own.or_else(|| self.c.inner().vars.get(key).cloned())
    }
    fn step(&self, _: &Rules, _: u32) {}
    fn helper(&self, _: &Path) {}
    fn git(&self, dir: &Path, args: &[&str]) -> (bool, String) {
        git(self, dir, args).map_or_else(|(_, text)| (false, text), |text| (true, text))
    }
    fn give_up(&self, why: &str) -> ! {
        self.err(why);
        resume_unwind(Box::new(Stop::Broke))
    }
}
