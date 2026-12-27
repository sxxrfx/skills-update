//! Updates the plugins and skills of every coding agent on this computer, and says on one screen what changed and what
//! failed.
mod answer;
mod app;
mod ask;
mod board;
mod daily;
mod keep;
mod run;
mod state;
mod sys;
mod tools;
mod why;

#[cfg(test)]
#[path = "../tests/core/mod.rs"]
mod tests;

fn main() -> std::process::ExitCode {
    std::panic::set_hook(Box::new(run::note_fault));
    app::start(&sys::mac::Mac::default(), std::env::args().skip(1).collect()).into()
}
