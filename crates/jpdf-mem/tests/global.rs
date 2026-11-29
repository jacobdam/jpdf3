//! The global meter and its one-time install (specs/core/memory-charging.md, Tests). One test,
//! so the order holds under any runner: before the install, then after it.

use jpdf_mem::{AlreadyInstalled, Gauge, MemError};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake {
    counted: AtomicUsize,
    cap: usize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.counted.load(Ordering::SeqCst)
    }
    fn hard_cap(&self) -> usize {
        self.cap
    }
}

/// `H` = 200 MiB + 7, so `S` = 72 MiB + 7.
static GAUGE: Fake = Fake {
    counted: AtomicUsize::new(0),
    cap: 209_715_207,
};
static OTHER: Fake = Fake {
    counted: AtomicUsize::new(0),
    cap: usize::MAX,
};
const S: usize = 75_497_479;

#[test]
fn global_meter_before_and_after_install() {
    // Before: every check passes, std still refuses.
    assert_eq!(jpdf_mem::global().soft_cap(), None);
    assert_eq!(jpdf_mem::check(usize::MAX), Ok(()));
    let big = isize::MAX.unsigned_abs();
    assert_eq!(
        jpdf_mem::try_with_capacity::<u16>(big).map(|_| ()),
        Err(MemError::Alloc)
    );

    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    assert_eq!(jpdf_mem::install(&OTHER), Err(AlreadyInstalled));
    assert_eq!(jpdf_mem::global().soft_cap(), Some(S));

    GAUGE.counted.store(S - 100, Ordering::SeqCst);
    assert_eq!(jpdf_mem::check(100), Ok(()));
    assert_eq!(
        jpdf_mem::check(101),
        Err(MemError::SoftCap { requested: 101 })
    );
    assert_eq!(jpdf_mem::try_filled(0u8, 100).map(|v| v.len()), Ok(100));
    assert_eq!(
        jpdf_mem::try_filled(0u8, 101).map(|v| v.len()),
        Err(MemError::SoftCap { requested: 101 })
    );

    let r = jpdf_mem::admit(60).expect("60 of 100");
    assert_eq!(jpdf_mem::global().reserved(), 60);
    assert_eq!(
        jpdf_mem::try_box([0u8; 41]).map(|_| ()),
        Err(MemError::SoftCap { requested: 41 })
    );
    assert_eq!(jpdf_mem::try_box([0u8; 40]).map(|b| b.len()), Ok(40));
    drop(r);
    assert_eq!(jpdf_mem::global().reserved(), 0);

    GAUGE.counted.store(S, Ordering::SeqCst);
    assert_eq!(jpdf_mem::checkpoint(), Ok(()));
    GAUGE.counted.store(S + 1, Ordering::SeqCst);
    assert_eq!(
        jpdf_mem::checkpoint(),
        Err(MemError::SoftCap { requested: 0 })
    );
}
