//! `XrefDocument::parse`, then `resolve` on every object number the xref table could name and
//! on the trailer's `/Root`, in file order and again (re-reads must be safe), and
//! `stream_data` on every stream that resolves.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_syntax::{Limits, ObjRef, XrefDocument};
use libfuzzer_sys::fuzz_target;

/// Object numbers tried per input; fuzz inputs are small, so real tables are shorter.
const MAX_NUM: u32 = 256;

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the engine's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    let file = jpdf_testgen::from_fuzz_chunks(data);
    for bytes in [data, file.as_slice()] {
        let Ok(doc) = XrefDocument::parse(bytes, &Limits::default(), Box::new(jpdf_syntax::NoDecoder)) else {
            continue;
        };
        if let Some(root) = doc.trailer().get(b"Root").and_then(|o| o.as_ref()) {
            let _ = doc.resolve(root);
        }
        for _pass in 0..2 {
            for num in 0..MAX_NUM {
                if let Ok(value) = doc.resolve(ObjRef { num, generation: 0 })
                    && let Some(stream) = value.as_stream()
                {
                    let _ = doc.stream_data(stream);
                }
            }
        }
    }
});
