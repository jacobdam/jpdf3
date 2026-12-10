//! jpdf-traits' non-test build charges the process's meter, `jpdf_mem::global()`
//! (specs/core/runtime-memory.md item 1; #971). The crate's unit tests use a meter per test
//! thread instead, so only a test outside the crate sees the production wiring. One test in
//! this binary, since a process installs its gauge once.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_traits::{
    BackendError, DrawCommand, FillRule, PathSegment, Point, RasterLimits, Transform, check_scene,
};

/// Soft cap `room`, nothing counted.
struct Room(AtomicUsize);

impl Gauge for Room {
    fn counted(&self) -> usize {
        0
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(self.0.load(SeqCst))
    }
}

static GAUGE: Room = Room(AtomicUsize::new(usize::MAX));

const PATH: [PathSegment; 1] = [PathSegment::MoveTo(Point { x: 0.0, y: 0.0 })];

/// `check_scene`'s stack grows once for one clip, to 4 entries of 16 bytes: a soft cap of
/// exactly 64 bytes checks the scene, 63 is the memory limit (the unit test
/// `the_clip_stack_needs_each_growth_exactly` pins the same growth on a test meter), and so is
/// 64 while another byte is reserved on the process's meter.
#[test]
fn the_process_gauge_bounds_the_scene_check() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let commands = [
        DrawCommand::PushClip {
            path: &PATH,
            rule: FillRule::NonZero,
            transform: Transform::IDENTITY,
            anti_alias: true,
        },
        DrawCommand::PopClip,
    ];
    let check = || check_scene(4, 4, &commands, &RasterLimits::default()).map(|_| ());
    for (room, want) in [
        (64, Ok(())),
        (63, Err(BackendError::LimitExceeded("memory"))),
        (usize::MAX, Ok(())),
    ] {
        GAUGE.0.store(room, SeqCst);
        assert_eq!(check(), want, "room {room}");
    }
    // The check sees the process's other reservations: with one byte held, 64 bytes of room
    // are the memory limit, and the same room checks the scene once it is released.
    GAUGE.0.store(64, SeqCst);
    let held = jpdf_mem::admit(1).expect("one byte of room");
    assert_eq!(check(), Err(BackendError::LimitExceeded("memory")));
    drop(held);
    assert_eq!(check(), Ok(()));
}
