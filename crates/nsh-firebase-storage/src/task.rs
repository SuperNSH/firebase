use std::{
    cell::{Cell, RefCell},
    future::{Future, pending, poll_fn},
    pin::Pin,
    rc::Rc,
    task::{Poll, Waker},
};

use nsh_core::prelude::{Owner, ReadSignal, Signal, Spawned, signal, spawn};
use nsh_firebase_core::{FirebaseError, Subscription};

use crate::{
    storage::StorageRef,
    wire::{CANCELED, ObjectMetadata},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Paused,
    Success,
    Canceled,
    Error,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Success => "success",
            Self::Canceled => "canceled",
            Self::Error => "error",
        }
    }

    fn is_over(self) -> bool {
        matches!(self, Self::Success | Self::Canceled | Self::Error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadState {
    Paused,
    Running,
    Done,
    Error,
}

impl UploadState {
    pub fn as_str(&self) -> &'static str {
        match self {
            UploadState::Paused => "paused",
            UploadState::Running => "running",
            UploadState::Done => "done",
            UploadState::Error => "error",
        }
    }
}

impl From<TaskState> for UploadState {
    fn from(state: TaskState) -> Self {
        match state {
            TaskState::Running => Self::Running,
            TaskState::Paused => Self::Paused,
            TaskState::Success => Self::Done,
            TaskState::Canceled | TaskState::Error => Self::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadProgress {
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub state: UploadState,
}

#[derive(Clone)]
pub struct TaskSnapshot {
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub state: TaskState,
    pub metadata: ObjectMetadata,
    pub r#ref: StorageRef,
    pub error: Option<FirebaseError>,
}

impl TaskSnapshot {
    fn progress(&self) -> UploadProgress {
        UploadProgress {
            bytes_transferred: self.bytes_transferred,
            total_bytes: self.total_bytes,
            state: self.state.into(),
        }
    }
}

pub(crate) type TransferFuture =
    Pin<Box<dyn Future<Output = Result<ObjectMetadata, FirebaseError>>>>;

pub(crate) trait Transfer {
    fn transfer(self: Rc<Self>, run: Run) -> TransferFuture;
    fn canceled(&self);
}

type Observer = Rc<dyn Fn(&TaskSnapshot)>;

struct Inner {
    transfer: Rc<dyn Transfer>,
    progress: Signal<UploadProgress>,
    snapshot: RefCell<TaskSnapshot>,
    attempt: Cell<u64>,
    running: RefCell<Option<Spawned<()>>>,
    waiting: RefCell<Vec<Waker>>,
    observers: RefCell<Vec<(u64, Observer)>>,
    next_observer: Cell<u64>,
}

#[derive(Clone)]
pub struct StorageTask {
    inner: Rc<Inner>,
}

impl PartialEq for StorageTask {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl std::fmt::Debug for StorageTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StorageTask")
    }
}

pub(crate) fn spawn_detached(work: impl Future<Output = ()> + 'static) -> Spawned<()> {
    Owner::detached().run(|| spawn(work))
}

impl StorageTask {
    pub(crate) fn start(
        transfer: Rc<dyn Transfer>,
        reference: StorageRef,
        metadata: ObjectMetadata,
        total_bytes: u64,
    ) -> Self {
        let snapshot = TaskSnapshot {
            bytes_transferred: 0,
            total_bytes,
            state: TaskState::Running,
            metadata,
            r#ref: reference,
            error: None,
        };
        let task = Self {
            inner: Rc::new(Inner {
                transfer,
                progress: signal(snapshot.progress()),
                snapshot: RefCell::new(snapshot),
                attempt: Cell::new(0),
                running: RefCell::new(None),
                waiting: RefCell::new(Vec::new()),
                observers: RefCell::new(Vec::new()),
                next_observer: Cell::new(0),
            }),
        };
        task.run();
        task
    }

    pub fn progress(&self) -> ReadSignal<UploadProgress> {
        self.inner.progress.read_only()
    }

    pub fn snapshot(&self) -> Option<UploadProgress> {
        Some(self.inner.snapshot.borrow().progress())
    }

    pub fn task_snapshot(&self) -> TaskSnapshot {
        self.inner.snapshot.borrow().clone()
    }

    pub fn finished(&self) -> impl Future<Output = Result<ObjectMetadata, FirebaseError>> + use<> {
        let task = self.clone();
        poll_fn(move |cx| match task.outcome() {
            Some(outcome) => Poll::Ready(outcome),
            None => {
                let mut waiting = task.inner.waiting.borrow_mut();
                if !waiting.iter().any(|waker| waker.will_wake(cx.waker())) {
                    waiting.push(cx.waker().clone());
                }
                Poll::Pending
            }
        })
    }

    pub fn on_state_changed(&self, listener: impl Fn(&TaskSnapshot) + 'static) -> Subscription {
        let id = self.inner.next_observer.get();
        self.inner.next_observer.set(id + 1);
        let listener: Observer = Rc::new(listener);
        self.inner
            .observers
            .borrow_mut()
            .push((id, Rc::clone(&listener)));
        let task = self.clone();
        spawn_detached(async move {
            let heard = |(known, _): &(u64, Observer)| *known == id;
            if task.inner.observers.borrow().iter().any(heard) {
                listener(&task.task_snapshot());
            }
        });
        let inner = Rc::downgrade(&self.inner);
        Subscription::new(move || {
            if let Some(inner) = inner.upgrade() {
                inner
                    .observers
                    .borrow_mut()
                    .retain(|(known, _)| *known != id);
            }
        })
    }

    pub fn pause(&self) -> bool {
        if self.state() != TaskState::Running {
            return false;
        }
        self.stop();
        self.change(|snapshot| snapshot.state = TaskState::Paused);
        true
    }

    pub fn resume(&self) -> bool {
        if self.state() != TaskState::Paused {
            return false;
        }
        self.change(|snapshot| snapshot.state = TaskState::Running);
        self.run();
        true
    }

    pub fn cancel(&self) -> bool {
        if self.state().is_over() {
            return false;
        }
        self.stop();
        self.fail(
            TaskState::Canceled,
            FirebaseError::new(CANCELED, "the transfer was canceled"),
        );
        self.inner.transfer.canceled();
        true
    }

    fn state(&self) -> TaskState {
        self.inner.snapshot.borrow().state
    }

    fn outcome(&self) -> Option<Result<ObjectMetadata, FirebaseError>> {
        let snapshot = self.inner.snapshot.borrow();
        match (&snapshot.error, snapshot.state) {
            (Some(error), _) => Some(Err(error.clone())),
            (None, TaskState::Success) => Some(Ok(snapshot.metadata.clone())),
            _ => None,
        }
    }

    fn run(&self) {
        if self.state() != TaskState::Running {
            return;
        }
        self.stop();
        let attempt = self.inner.attempt.get();
        let run = Run {
            task: self.clone(),
            attempt,
        };
        let transfer = Rc::clone(&self.inner.transfer).transfer(run);
        let task = self.clone();
        let running = spawn_detached(async move {
            let outcome = transfer.await;
            if !task.is_current(attempt) {
                return;
            }
            match outcome {
                Ok(metadata) => task.change(|snapshot| {
                    snapshot.state = TaskState::Success;
                    snapshot.bytes_transferred = snapshot.total_bytes;
                    snapshot.metadata = metadata;
                }),
                Err(error) => task.fail(TaskState::Error, error),
            }
        });
        self.inner.running.replace(Some(running));
    }

    fn stop(&self) {
        self.inner.attempt.set(self.inner.attempt.get() + 1);
        if let Some(running) = self.inner.running.take() {
            running.cancel();
        }
    }

    fn is_current(&self, attempt: u64) -> bool {
        self.inner.attempt.get() == attempt && self.state() == TaskState::Running
    }

    fn fail(&self, state: TaskState, error: FirebaseError) {
        self.change(|snapshot| {
            snapshot.state = state;
            snapshot.error = Some(error);
        });
    }

    fn change(&self, change: impl FnOnce(&mut TaskSnapshot)) {
        change(&mut self.inner.snapshot.borrow_mut());
        let snapshot = self.task_snapshot();
        self.inner.progress.try_set(snapshot.progress());
        let observers = self.inner.observers.borrow().clone();
        for (_, observer) in observers {
            observer(&snapshot);
        }
        if snapshot.state.is_over() {
            for waker in self.inner.waiting.take() {
                waker.wake();
            }
        }
    }
}

pub(crate) struct Run {
    task: StorageTask,
    attempt: u64,
}

impl Run {
    pub fn bytes_transferred(&self) -> u64 {
        self.task.inner.snapshot.borrow().bytes_transferred
    }

    pub async fn report(&self, bytes_transferred: u64, total_bytes: u64) {
        let reported = {
            let snapshot = self.task.inner.snapshot.borrow();
            (snapshot.bytes_transferred, snapshot.total_bytes)
        };
        if self.task.is_current(self.attempt) && reported != (bytes_transferred, total_bytes) {
            self.task.change(|snapshot| {
                snapshot.bytes_transferred = bytes_transferred;
                snapshot.total_bytes = total_bytes;
            });
        }
        if !self.task.is_current(self.attempt) {
            pending::<()>().await;
        }
    }

    pub fn describe(&self, metadata: ObjectMetadata) {
        self.task.inner.snapshot.borrow_mut().metadata = metadata;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_read_as_the_type_script_strings() {
        assert_eq!(UploadState::Paused.as_str(), "paused");
        assert_eq!(UploadState::Running.as_str(), "running");
        assert_eq!(UploadState::Done.as_str(), "done");
        assert_eq!(UploadState::Error.as_str(), "error");
        let states = [
            (TaskState::Running, "running", "running"),
            (TaskState::Paused, "paused", "paused"),
            (TaskState::Success, "success", "done"),
            (TaskState::Canceled, "canceled", "error"),
            (TaskState::Error, "error", "error"),
        ];
        for (state, name, progress) in states {
            assert_eq!(state.as_str(), name);
            assert_eq!(UploadState::from(state).as_str(), progress);
        }
    }
}
