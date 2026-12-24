//! Work on many books in a few threads, with the results stored in small transactions.

use std::{
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use crate::{Result, error::Cancel};

const THREADS: usize = 4;
/// Books stored in one transaction. Small, so that a page turn never waits long to store its position.
const BATCH: usize = 50;
const LONGEST_BATCH: Duration = Duration::from_millis(300);

/// `next` gives one job after another. `store` runs on the calling thread.
pub fn run<J: Send, R: Send>(
    next: impl FnMut() -> Option<J> + Send,
    work: impl Fn(&J) -> R + Sync,
    cancel: &Cancel,
    mut store: impl FnMut(&[(J, R)]) -> Result<()>,
) -> Result<()> {
    let next = Mutex::new(next);
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::sync_channel(BATCH);
        for _ in 0..THREADS {
            let (next, work, tx) = (&next, &work, tx.clone());
            s.spawn(move || {
                while !cancel.is_cancelled() {
                    let Some(j) = next.lock().unwrap()() else { return };
                    let r = work(&j);
                    if tx.send((j, r)).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        while let Ok(first) = rx.recv() {
            let mut batch = vec![first];
            let until = Instant::now() + LONGEST_BATCH;
            while batch.len() < BATCH
                && let Ok(next) = rx.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                batch.push(next);
            }
            store(&batch)?;
        }
        cancel.check()
    })
}
