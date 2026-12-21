//! Sperren ohne Vergiftung (Erkenntnis aus AV Pilot: ein Panic in einem Task darf nicht
//! jede spätere Anfrage mit `unwrap()` auf einer vergifteten Sperre mitreißen).

use std::sync::{Mutex, MutexGuard};

pub fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
