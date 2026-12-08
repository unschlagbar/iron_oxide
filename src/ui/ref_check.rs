//! Registry of where each live element sits, so a stale `UiRef` panics instead of reading freed memory.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use super::UiElement;

static NEXT_UID: AtomicU64 = AtomicU64::new(1);
static LIVE: LazyLock<Mutex<HashMap<u64, usize>>> = LazyLock::new(Default::default);

fn live() -> MutexGuard<'static, HashMap<u64, usize>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Unique for the whole process and never reused, unlike element ids.
pub(crate) fn next_uid() -> u64 {
    NEXT_UID.fetch_add(1, Ordering::Relaxed)
}

/// Records the element's current address; call whenever it is placed or moved.
pub(crate) fn register(element: &UiElement) {
    live().insert(element.uid, element as *const UiElement as usize);
}

pub(crate) fn unregister(uid: u64) {
    live().remove(&uid);
}

#[track_caller]
pub(crate) fn check(uid: u64, ptr: *const UiElement) {
    let found = live().get(&uid).copied();
    match found {
        Some(addr) if addr == ptr as usize => {}
        Some(_) => panic!(
            "stale UiRef (uid {uid}): the element moved because a sibling was added or removed in its parent; keep its id and look it up with `ui.get_element_mut(id)`"
        ),
        None => panic!(
            "stale UiRef (uid {uid}): the element was removed from the tree or never placed in it"
        ),
    }
}
