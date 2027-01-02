//! The places for Revit on this machine. A run takes as many as it has instances, all at once
//! and before it starts, so that together the runs never have more than the machine can carry.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

pub struct Slots {
    free: Arc<Semaphore>,
    limit: usize,
    pace: Mutex<Pace>,
    /// Told when places are given back.
    released: Arc<Notify>,
}

/// So that several Revit are not started at once.
struct Pace {
    /// Instances which have had their turn and are still at work.
    working: usize,
    next_start: Instant,
}

/// The places of one run, given back when dropped.
pub struct Places {
    permit: Option<OwnedSemaphorePermit>,
    released: Arc<Notify>,
}

impl Places {
    pub fn count(&self) -> usize {
        self.permit.as_ref().map_or(0, |p| p.num_permits())
    }

    /// Gives back all but `wanted`, for a run which turns out to need fewer.
    pub fn keep(&mut self, wanted: usize) {
        let spare = self.count().saturating_sub(wanted);
        if spare == 0 {
            return;
        }
        drop(self.permit.as_mut().and_then(|p| p.split(spare)));
        self.released.notify_one();
    }
}

impl Drop for Places {
    fn drop(&mut self) {
        // first, so that whoever is told finds them free
        self.permit.take();
        self.released.notify_one();
    }
}

/// An instance at work, until dropped.
pub struct Working<'a>(&'a Slots);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.pace().working -= 1;
    }
}

impl Slots {
    pub fn new(limit: u32, released: Arc<Notify>) -> Arc<Self> {
        let limit = limit.max(1) as usize;
        Arc::new(Self {
            free: Arc::new(Semaphore::new(limit)),
            limit,
            pace: Mutex::new(Pace {
                working: 0,
                next_start: Instant::now(),
            }),
            released,
        })
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn in_use(&self) -> usize {
        self.limit - self.free.available_permits()
    }

    /// How many places a run of `instances` takes: never more than there are.
    pub fn wanted(&self, instances: u32) -> usize {
        (instances.max(1) as usize).min(self.limit)
    }

    /// The places for a run of `instances`, if they are all free.
    pub fn reserve(&self, instances: u32) -> Option<Places> {
        let wanted = u32::try_from(self.wanted(instances)).ok()?;
        let permit = self.free.clone().try_acquire_many_owned(wanted).ok()?;
        Some(Places {
            permit: Some(permit),
            released: self.released.clone(),
        })
    }

    fn pace(&self) -> std::sync::MutexGuard<'_, Pace> {
        self.pace.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until an instance may start its first Revit: at once if none is at work,
    /// otherwise `gap` after the last one to start.
    pub async fn turn(&self, gap: Duration) -> Working<'_> {
        loop {
            let wait = {
                let mut pace = self.pace();
                let now = Instant::now();
                if pace.working == 0 || now >= pace.next_start {
                    pace.working += 1;
                    pace.next_start = now + gap;
                    return Working(self);
                }
                pace.next_start - now
            };
            // looked at again soon, as the others may finish
            tokio::time::sleep(wait.min(Duration::from_millis(500))).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Slots;

    #[tokio::test]
    async fn places_are_taken_all_at_once_or_not_at_all() {
        let slots = Slots::new(3, Default::default());
        let mut two = slots.reserve(2).unwrap();
        assert!(slots.reserve(2).is_none());
        assert_eq!(slots.in_use(), 2);
        two.keep(1);
        assert_eq!((two.count(), slots.in_use()), (1, 1));
        let rest = slots.reserve(2).unwrap();
        drop((two, rest));
        // asking for more than there are takes them all
        assert_eq!(slots.reserve(9).unwrap().count(), 3);
    }
}
