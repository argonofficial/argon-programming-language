/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use crate::errors::{ArgonError, ErrorKind};
use crate::vm::{ArrayData, Value};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

pub type Outcome = Result<Value, ArgonError>;

pub type TaskRef = Rc<TaskData>;

pub const MAX_TASKS: usize = 100_000;

enum Kind {
    Root,
    Call(Option<(Value, Vec<Value>)>),
    Timer(Instant),
    All(Vec<TaskRef>),
    Race,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Ready,
    Running,
    Waiting,
    Done,
}

pub struct TaskData {
    pub id: u64,
    label: String,
    kind: RefCell<Kind>,
    state: Cell<State>,
    started: Cell<bool>,
    outcome: RefCell<Option<Outcome>>,
    waiters: RefCell<Vec<TaskRef>>,
    waiting_on: RefCell<Option<TaskRef>>,
    remaining: Cell<usize>,
    cancel: Cell<bool>,
}

impl TaskData {
    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn is_done(&self) -> bool {
        self.state.get() == State::Done
    }

    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome.borrow().clone()
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel.get()
    }

    pub fn is_started(&self) -> bool {
        self.started.get()
    }

    pub fn take_call(&self) -> Option<(Value, Vec<Value>)> {
        self.started.set(true);
        match &mut *self.kind.borrow_mut() {
            Kind::Call(call) => call.take(),
            _ => None,
        }
    }

    pub fn status_name(&self) -> &'static str {
        if self.cancel.get() && self.state.get() != State::Done {
            return "cancelled";
        }
        match (self.state.get(), &*self.outcome.borrow()) {
            (State::Done, Some(Ok(_))) => "done",
            (State::Done, Some(Err(error))) if error.kind == ErrorKind::Cancelled => "cancelled",
            (State::Done, _) => "failed",
            (State::Waiting, _) => "waiting",
            (State::Running, _) => "running",
            (State::Ready, _) if !self.started.get() => "pending",
            (State::Ready, _) => "waiting",
        }
    }

    pub fn take_waiting_on(&self) -> Option<TaskRef> {
        self.waiting_on.borrow_mut().take()
    }

    fn visit_values(&self, visit: &mut dyn FnMut(&Value)) {
        if let Kind::Call(Some((callee, args))) = &*self.kind.borrow() {
            visit(callee);
            args.iter().for_each(|arg| visit(arg));
        }
        if let Some(Ok(value)) = &*self.outcome.borrow() {
            visit(value);
        }
    }
}

struct Scheduler {
    next_id: u64,
    ready: VecDeque<TaskRef>,
    timers: Vec<TaskRef>,
    live: Vec<Weak<TaskData>>,
    unfinished: usize,
    root: Option<TaskRef>,
}

thread_local! {
    static SCHEDULER: RefCell<Scheduler> = const {
        RefCell::new(Scheduler {
            next_id: 0,
            ready: VecDeque::new(),
            timers: Vec::new(),
            live: Vec::new(),
            unfinished: 0,
            root: None,
        })
    };
}

fn with<T>(action: impl FnOnce(&mut Scheduler) -> T) -> T {
    SCHEDULER.with(|scheduler| action(&mut scheduler.borrow_mut()))
}

fn cancelled() -> ArgonError {
    ArgonError::new(ErrorKind::Cancelled, "the task was cancelled")
}

pub fn task_error(message: impl Into<String>) -> ArgonError {
    ArgonError::new(ErrorKind::TaskError, message)
}

fn new_task(scheduler: &mut Scheduler, label: String, kind: Kind, state: State) -> TaskRef {
    scheduler.next_id += 1;
    let task = Rc::new(TaskData {
        id: scheduler.next_id,
        label,
        kind: RefCell::new(kind),
        state: Cell::new(state),
        started: Cell::new(false),
        outcome: RefCell::new(None),
        waiters: RefCell::new(Vec::new()),
        waiting_on: RefCell::new(None),
        remaining: Cell::new(0),
        cancel: Cell::new(false),
    });
    scheduler.unfinished += 1;
    if scheduler.live.len() >= 64 && scheduler.live.len() >= 2 * scheduler.unfinished {
        scheduler.live.retain(|task| task.strong_count() > 0);
    }
    scheduler.live.push(Rc::downgrade(&task));
    task
}

pub fn reset() {
    let (live, root) = with(|scheduler| {
        scheduler.ready.clear();
        scheduler.timers.clear();
        scheduler.unfinished = 0;
        (std::mem::take(&mut scheduler.live), scheduler.root.take())
    });
    for task in live.iter().filter_map(Weak::upgrade).chain(root) {
        task.waiters.borrow_mut().clear();
        task.waiting_on.borrow_mut().take();
        *task.kind.borrow_mut() = Kind::Root;
    }
    with(|scheduler| {
        let root = new_task(scheduler, "<main>".to_string(), Kind::Root, State::Running);
        root.started.set(true);
        scheduler.root = Some(root);
    });
}

pub fn root() -> TaskRef {
    if with(|scheduler| scheduler.root.is_none()) {
        reset();
    }
    with(|scheduler| scheduler.root.clone().expect("the root task exists"))
}

fn check_limit(scheduler: &Scheduler) -> Result<(), ArgonError> {
    if scheduler.unfinished >= MAX_TASKS {
        return Err(task_error(format!(
            "too many tasks are running at once (the limit is {MAX_TASKS})"
        )));
    }
    Ok(())
}

pub fn spawn_call(callee: Value, args: Vec<Value>, label: &str) -> Result<TaskRef, ArgonError> {
    with(|scheduler| {
        check_limit(scheduler)?;
        let task = new_task(
            scheduler,
            label.to_string(),
            Kind::Call(Some((callee, args))),
            State::Ready,
        );
        scheduler.ready.push_back(Rc::clone(&task));
        Ok(task)
    })
}

pub fn timer(delay: Duration) -> Result<TaskRef, ArgonError> {
    with(|scheduler| {
        check_limit(scheduler)?;
        let deadline = Instant::now() + delay;
        let task = new_task(scheduler, "sleep".to_string(), Kind::Timer(deadline), State::Waiting);
        task.started.set(true);
        let position = scheduler.timers.partition_point(|other| {
            matches!(&*other.kind.borrow(), Kind::Timer(at) if *at <= deadline)
        });
        scheduler.timers.insert(position, Rc::clone(&task));
        Ok(task)
    })
}

pub fn all(children: Vec<TaskRef>) -> Result<TaskRef, ArgonError> {
    let task = with(|scheduler| {
        check_limit(scheduler)?;
        let task = new_task(scheduler, "all".to_string(), Kind::All(children.clone()), State::Waiting);
        task.started.set(true);
        Ok::<_, ArgonError>(task)
    })?;
    let mut remaining = 0;
    for child in &children {
        if !child.is_done() {
            remaining += 1;
            child.waiters.borrow_mut().push(Rc::clone(&task));
        }
    }
    task.remaining.set(remaining);
    if let Some(error) = children.iter().find_map(|child| match &*child.outcome.borrow() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }) {
        finish(&task, Err(error));
    } else if remaining == 0 {
        finish(&task, all_results(&task));
    }
    Ok(task)
}

fn all_results(task: &TaskRef) -> Outcome {
    let results: Vec<Value> = match &*task.kind.borrow() {
        Kind::All(children) => children
            .iter()
            .map(|child| match &*child.outcome.borrow() {
                Some(Ok(value)) => value.clone(),
                _ => Value::Null,
            })
            .collect(),
        _ => Vec::new(),
    };
    Ok(Value::Array(ArrayData::new_ref(None, results)))
}

pub fn race(children: Vec<TaskRef>) -> Result<TaskRef, ArgonError> {
    if children.is_empty() {
        return Err(task_error("tasks.race needs at least one task"));
    }
    let task = with(|scheduler| {
        check_limit(scheduler)?;
        let task = new_task(scheduler, "race".to_string(), Kind::Race, State::Waiting);
        task.started.set(true);
        Ok::<_, ArgonError>(task)
    })?;
    if let Some(first) = children.iter().find(|child| child.is_done()) {
        finish(&task, first.outcome().unwrap_or(Ok(Value::Null)));
    } else {
        for child in &children {
            child.waiters.borrow_mut().push(Rc::clone(&task));
        }
    }
    Ok(task)
}

pub fn block_on(waiter: &TaskRef, target: &TaskRef) {
    waiter.state.set(State::Waiting);
    *waiter.waiting_on.borrow_mut() = Some(Rc::clone(target));
    target.waiters.borrow_mut().push(Rc::clone(waiter));
}

pub fn finish(task: &TaskRef, outcome: Outcome) {
    let mut pending = Vec::new();
    settle(task, outcome, &mut pending);
    while let Some((waiter, finished)) = pending.pop() {
        if let Some(outcome) = wake(&waiter, &finished) {
            settle(&waiter, outcome, &mut pending);
        }
    }
}

fn settle(task: &TaskRef, outcome: Outcome, pending: &mut Vec<(TaskRef, TaskRef)>) {
    if task.is_done() {
        return;
    }
    task.state.set(State::Done);
    *task.outcome.borrow_mut() = Some(outcome);
    let was = std::mem::replace(&mut *task.kind.borrow_mut(), Kind::Root);
    let waiters = std::mem::take(&mut *task.waiters.borrow_mut());
    task.waiting_on.borrow_mut().take();
    with(|scheduler| {
        scheduler.unfinished = scheduler.unfinished.saturating_sub(1);
        if matches!(was, Kind::Timer(_)) {
            scheduler.timers.retain(|timer| !Rc::ptr_eq(timer, task));
        }
    });
    pending.extend(waiters.into_iter().rev().map(|waiter| (waiter, Rc::clone(task))));
}

fn wake(waiter: &TaskRef, finished: &TaskRef) -> Option<Outcome> {
    if waiter.is_done() {
        return None;
    }
    enum Action {
        Resume,
        Child,
        FirstChild,
        Nothing,
    }
    let action = match &*waiter.kind.borrow() {
        Kind::Root | Kind::Call(_) => {
            let waits_for_it = waiter
                .waiting_on
                .borrow()
                .as_ref()
                .map_or(false, |target| Rc::ptr_eq(target, finished));
            if waits_for_it && waiter.state.get() == State::Waiting {
                Action::Resume
            } else {
                Action::Nothing
            }
        }
        Kind::All(_) => Action::Child,
        Kind::Race => Action::FirstChild,
        Kind::Timer(_) => Action::Nothing,
    };
    match action {
        Action::Resume => {
            waiter.state.set(State::Ready);
            with(|scheduler| scheduler.ready.push_back(Rc::clone(waiter)));
        }
        Action::Child => match finished.outcome() {
            Some(Err(error)) => return Some(Err(error)),
            _ => {
                waiter.remaining.set(waiter.remaining.get().saturating_sub(1));
                if waiter.remaining.get() == 0 {
                    return Some(all_results(waiter));
                }
            }
        },
        Action::FirstChild => return Some(finished.outcome().unwrap_or(Ok(Value::Null))),
        Action::Nothing => {}
    }
    None
}

pub fn cancel(task: &TaskRef) {
    if task.is_done() {
        return;
    }
    task.cancel.set(true);
    let is_code = matches!(&*task.kind.borrow(), Kind::Call(_) | Kind::Root);
    if !is_code || !task.started.get() {
        finish(task, Err(cancelled()));
    } else if task.state.get() == State::Waiting {
        task.waiting_on.borrow_mut().take();
        task.state.set(State::Ready);
        with(|scheduler| scheduler.ready.push_back(Rc::clone(task)));
    }
}

pub enum Next {
    Run(TaskRef),
    Sleep(Instant),
    Idle,
}

pub fn next() -> Next {
    let now = Instant::now();
    loop {
        let due = with(|scheduler| {
            let first = scheduler.timers.first()?;
            match &*first.kind.borrow() {
                Kind::Timer(at) if *at <= now => Some(Rc::clone(first)),
                _ => None,
            }
        });
        match due {
            Some(timer) => finish(&timer, Ok(Value::Null)),
            None => break,
        }
    }
    loop {
        let candidate = with(|scheduler| scheduler.ready.pop_front());
        match candidate {
            Some(task) if task.is_done() => continue,
            Some(task) => {
                task.state.set(State::Running);
                return Next::Run(task);
            }
            None => break,
        }
    }
    with(|scheduler| {
        scheduler.timers.first().map_or(Next::Idle, |timer| match &*timer.kind.borrow() {
            Kind::Timer(at) => Next::Sleep(*at),
            _ => Next::Idle,
        })
    })
}

pub fn live_values() -> Vec<Value> {
    let live: Vec<TaskRef> = with(|scheduler| scheduler.live.iter().filter_map(Weak::upgrade).collect());
    let mut values = Vec::new();
    for task in live {
        task.visit_values(&mut |value| values.push(value.clone()));
    }
    values
}

pub fn deadlock_error() -> ArgonError {
    task_error("deadlock: every task is waiting for another task that can never finish")
}
