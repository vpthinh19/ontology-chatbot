//! Cửa vào của lượt trả lời: số lượt chạy cùng lúc có trần, quá thì xếp hàng có trần.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

pub struct TurnGate {
    slots: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
    queue_size: usize,
}

pub enum Admission {
    /// Vào ngay; thả giấy phép là trả chỗ.
    Entered(OwnedSemaphorePermit),
    Queued(Ticket),
    Full,
}

/// Chỗ trong hàng; bỏ vé là rời hàng.
pub struct Ticket {
    pub position: usize,
    slots: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
}

impl TurnGate {
    pub fn new(slots: usize, queue_size: usize) -> Self {
        Self { slots: Arc::new(Semaphore::new(slots)), waiting: Arc::default(), queue_size }
    }

    pub fn enter(&self) -> Admission {
        if let Ok(permit) = self.slots.clone().try_acquire_owned() {
            return Admission::Entered(permit);
        }
        let join = |waiting| (waiting < self.queue_size).then_some(waiting + 1);
        match self.waiting.try_update(Ordering::AcqRel, Ordering::Acquire, join) {
            Ok(ahead) => Admission::Queued(Ticket {
                position: ahead + 1,
                slots: self.slots.clone(),
                waiting: self.waiting.clone(),
            }),
            Err(_) => Admission::Full,
        }
    }
}

impl Ticket {
    /// Chờ tới lượt; `None` khi quá `limit`.
    pub async fn wait(self, limit: Duration) -> Option<OwnedSemaphorePermit> {
        timeout(limit, self.slots.clone().acquire_owned()).await.ok()?.ok()
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.waiting.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn turns_beyond_the_slots_wait_in_a_bounded_queue() {
        let gate = TurnGate::new(1, 1);
        let Admission::Entered(running) = gate.enter() else { panic!("chỗ đầu phải vào ngay") };
        let Admission::Queued(ticket) = gate.enter() else { panic!("chỗ sau phải xếp hàng") };
        assert_eq!(ticket.position, 1);
        assert!(matches!(gate.enter(), Admission::Full));

        drop(running);
        let permit = ticket.wait(Duration::from_secs(1)).await;
        assert!(permit.is_some());
        let Admission::Queued(late) = gate.enter() else { panic!("hàng phải trống lại") };
        assert!(late.wait(Duration::from_millis(5)).await.is_none());
    }
}
