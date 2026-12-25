//! Files that one launcher at a time can lock. The system ends the lock when
//! the file is closed, so also when that launcher ends or crashes.
//!
//! Nothing deletes such a file. Another launcher can already have the deleted
//! file open, and a third one makes a new file with the same name. Both then
//! get a lock.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

/// Locks `file`, and makes it first when it is not there. `WouldBlock` is the
/// error when another launcher still has the lock after `wait`.
pub(crate) fn lock(file: &Path, wait: Duration) -> Result<File, TryLockError> {
    let end = Instant::now() + wait;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)
        .map_err(TryLockError::Error)?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    }
}
