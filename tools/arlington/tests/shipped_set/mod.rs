//! The shipped set of specs/tooling/arlington.md item 10, classified as the judge classifies
//! workspace members (CONSTITUTION 8, `ops/judge/policy.py`): shared by the graph check in
//! `model.rs` and the compiled check in `shipped_reads.rs`, so both check the same packages.

/// The tools that ship to users, so are product like `crates/` and `bindings/` (CONSTITUTION
/// 8; the judge's `SHIPPED_TOOLS` in `ops/judge/policy.py`, which this list must follow).
pub const SHIPPED_TOOLS: [&str; 1] = ["tools/jpdf-cli"];

/// The workspace directories of tooling (CONSTITUTION 8, the judge's `TOOLING_DIRS` in
/// `ops/judge/policy.py`): a member under one of them is tooling unless it is a
/// [`SHIPPED_TOOLS`] directory. Every other member is product, `apps/` included (#951).
pub const TOOLING_DIRS: [&str; 2] = ["tools", "xtask"];

/// Whether the workspace member at `rel` (its directory relative to the workspace root, `""`
/// for the root itself) is in the shipped set: under a [`SHIPPED_TOOLS`] directory or not
/// under a [`TOOLING_DIRS`] one. A directory matches only itself or one below it
/// (`tools/jpdf-cli2` is not `tools/jpdf-cli`).
pub fn is_shipped(rel: &str) -> bool {
    let under = |d: &str| rel == d || rel.starts_with(&format!("{d}/"));
    SHIPPED_TOOLS.iter().any(|d| under(d)) || !TOOLING_DIRS.iter().any(|d| under(d))
}
