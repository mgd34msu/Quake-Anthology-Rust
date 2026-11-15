// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared call bodies yield lazy waits only when an asynchronous
//! owner is reached. Port of `bots/behavior/library/call-steps.ts`.
//!
//! The port is synchronous: a body either completes or hands
//! back a `Wait` continuation, which `finish_calls` refuses to
//! drive (the source contract) and `run_calls` drives eagerly.

pub enum Step<T> {
    Done(T),
    Wait(Box<dyn FnOnce() -> Step<T>>),
}

/// A call body awaiting its first step.
pub struct CallSteps<T>(Box<dyn FnOnce() -> Step<T>>);

impl<T> CallSteps<T> {
    pub fn new<F>(body: F) -> CallSteps<T>
    where
        F: FnOnce() -> Step<T> + 'static,
    {
        CallSteps(Box::new(body))
    }

    /// An already-completed body.
    pub fn done(value: T) -> CallSteps<T>
    where
        T: 'static,
    {
        CallSteps::new(move || Step::Done(value))
    }
}

/// Direct game imports must finish without starting asynchronous work.
pub fn finish_calls<T>(steps: CallSteps<T>) -> T {
    match (steps.0)() {
        Step::Done(value) => value,
        Step::Wait(_) => panic!("Cannot synchronously finish an asynchronous call"),
    }
}

/// After the first wait, resume each call in order. The runtime is
/// synchronous, so waits are driven immediately.
pub fn run_calls<T>(mut steps: CallSteps<T>) -> T {
    let mut step = (steps.0)();
    loop {
        match step {
            Step::Done(value) => return value,
            Step::Wait(next) => step = next(),
        }
    }
}

/// Carry an awaited result back into the same body without starting it eagerly.
pub fn wait_for_call<T, F>(call: F) -> CallSteps<T>
where
    F: FnOnce() -> T + 'static,
{
    CallSteps::new(move || Step::Wait(Box::new(move || Step::Done(call()))))
}
