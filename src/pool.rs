use crate::{DefaultPark, Park, Task};
use alloc::collections::VecDeque;
use core::cell::RefCell;

/// A local task queue. `take_ready` must remove the highest-priority ready task.
pub trait Pool {
    /// How the executor waits when no task in this pool is ready.
    type Park: Park;
    /// Add a task, new or still pending after a poll.
    fn push(&self, task: Task);
    /// Remove and return the ready task of highest priority, if any is ready.
    fn take_ready(&self) -> Option<Task>;
    /// Whether the pool holds no task, ready or not.
    fn is_empty(&self) -> bool;
}

/// The default [`Pool`]: a queue that takes the highest-priority ready task, the earliest in the
/// queue among equals (a task still pending after a poll goes to the back).
#[derive(Default)]
pub struct DefaultPool {
    tasks: RefCell<VecDeque<Task>>,
}
impl Pool for DefaultPool {
    type Park = DefaultPark;
    fn push(&self, task: Task) {
        self.tasks.borrow_mut().push_back(task);
    }
    fn take_ready(&self) -> Option<Task> {
        let mut tasks = self.tasks.borrow_mut();
        let mut best = None;
        for (index, task) in tasks.iter().enumerate() {
            if task.is_ready() && best.is_none_or(|(_, priority)| task.priority() > priority) {
                best = Some((index, task.priority()));
            }
        }
        best.and_then(|(index, _)| tasks.remove(index))
    }
    fn is_empty(&self) -> bool {
        self.tasks.borrow().is_empty()
    }
}
