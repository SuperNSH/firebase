use std::sync::{Mutex, MutexGuard, PoisonError};

pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|error: PoisonError<_>| panic!("{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_lock_poisoned_by_a_panic_still_opens() {
        let shared = Arc::new(Mutex::new(1));
        let poisoned = Arc::clone(&shared);
        let panicked = std::thread::Builder::new()
            .spawn(move || {
                let _held = poisoned.lock();
                panic!("poison the lock");
            })
            .unwrap()
            .join();
        assert!(panicked.is_err());
        assert_eq!(*lock(&shared), 1);
    }
}
