//! The memory charging path of jpdf-traits' runtime modules under a fake gauge (ADR 0017
//! task 5; #514; specs/core/runtime-memory.md, Tests). Each test installs its own gauge in its
//! thread's meter (`crate::mem::meter`), so the soft-cap boundary is exact and no other test's
//! reservation is seen.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::{
    BackendError, Color, DrawCommand, FillRule, Limits, Paint, PathSegment, Point, RasterLimits,
    Transform, check_scene,
};

const MEMORY: BackendError = BackendError::LimitExceeded("memory");

/// A soft cap of 2^30 bytes (it fits a 32-bit `usize`). `reads` counts the calls of `counted`, one per check (a helper's
/// admission, a checkpoint). At read `at` (0-based) the gauge counts all but `left` bytes of
/// the soft cap, so that check passes exactly when it asks for at most `left`; every other read
/// counts nothing. `left == REFUSED` at read `at` counts every byte of the address space, so
/// that check fails whatever it asks for (a checkpoint too).
struct Fake {
    reads: AtomicUsize,
    at: AtomicUsize,
    left: AtomicUsize,
}

const SOFT: usize = 1 << 30;

const REFUSED: usize = usize::MAX;

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let n = self.reads.fetch_add(1, SeqCst);
        if n != self.at.load(SeqCst) {
            0
        } else if self.left.load(SeqCst) == REFUSED {
            usize::MAX
        } else {
            SOFT.saturating_sub(self.left.load(SeqCst))
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(SOFT)
    }
}

impl Fake {
    /// Read `at` has `left` bytes of room (`usize::MAX` reads: none limited), reads reset.
    fn limit(&self, at: usize, left: usize) {
        self.at.store(at, SeqCst);
        self.left.store(left, SeqCst);
        self.reads.store(0, SeqCst);
    }

    /// Read `at` is refused, reads reset.
    fn refuse(&self, at: usize) {
        self.limit(at, REFUSED);
    }

    /// Nothing limited, reads reset.
    fn unlimited(&self) {
        self.limit(usize::MAX, 0);
    }

    fn reads(&self) -> usize {
        self.reads.load(SeqCst)
    }
}

/// Installs a fresh fake gauge in this test thread's meter.
fn fake() -> &'static Fake {
    let gauge: &'static Fake = Box::leak(Box::new(Fake {
        reads: AtomicUsize::new(0),
        at: AtomicUsize::new(usize::MAX),
        left: AtomicUsize::new(0),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

const PATH: [PathSegment; 1] = [PathSegment::MoveTo(Point { x: 0.0, y: 0.0 })];

fn clip() -> DrawCommand<'static> {
    DrawCommand::PushClip {
        path: &PATH,
        rule: FillRule::NonZero,
        transform: Transform::IDENTITY,
        anti_alias: true,
    }
}

fn fill() -> DrawCommand<'static> {
    DrawCommand::Fill {
        path: &PATH,
        rule: FillRule::NonZero,
        transform: Transform::IDENTITY,
        paint: Paint {
            color: Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            blend: crate::BlendMode::Normal,
            anti_alias: true,
        },
    }
}

/// `n` nested clips, then their pops.
fn nested_clips(n: usize) -> Vec<DrawCommand<'static>> {
    let mut c = vec![clip(); n];
    c.extend(std::iter::repeat_n(DrawCommand::PopClip, n));
    c
}

fn scene(commands: &[DrawCommand<'_>]) -> Result<(), BackendError> {
    check_scene(4, 4, commands, &RasterLimits::default()).map(|_| ())
}

/// The reads of a scene of 9 nested clips, in order: each command's checkpoint (18), and the
/// growths of the clip stack (16-byte entries) at the 1st push (to 4 entries, 64 bytes), the
/// 5th (to 8, 64 more) and the 9th (to 16, 128 more), each right after its command's
/// checkpoint.
const CLIP_READS: usize = 21;

/// Each growth of `check_scene`'s stack needs exactly its bytes of room, and one byte less is
/// the memory limit.
#[test]
fn the_clip_stack_needs_each_growth_exactly() {
    assert_eq!(size_of::<(bool, u64)>(), 16);
    assert!(RasterLimits::default().max_clip_depth >= 9);
    let gauge = fake();
    let commands = nested_clips(9);
    gauge.unlimited();
    assert_eq!(scene(&commands), Ok(()));
    assert_eq!(gauge.reads(), CLIP_READS);
    // Read k of each growth: the 1st command's checkpoint is read 0, its growth read 1; the
    // 5th command's checkpoint is read 5 (4 checkpoints and 1 growth before it), its growth
    // read 6; the 9th's checkpoint read 10, its growth read 11.
    for (read, bytes) in [(1, 64), (6, 64), (11, 128)] {
        gauge.limit(read, bytes);
        assert_eq!(scene(&commands), Ok(()), "read {read} with {bytes} bytes");
        gauge.limit(read, bytes - 1);
        assert_eq!(
            scene(&commands),
            Err(MEMORY),
            "read {read} with {} bytes",
            bytes - 1
        );
        assert_eq!(gauge.reads(), read + 1, "the refusal ends the check");
    }
}

/// The same growths for the layer stack: 9 nested layers (masked and unmasked alike push one
/// 16-byte entry) need 64, 64 and 128 bytes at reads 1, 6 and 11, and one byte less is the
/// memory limit.
#[test]
fn the_layer_stack_needs_each_growth_exactly() {
    assert!(RasterLimits::default().max_layer_depth >= 9);
    let gauge = fake();
    let layer = DrawCommand::PushLayer {
        opacity: 1.0,
        blend: crate::BlendMode::Normal,
        mask: None,
    };
    let mut commands = vec![layer; 9];
    commands.extend(std::iter::repeat_n(DrawCommand::PopLayer, 9));
    gauge.unlimited();
    assert_eq!(scene(&commands), Ok(()));
    assert_eq!(gauge.reads(), CLIP_READS);
    for (read, bytes) in [(1, 64), (6, 64), (11, 128)] {
        gauge.limit(read, bytes);
        assert_eq!(scene(&commands), Ok(()), "read {read} with {bytes} bytes");
        gauge.limit(read, bytes - 1);
        assert_eq!(
            scene(&commands),
            Err(MEMORY),
            "read {read} with {} bytes",
            bytes - 1
        );
        assert_eq!(gauge.reads(), read + 1, "the refusal ends the check");
    }
}

/// Every read of a scene that reaches each site (a clip, a layer, a fill, their pops) refused
/// in turn, alone: the memory limit, ending at that read.
#[test]
fn a_refusal_at_any_read_of_a_scene_is_the_memory_limit() {
    let gauge = fake();
    let layer = DrawCommand::PushLayer {
        opacity: 1.0,
        blend: crate::BlendMode::Normal,
        mask: None,
    };
    let commands = [
        fill(),
        layer.clone(),
        clip(),
        DrawCommand::PopClip,
        DrawCommand::PopLayer,
        layer,
        DrawCommand::PopLayer,
    ];
    gauge.unlimited();
    assert_eq!(scene(&commands), Ok(()));
    // 7 checkpoints and one growth, the first push (the layer).
    let total = gauge.reads();
    assert_eq!(total, 8);
    for k in 0..total {
        gauge.refuse(k);
        assert_eq!(scene(&commands), Err(MEMORY), "read {k}");
        assert_eq!(gauge.reads(), k + 1, "read {k}");
    }
}

/// One checkpoint per command, also for commands that push nothing: 2000 more fills give 2000
/// more reads.
#[test]
fn check_scene_checkpoints_every_command() {
    let gauge = fake();
    let reads = |n: usize| {
        gauge.unlimited();
        assert_eq!(scene(&vec![fill(); n]), Ok(()));
        gauge.reads()
    };
    assert_eq!(reads(2010) - reads(10), 2000);
}

fn stage_output(capacity: usize, len: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(capacity);
    v.resize(len, 7);
    assert_eq!(v.capacity(), capacity);
    v
}

/// `charge_output`'s copy (10 bytes out of a 100-byte buffer) is charged to the meter: with 10
/// bytes of room it is made (capacity 10, 990 of the allowance left); with 9 the meter refuses
/// it, which is handled as a failed allocation (capacity 100 stays charged, 900 left, `Ok`).
#[test]
fn the_output_copy_needs_its_length_exactly() {
    let gauge = fake();
    for (left, capacity, remaining) in [(10, 10, 990), (9, 100, 900)] {
        let mut budget = Limits {
            max_decoded_bytes_per_stream: 1000,
            ..Limits::default()
        }
        .image_input_budget();
        let mut output = stage_output(100, 10);
        gauge.limit(0, left);
        assert_eq!(budget.charge_output(&mut output), Ok(()), "room {left}");
        assert_eq!(
            (output.capacity(), budget.remaining()),
            (capacity, remaining),
            "room {left}"
        );
        assert_eq!(output, vec![7; 10], "room {left}");
        // The admission of the copy, and nothing for its fill (the capacity is already there).
        assert_eq!(gauge.reads(), 1, "room {left}");
    }
}

/// The charge count of each site (specs/core/runtime-memory.md item 1): a scene of 9 nested
/// clips charges 9 pushes, a copy in `charge_output` 2 (the buffer and its fill), a buffer
/// without spare capacity none.
#[test]
fn every_allocation_site_is_a_charge() {
    let count = |f: &mut dyn FnMut()| {
        let before = crate::mem::charges();
        f();
        crate::mem::charges() - before
    };
    assert_eq!(
        count(&mut || assert_eq!(scene(&nested_clips(9)), Ok(()))),
        9
    );
    assert_eq!(count(&mut || assert_eq!(scene(&[fill()]), Ok(()))), 0);
    let mut budget = Limits::default().image_input_budget();
    assert_eq!(
        count(&mut || assert_eq!(budget.charge_output(&mut stage_output(100, 10)), Ok(()))),
        2
    );
    assert_eq!(
        count(&mut || assert_eq!(budget.charge_output(&mut stage_output(10, 10)), Ok(()))),
        0
    );
}
