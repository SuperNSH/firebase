use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nsh_firebase_core::Subscription;

type Listener = Rc<dyn Fn(&str)>;

struct Listening {
    id: u64,
    installations: u64,
    listener: Listener,
}

thread_local! {
    static LISTENING: RefCell<Vec<Listening>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn add(installations: u64, listener: Listener) -> Subscription {
    let id = NEXT_ID.get();
    NEXT_ID.set(id + 1);
    LISTENING.with_borrow_mut(|all| {
        all.push(Listening {
            id,
            installations,
            listener,
        });
    });
    Subscription::new(move || {
        let removed = LISTENING.try_with(|all| {
            let mut all = all.borrow_mut();
            let index = all.iter().position(|known| known.id == id)?;
            Some(all.remove(index))
        });
        drop(removed);
    })
}

pub(crate) fn announce(installations: u64, fid: &str) {
    let listeners: Vec<Listener> = LISTENING.with_borrow(|all| {
        all.iter()
            .filter(|known| known.installations == installations)
            .map(|known| Rc::clone(&known.listener))
            .collect()
    });
    for listener in listeners {
        listener(fid);
    }
}
