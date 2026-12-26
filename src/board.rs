//! The list every skill is on from the moment it is found, as not tried, until something proves otherwise.
use crate::answer::{Paint, bar};
use crate::ask::plain;
use crate::why::{STOPPED, Why};
use std::io::Write;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    NotTried,
    Unchanged,
    Updated {
        from: String,
        to: String,
    },
    /// Left alone on purpose, and why.
    Skipped(String),
    Failed(Why),
}

pub const EDITED: &str = "You edited it, so your version stays.";
pub const NOT_REACHED: &str = "It was not reached, because the program ran into a fault of its own.";

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub agent: String,
    pub kind: &'static str,
    pub version: String,
    pub state: State,
    /// What was run and what it said, for `show`.
    pub log: String,
    pub diff: String,
    /// What the next run needs to know, such as what the skill looked like when it was last whole.
    pub memo: String,
}

impl Item {
    pub fn new(kind: &'static str, agent: &str, name: impl Into<String>, version: impl Into<String>) -> Item {
        // Names come from other people, and must not steer the terminal.
        Item {
            name: plain(&name.into()),
            agent: agent.into(),
            kind,
            version: plain(&version.into()),
            state: State::NotTried,
            log: String::new(),
            diff: String::new(),
            memo: String::new(),
        }
    }
}

pub struct Board {
    items: Mutex<Vec<Item>>,
    /// Shows how far it is, in a terminal only.
    live: Option<Paint>,
}

impl Board {
    pub fn new(live: Option<Paint>) -> Board {
        Board { items: Mutex::new(Vec::new()), live }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Item>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn add(&self, item: Item) -> usize {
        let mut all = self.lock();
        all.push(item);
        self.draw(&all);
        all.len() - 1
    }

    pub fn get(&self, id: usize) -> Item {
        self.lock()[id].clone()
    }

    pub fn change(&self, id: usize, change: impl FnOnce(&mut Item)) {
        let mut all = self.lock();
        change(&mut all[id]);
        self.draw(&all);
    }

    pub fn set(&self, id: usize, state: State) {
        self.change(id, |i| {
            if let State::Updated { to, .. } = &state {
                i.version.clone_from(to);
            }
            i.state = state;
        });
    }

    fn draw(&self, all: &[Item]) {
        if let Some(p) = self.live {
            let n = all.iter().filter(|i| i.state != State::NotTried).count();
            let mut out = std::io::stderr().lock();
            let _ = write!(out, "\r\x1b[K{} {n} of {}", bar(p, n, all.len(), 24), all.len());
            let _ = out.flush();
        }
    }

    /// The finished list. A skill nobody reached is a failure, never fine.
    pub fn finish(self, stopped: bool) -> Vec<Item> {
        if self.live.is_some() {
            let _ = write!(std::io::stderr(), "\r\x1b[K");
        }
        let mut all = self.items.into_inner().unwrap_or_else(PoisonError::into_inner);
        for i in &mut all {
            match &i.state {
                State::NotTried if !stopped => i.state = State::Failed(Why::later(NOT_REACHED)),
                State::Failed(why) if stopped && why.text == STOPPED => i.state = State::NotTried,
                _ => {}
            }
        }
        all
    }
}
