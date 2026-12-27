//! The native objects Java holds, by id.
//!
//! Java holds a `long` id, never a pointer: each call looks its object up
//! here and works on its own `Arc` of it, so `release` (from `close()`, or
//! from a `Cleaner` once the Java object is gone) can never free memory a
//! call is using, and a call with a released id fails cleanly instead of
//! touching freed memory. Ids are never reused.

use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::Fail;

type Object = Arc<dyn Any + Send + Sync>;

static NEXT: AtomicI64 = AtomicI64::new(1);
static OBJECTS: Mutex<Option<HashMap<i64, Object>>> = Mutex::new(None);

fn objects() -> MutexGuard<'static, Option<HashMap<i64, Object>>> {
    OBJECTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keep `v`; its id.
pub(crate) fn put<T: Send + Sync + 'static>(v: T) -> i64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    objects()
        .get_or_insert_with(HashMap::new)
        .insert(id, Arc::new(v));
    id
}

/// The object `id`, if it is a `T` and hasn't been released; else `gone`.
pub(crate) fn get<T: Send + Sync + 'static>(
    id: i64,
    gone: impl FnOnce() -> Fail,
) -> Result<Arc<T>, Fail> {
    let o = objects().as_ref().and_then(|m| m.get(&id).cloned());
    o.and_then(|o| o.downcast::<T>().ok()).ok_or_else(gone)
}

/// Let go of the object `id` (calls in progress keep their own `Arc`).
pub(crate) fn release(id: i64) -> Option<Object> {
    objects().as_mut().and_then(|m| m.remove(&id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_release() {
        let a = put(5u32);
        let b = put(String::from("x"));
        assert_ne!(a, b);
        assert_eq!(*get::<u32>(a, || crate::fail("gone", "")).unwrap(), 5);
        // The wrong type is as good as gone.
        assert!(get::<u32>(b, || crate::fail("gone", "")).is_err());
        let held = get::<String>(b, || crate::fail("gone", "")).unwrap();
        assert!(release(b).is_some());
        assert!(release(b).is_none());
        assert_eq!(*held, "x"); // still alive for whoever holds it
        assert_eq!(
            get::<String>(b, || crate::fail("gone", ""))
                .unwrap_err()
                .code,
            "gone"
        );
    }
}
