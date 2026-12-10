// The `cargo xtask mem-lint` fixture (specs/tooling/mem-lint.md): one call per entry of
// xtask/mem-lint/clippy.toml, each in its own function, compiled into both the library and the
// binary target, so the gate must reject each one twice. `allowed` holds calls the gate must
// not reject: the trait methods ADR 0017 §3 can't list and the fallible API `jpdf-mem` uses.
// Each function returns what it built, so nothing is optimised into a different call.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{BufRead, Read};
use std::rc::Rc;
use std::sync::Arc;

pub fn vec_with_capacity(n: usize) -> Vec<u8> {
    Vec::with_capacity(n)
}
pub fn vec_from_elem(n: usize) -> Vec<u8> {
    vec![0; n]
}
pub fn vec_reserve(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.reserve(n);
    v
}
pub fn vec_reserve_exact(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.reserve_exact(n);
    v
}
pub fn vec_resize(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.resize(n, 0);
    v
}
pub fn vec_resize_with(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.resize_with(n, Default::default);
    v
}
pub fn vec_push(mut v: Vec<u8>) -> Vec<u8> {
    v.push(1);
    v
}
pub fn vec_insert(mut v: Vec<u8>) -> Vec<u8> {
    v.insert(0, 1);
    v
}
pub fn vec_extend_from_slice(mut v: Vec<u8>, s: &[u8]) -> Vec<u8> {
    v.extend_from_slice(s);
    v
}
pub fn vec_extend_from_within(mut v: Vec<u8>) -> Vec<u8> {
    v.extend_from_within(..);
    v
}
pub fn vec_append(mut v: Vec<u8>, mut w: Vec<u8>) -> Vec<u8> {
    v.append(&mut w);
    v
}
pub fn vec_splice(mut v: Vec<u8>, s: &[u8]) -> Vec<u8> {
    let n = v.len();
    v.splice(n.., s.iter().copied());
    v
}
pub fn vec_split_off(mut v: Vec<u8>, n: usize) -> Vec<u8> {
    v.split_off(n)
}

pub fn deque_with_capacity(n: usize) -> VecDeque<u8> {
    VecDeque::with_capacity(n)
}
pub fn deque_reserve(mut d: VecDeque<u8>, n: usize) -> VecDeque<u8> {
    d.reserve(n);
    d
}
pub fn deque_reserve_exact(mut d: VecDeque<u8>, n: usize) -> VecDeque<u8> {
    d.reserve_exact(n);
    d
}
pub fn deque_resize(mut d: VecDeque<u8>, n: usize) -> VecDeque<u8> {
    d.resize(n, 0);
    d
}
pub fn deque_resize_with(mut d: VecDeque<u8>, n: usize) -> VecDeque<u8> {
    d.resize_with(n, Default::default);
    d
}
pub fn deque_push_back(mut d: VecDeque<u8>) -> VecDeque<u8> {
    d.push_back(1);
    d
}
pub fn deque_push_front(mut d: VecDeque<u8>) -> VecDeque<u8> {
    d.push_front(1);
    d
}
pub fn deque_insert(mut d: VecDeque<u8>) -> VecDeque<u8> {
    d.insert(0, 1);
    d
}
pub fn deque_append(mut d: VecDeque<u8>, mut e: VecDeque<u8>) -> VecDeque<u8> {
    d.append(&mut e);
    d
}
pub fn deque_split_off(mut d: VecDeque<u8>, n: usize) -> VecDeque<u8> {
    d.split_off(n)
}

pub fn string_with_capacity(n: usize) -> String {
    String::with_capacity(n)
}
pub fn string_reserve(mut s: String, n: usize) -> String {
    s.reserve(n);
    s
}
pub fn string_reserve_exact(mut s: String, n: usize) -> String {
    s.reserve_exact(n);
    s
}
pub fn string_push(mut s: String) -> String {
    s.push('a');
    s
}
pub fn string_push_str(mut s: String, t: &str) -> String {
    s.push_str(t);
    s
}
pub fn string_insert(mut s: String) -> String {
    s.insert(0, 'a');
    s
}
pub fn string_insert_str(mut s: String, t: &str) -> String {
    s.insert_str(0, t);
    s
}
pub fn string_extend_from_within(mut s: String) -> String {
    s.extend_from_within(..);
    s
}
pub fn string_replace_range(mut s: String, t: &str) -> String {
    s.replace_range(0..0, t);
    s
}
pub fn string_split_off(mut s: String, n: usize) -> String {
    s.split_off(n)
}

pub fn hash_map_with_capacity(n: usize) -> HashMap<u8, u8> {
    HashMap::with_capacity(n)
}
pub fn hash_map_with_capacity_and_hasher(n: usize) -> HashMap<u8, u8> {
    HashMap::with_capacity_and_hasher(n, Default::default())
}
pub fn hash_map_reserve(mut m: HashMap<u8, u8>, n: usize) -> HashMap<u8, u8> {
    m.reserve(n);
    m
}
pub fn hash_map_insert(mut m: HashMap<u8, u8>) -> HashMap<u8, u8> {
    m.insert(1, 1);
    m
}
pub fn hash_map_entry(mut m: HashMap<u8, u8>) -> HashMap<u8, u8> {
    m.entry(1).or_insert(1);
    m
}
pub fn hash_set_with_capacity(n: usize) -> HashSet<u8> {
    HashSet::with_capacity(n)
}
pub fn hash_set_with_capacity_and_hasher(n: usize) -> HashSet<u8> {
    HashSet::with_capacity_and_hasher(n, Default::default())
}
pub fn hash_set_reserve(mut s: HashSet<u8>, n: usize) -> HashSet<u8> {
    s.reserve(n);
    s
}
pub fn hash_set_insert(mut s: HashSet<u8>) -> HashSet<u8> {
    s.insert(1);
    s
}
pub fn hash_set_replace(mut s: HashSet<u8>) -> HashSet<u8> {
    s.replace(1);
    s
}

pub fn btree_map_insert(mut m: BTreeMap<u8, u8>) -> BTreeMap<u8, u8> {
    m.insert(1, 1);
    m
}
pub fn btree_map_entry(mut m: BTreeMap<u8, u8>) -> BTreeMap<u8, u8> {
    m.entry(1).or_insert(1);
    m
}
pub fn btree_map_append(mut m: BTreeMap<u8, u8>, mut o: BTreeMap<u8, u8>) -> BTreeMap<u8, u8> {
    m.append(&mut o);
    m
}
pub fn btree_set_insert(mut s: BTreeSet<u8>) -> BTreeSet<u8> {
    s.insert(1);
    s
}
pub fn btree_set_replace(mut s: BTreeSet<u8>) -> BTreeSet<u8> {
    s.replace(1);
    s
}
pub fn btree_set_append(mut s: BTreeSet<u8>, mut o: BTreeSet<u8>) -> BTreeSet<u8> {
    s.append(&mut o);
    s
}

pub fn slice_to_vec(s: &[u8]) -> Vec<u8> {
    s.to_vec()
}
pub fn slice_repeat(s: &[u8], n: usize) -> Vec<u8> {
    s.repeat(n)
}
pub fn slice_concat(s: &[&[u8]]) -> Vec<u8> {
    s.concat()
}
pub fn slice_join(s: &[&str]) -> String {
    s.join(",")
}
pub fn str_repeat(s: &str, n: usize) -> String {
    s.repeat(n)
}

pub fn iterator_collect(n: u8) -> Vec<u8> {
    (0..n).collect()
}
pub fn from_iter(n: u8) -> Vec<u8> {
    Vec::from_iter(0..n)
}
pub fn iterator_unzip(n: u8) -> (Vec<u8>, Vec<u8>) {
    (0..n).map(|i| (i, i)).unzip()
}
pub fn iterator_partition(n: u8) -> (Vec<u8>, Vec<u8>) {
    (0..n).partition(|i| i % 2 == 0)
}

pub fn box_new(n: u8) -> Box<u8> {
    Box::new(n)
}
pub fn arc_new(n: u8) -> Arc<u8> {
    Arc::new(n)
}
pub fn rc_new(n: u8) -> Rc<u8> {
    Rc::new(n)
}
pub fn box_pin(n: u8) -> std::pin::Pin<Box<u8>> {
    Box::pin(n)
}
pub fn box_new_uninit_slice(n: usize) -> Box<[std::mem::MaybeUninit<u8>]> {
    Box::new_uninit_slice(n)
}
pub fn arc_new_uninit_slice(n: usize) -> Arc<[std::mem::MaybeUninit<u8>]> {
    Arc::new_uninit_slice(n)
}
pub fn rc_new_uninit_slice(n: usize) -> Rc<[std::mem::MaybeUninit<u8>]> {
    Rc::new_uninit_slice(n)
}

pub fn fmt_format(n: u8) -> String {
    format!("{n}")
}
pub fn to_string(n: u8) -> String {
    n.to_string()
}

pub fn read_to_end(mut r: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let _ = r.read_to_end(&mut v);
    v
}
pub fn read_to_string(mut r: &[u8]) -> String {
    let mut s = String::new();
    let _ = r.read_to_string(&mut s);
    s
}
pub fn fs_read(p: &str) -> Vec<u8> {
    std::fs::read(p).unwrap_or_default()
}
pub fn fs_read_to_string(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}
pub fn bufread_read_until(mut r: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let _ = r.read_until(b'\n', &mut v);
    v
}
pub fn bufread_read_line(mut r: &[u8]) -> String {
    let mut s = String::new();
    let _ = r.read_line(&mut s);
    s
}

/// Calls the gate must not reject (ADR 0017 §3, "What it can't list", and the fallible API).
pub fn allowed(v: &[u8], s: &str, n: usize) -> (Vec<u8>, String, usize) {
    let mut a: Vec<u8> = Vec::new();
    let _ = a.try_reserve(n);
    let _ = a.try_reserve_exact(n);
    let mut b = Vec::from(v);
    b.extend(v.iter().copied());
    let c = b.clone();
    let mut t = String::new();
    let _ = t.try_reserve(n);
    let u = s.to_owned();
    let w: String = s.into();
    (c, u + &w + &t, v.iter().count())
}
