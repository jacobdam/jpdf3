//! Tests of the standard security handler, revisions 2 to 4 (specs/core/security-handler.md,
//! Tests). The vectors come from files qpdf 12.4.2 encrypted (fixtures we created,
//! CONSTITUTION 18); each row's key is qpdf's `--show-encryption-key` output.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use jpdf_backends::OwnCrypto;
use jpdf_syntax::{Dict, ObjRef, Object, Tolerance, Tolerances};
use jpdf_traits::{
    BackendError, Cipher, DecodeLimits, Direction, HashAlgorithm, HashState, Hasher, Padding,
};

use crate::password::candidates;
use crate::secret::{Secret, wipe};
use crate::standard::pad;
use crate::{CryptError, CryptFilter, MAX_ID_BYTES, MAX_PASSWORD_INPUT_BYTES, Unlock, unlock};

mod aesv3;
mod r234_table;
mod r56_table;

/// One qpdf-made file per row: name, `/V`, `/R`, `/Length`, `/CFM` of its `/StdCF` filter
/// (`-` for none), `/EncryptMetadata`, `/O`, `/U` (`_` stands for the 16 bytes qpdf pads
/// revision 3 and 4 values with), the first `/ID` element and the file key. `/P` is -4.
/// `r3l40` and `r3l40t` (user password `user40`, owner password `owner40`, a 5-byte key) are
/// not qpdf's, which writes 40-bit keys with revision 2 only: an independent Python
/// implementation (hashlib MD5, its own RC4) computed them on `r3`'s `/ID`, `r3l40` with
/// Algorithm 3's 50 runs over the whole digest as ISO 32000-2 writes it, `r3l40t` over its first
/// 5 bytes, as qpdf 12.4.2 and mutool 1.28.6 read it (and jpdf, P14). Both engines open both
/// with `user40` to the key below, and only `r3l40t` with `owner40`. `r3l48t` (user `user`, owner `owner`, a
/// 6-byte key, the engines' reading) is the second reviewer's (PR #882 S1.3), reproduced by the
/// same Python. `r3bytes` is qpdf's with `--password-mode=bytes`: its passwords are the UTF-8
/// bytes of `é` (user) and `ö` (owner), so only candidate (b) opens it. `r3idlong` (user
/// `user`, owner `owner`) is the Python's with a 1024-byte first `/ID` element (`long` below).
const VECTORS: &str = "\
r2 1 2 40 - true ba43e2793cd46231a3a14cff75b818d8b70b0bfc1610910daab5aa22dd763b39 7b84121201f7c222e5de0f7c070bf0c63d528361ccc487daed8e92b8e7af6cba fda852d950af7ae36550769e0c184930 e82cc613a7
r3 2 3 128 - true 30f43e8562441bf23f658f89d105b22fb7bf367d02d04964998ceff7c6982d72 34957f9d5aa16d3f1f001a5765939c33_ d52a70c166e0d6d545bc784ac6806db8 25a68c6a96eab824a75f5c6f85bef147
r4rc4 4 4 128 V2 true 4f1c98a5b8ad69da8e1c145805509469435e9ecd49648a516148f38ac6e699e0 193fcdcb0e8842225b1e6be9c1caa5e0_ 4b589016ef2f3e8404bfb43eeafa40d4 366949c0efd969a55a119953836b1e97
r4aes 4 4 128 AESV2 true 2cafd27726c3e44903891e0d9bb1b45b0edd928fc12cea949d5d7ef444c5662f b56e46f37dfd3b3c56708b4c56013efe_ 3870e9e57bf850b7e1187cc7ebd40efc 94fb2cd7b506c67544936785ad86731e
r4meta 4 4 128 AESV2 false 0ae7640a19a6aaa76f62e68eca1b57c3180c0b23d7b8b6798ebd82d933bbcd93 712f89261483cb1cb32fd87a7f817402_ c24df7d0e033e44853ea8521f0e200fc 88ef2205a8faee1d413a4be6ef3bcceb
r3empty 2 3 128 - true 07c0943251ffee04172a9cc0ae9d24935468c88d11ce5dc950fffa6ce2d72191 01b1e2f71670a0ccd9507de98384c971_ 4816e069f67bcbd4cc8bbce686d08ba3 2a66582320fc74928b1befe2890f4ad2
r3pdfdoc 2 3 128 - true d1e184fec6d3820e1827be567ad6109c206e28b9c717071f944c84868fdc4f83 ecdccf53809266220fcd66bb28ec7e43_ b18776eabf66bcf85afca24d5061b6f7 f055ff396364179a52e95ab500a14cc4
r3utf8 2 3 128 - true f151fea5115ce521ab261486878a0f904206e4e5fa9ea65ea3c5c96a1bf85741 3dac18dadd677f440afa6d247437840f_ a417b244d64ad4b42427d226472550d7 e08e98b1f0ea3f63a8b13677536acbac
r3l40 2 3 40 - true ab4fb95ae55c977e2be0a839c269456413f053d1cffaf6b864c83e0ac2e15ee7 45415d1df6b5bbc056860aa718415aea00000000000000000000000000000000 d52a70c166e0d6d545bc784ac6806db8 731cfa4b81
r3l40t 2 3 40 - true 47c9194f76a481df906d59da48ee08642b43821d49bdf94d8577c5185e219c2a 58c901e626b99f9e8a67eacee131dbb600000000000000000000000000000000 d52a70c166e0d6d545bc784ac6806db8 416f61a927
r3l48t 2 3 48 - true ef173807971da4489decb7bad5a6512e87424b275d1c6372b36299734715ba56 057d6182064c0834c2539e63fd5c365600000000000000000000000000000000 000102030405060708090a0b0c0d0e0f 88ca3a9fc957
r3bytes 2 3 128 - true 2f6566e9cd869f42d6f08706fb4924e738d2ddc57fdca661f90935c4d1256b75 2bef54c70a7fdf10fcf2b0660ef8d3ab_ 4eee028c5c3a232880324c44bf5ff84d dfd7d24e0afde35f7652a3adfa202150
r3idlong 2 3 128 - true 0ba3835f88f90388e74e54584125ce142be0de24c6b0d37746e075b891756671 a75bd2a8041e4f4d3c52c8f413d2103100000000000000000000000000000000 long 43b24b0965363c5db04f792044616d43";

const UPAD: &str = "0021446990b9e4114071a4d9104984c1";

/// `s` as bytes, two hex digits each; an odd count or a non-hex digit panics, so a fixture
/// can't lose its last digit and shrink by a byte unseen (#971).
fn hex(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2), "odd hex digit count: {s}");
    assert!(s.bytes().all(|b| b.is_ascii_hexdigit()), "not hex: {s}");
    (0..s.len())
        .step_by(2)
        .map(|i| {
            match s
                .get(i..i.saturating_add(2))
                .map(|b| u8::from_str_radix(b, 16))
            {
                Some(Ok(b)) => b,
                _ => panic!("not hex: {s}"),
            }
        })
        .collect()
}

fn key(k: &str) -> Vec<u8> {
    k.as_bytes().to_vec()
}

/// A vector's encryption dictionary, its first `/ID` element and its file key.
fn vector(file: &str) -> (Dict, Vec<u8>, Vec<u8>) {
    let Some(f) = VECTORS
        .lines()
        .map(|l| l.split(' ').collect::<Vec<_>>())
        .find(|f| f[0] == file)
    else {
        panic!("{file}")
    };
    let mut d = vec![
        (key("Filter"), Object::Name(key("Standard"))),
        (key("V"), Object::Integer(f[1].parse().unwrap_or(0))),
        (key("R"), Object::Integer(f[2].parse().unwrap_or(0))),
        (key("Length"), Object::Integer(f[3].parse().unwrap_or(0))),
        (key("O"), Object::String(hex(f[6]))),
        (key("U"), Object::String(hex(&f[7].replace('_', UPAD)))),
        (key("P"), Object::Integer(-4)),
    ];
    if f[4] != "-" {
        d.push((key("CF"), value(&format!("cf:CFM=/{},Length=16", f[4]))));
        d.push((key("StmF"), Object::Name(key("StdCF"))));
        d.push((key("StrF"), Object::Name(key("StdCF"))));
    }
    if f[5] == "false" {
        d.push((key("EncryptMetadata"), Object::Bool(false)));
    }
    let id = if f[8] == "long" { long_id() } else { hex(f[8]) };
    (Dict(d), id, hex(f[9]))
}

/// `r3idlong`'s first `/ID` element: 1024 bytes, byte i is (i + i / 256) mod 256, so its four
/// 256-byte chunks differ.
fn long_id() -> Vec<u8> {
    (0..1024u32)
        .filter_map(|i| u8::try_from(i.wrapping_add(i / 256) % 256).ok())
        .collect()
}

/// A test value: `/Name`, an integer, `1.5`, `true`, `R` (a reference), `s:hex`, or
/// `cf:K=v,…`, a `/CF` dictionary whose one filter `/StdCF` has those entries (`cfx`: whose
/// `/StdCF` is the integer 1).
fn value(t: &str) -> Object {
    if let Some(n) = t.strip_prefix('/') {
        Object::Name(key(n))
    } else if let Some(h) = t.strip_prefix("s:") {
        Object::String(hex(h))
    } else if let Some(entries) = t.strip_prefix("cf:") {
        let e = entries
            .split(',')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (key(k), value(v)));
        let std_cf = Object::Dict(Dict(e.collect()));
        Object::Dict(Dict(vec![(key("StdCF"), std_cf)]))
    } else if t == "cf2" {
        let text = value("cf:CFM=/AESV2,Length=16");
        let stream = value("cf:CFM=/V2");
        let entry = |o: Object| match o {
            Object::Dict(Dict(mut e)) => e.remove(0).1,
            o => o,
        };
        Object::Dict(Dict(vec![
            (key("TextCF"), entry(text)),
            (key("StreamCF"), entry(stream)),
        ]))
    } else if t == "cfx" {
        Object::Dict(Dict(vec![(key("StdCF"), Object::Integer(1))]))
    } else if t == "R" {
        Object::Ref(ObjRef {
            num: 9,
            generation: 0,
        })
    } else if let Ok(b) = t.parse::<bool>() {
        Object::Bool(b)
    } else if let Ok(i) = t.parse::<i64>() {
        Object::Integer(i)
    } else if let Ok(r) = t.parse::<f64>() {
        Object::Real(r)
    } else {
        panic!("{t}")
    }
}

/// `file`'s dictionary with `edits` applied: `Key value` sets an entry, `Key -` removes it.
fn edited(file: &str, edits: &str) -> (Dict, Vec<u8>) {
    let (mut d, id, _) = vector(file);
    for e in edits.split(';').filter(|e| !e.is_empty()) {
        let Some((k, v)) = e.trim().split_once(' ') else {
            panic!("{e}")
        };
        d.0.retain(|(dk, _)| dk.as_slice() != k.as_bytes());
        if v != "-" {
            d.0.push((key(k), value(v)));
        }
    }
    (d, id)
}

/// An expected error: `pw` (IncorrectPassword), `M:text` (Malformed), `U:text`
/// (Unsupported).
fn error(want: &str) -> CryptError {
    match want.split_once(':') {
        Some(("M", s)) => CryptError::Malformed(Box::leak(s.to_string().into_boxed_str())),
        Some(("U", s)) => CryptError::Unsupported(Box::leak(s.to_string().into_boxed_str())),
        _ if want == "pw" => CryptError::IncorrectPassword,
        _ => panic!("{want}"),
    }
}

/// Counts MD5 runs and RC4 passes around `OwnCrypto`, and refuses an RC4 call whose output
/// cap isn't 32; `short_md5` makes MD5 return 15 bytes, `long_rc4` and `short_rc4` make RC4
/// return one byte more or less than its input (on calls with `rc4_len` input bytes only, when
/// set), `fail_rc4` makes RC4 fail. The same for SHA-2 runs and AES calls (`aesv3` tests):
/// an AES call is refused unless its cap is 16 for 16 input bytes (`/Perms`), 32 for 32
/// (`/UE`, `/OE`) and 15 296 otherwise (ADR 0022 point 11's K1 bound, written here as a
/// literal). `fail_aes` honours `aes_len` too. `sha_lens` records the bytes each SHA-2 run
/// hashed, in order.
#[derive(Default)]
struct Counting {
    md5: Cell<u32>,
    rc4: Cell<u32>,
    short_md5: bool,
    long_rc4: bool,
    short_rc4: bool,
    /// When not 0, `long_rc4` and `short_rc4` change only the calls with this input length.
    rc4_len: usize,
    fail_rc4: bool,
    sha: Cell<u32>,
    aes: Cell<u32>,
    short_sha: bool,
    long_aes: bool,
    short_aes: bool,
    /// When not 0, `long_aes` and `short_aes` change only the calls with this input length.
    aes_len: usize,
    fail_aes: bool,
    sha_lens: Rc<RefCell<Vec<usize>>>,
    /// The key and the data of the AES call `fail_aes` failed.
    failed: RefCell<Option<(Vec<u8>, Vec<u8>)>>,
}

/// A SHA-2 state that records how many bytes it hashed.
struct Recording(Box<dyn HashState>, usize, Rc<RefCell<Vec<usize>>>);

impl HashState for Recording {
    fn update(&mut self, data: &[u8]) {
        self.1 = self.1.saturating_add(data.len());
        self.0.update(data);
    }

    fn finish(self: Box<Self>) -> Vec<u8> {
        self.2.borrow_mut().push(self.1);
        self.0.finish()
    }
}

struct Short(Box<dyn HashState>);

impl HashState for Short {
    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    fn finish(self: Box<Self>) -> Vec<u8> {
        let mut d = self.0.finish();
        d.pop();
        d
    }
}

impl Hasher for Counting {
    fn start(&self, algorithm: HashAlgorithm) -> Result<Box<dyn HashState>, BackendError> {
        let md5 = algorithm == HashAlgorithm::Md5;
        let count = if md5 { &self.md5 } else { &self.sha };
        count.set(count.get().saturating_add(1));
        let mut state = OwnCrypto.start(algorithm)?;
        if !md5 {
            state = Box::new(Recording(state, 0, Rc::clone(&self.sha_lens)));
        }
        Ok(if (md5 && self.short_md5) || (!md5 && self.short_sha) {
            Box::new(Short(state))
        } else {
            state
        })
    }
}

impl Cipher for Counting {
    fn rc4(&self, key: &[u8], data: &[u8], limits: &DecodeLimits) -> Result<Vec<u8>, BackendError> {
        self.rc4.set(self.rc4.get().saturating_add(1));
        // Every RC4 call of the handler is given a 32-byte output cap.
        if limits.max_output_bytes != 32 {
            return Err(BackendError::InvalidArgument("test: RC4 cap not 32"));
        }
        if self.fail_rc4 {
            return Err(BackendError::Malformed("test backend"));
        }
        let mut out = OwnCrypto.rc4(key, data, limits)?;
        let here = self.rc4_len == 0 || self.rc4_len == data.len();
        if self.long_rc4 && here {
            out.push(0);
        }
        if self.short_rc4 && here {
            out.pop();
        }
        Ok(out)
    }

    fn aes_cbc(
        &self,
        direction: Direction,
        key: &[u8],
        iv: &[u8; 16],
        data: &[u8],
        padding: Padding,
        limits: &DecodeLimits,
    ) -> Result<Vec<u8>, BackendError> {
        self.aes.set(self.aes.get().saturating_add(1));
        let cap = match data.len() {
            16 | 32 => data.len(),
            _ => 15_296,
        };
        if limits.max_output_bytes != cap {
            return Err(BackendError::InvalidArgument("test: AES cap"));
        }
        let here = self.aes_len == 0 || self.aes_len == data.len();
        if self.fail_aes && here {
            *self.failed.borrow_mut() = Some((key.to_vec(), data.to_vec()));
            // With `aes_len` set, the text names the length of the call that failed.
            return Err(BackendError::Malformed(match (self.aes_len, data.len()) {
                (0, _) => "test backend",
                (_, 16) => "test backend, a 16-byte call",
                (_, 32) => "test backend, a 32-byte call",
                _ => "test backend, a longer call",
            }));
        }
        let mut out = OwnCrypto.aes_cbc(direction, key, iv, data, padding, limits)?;
        if self.long_aes && here {
            out.push(0);
        }
        if self.short_aes && here {
            out.pop();
        }
        Ok(out)
    }
}

/// The result of an unlock and its (MD5, RC4) counts.
type Outcome = (Result<(Unlock, Vec<u8>), CryptError>, (u32, u32));

fn run_on(d: &Dict, id: &[u8], password: Option<&str>) -> Outcome {
    let c = Counting::default();
    let r = unlock(d, id, password, &c, &c).map(|h| (h.unlocked_by(), h.file_key().to_vec()));
    (r, (c.md5.get(), c.rc4.get()))
}

fn run(file: &str, password: Option<&str>) -> Outcome {
    let (d, id, _) = vector(file);
    run_on(&d, &id, password)
}

/// Every vector unlocks with its user and its owner password to qpdf's key, and the work pins which
/// candidate and which check unlocked it: a user check is 1 + 50 + 1 MD5 runs and 20 RC4 passes for
/// revisions 3 and 4 (1 and 1 for revision 2); an owner check is 51 MD5 runs and 20 RC4 passes (1
/// and 1) followed by a user check. Columns: file, password (`~` for none), who, MD5, RC4.
#[test]
fn qpdf_vectors_unlock_with_the_user_and_the_owner_password() {
    let cases = "\
        r2 user2 User 1 1; r2 owner2 Owner 3 3; r3 user3 User 52 20; r3 owner3 Owner 155 60;\
        r4rc4 user4 User 52 20; r4rc4 owner4 Owner 155 60; r4aes user4a User 52 20;\
        r4aes owner4a Owner 155 60; r4meta user4m User 52 20; r4meta owner4m Owner 155 60;\
        r3empty ~ User 52 20; r3empty owner3e Owner 155 60; r3pdfdoc €•Šé User 52 20;\
        r3pdfdoc Œwner Owner 207 80; r3utf8 日本 User 52 20; r3utf8 ö Owner 207 80;\
        r3l40 user40 User 52 20; r3l40t user40 User 52 20; r3l40t owner40 Owner 155 60;\
        r3l48t user User 52 20; r3l48t owner Owner 155 60;\
        r3bytes é User 104 40; r3bytes ö Owner 310 120; r3idlong user User 52 20;\
        r3idlong owner Owner 155 60";
    // €•Šé: candidate (a), PDFDocEncoding A0 80 97 E9, unlocks first. Œwner and ö have two
    // candidates: both user checks fail, then (a) unlocks as owner. 日本 has no (a). r3bytes
    // opens with (b) only: é after (a) fails as user; ö after both user checks and (a) as
    // owner. A short key's owner check reads Algorithm 3 as the engines do (r3l40t, r3l48t).
    for case in cases.split(';') {
        let f: Vec<&str> = case.split_whitespace().collect();
        let pw = (f[1] != "~").then_some(f[1]);
        let who = if f[2] == "User" {
            Unlock::User
        } else {
            Unlock::Owner
        };
        let work = (f[3].parse().unwrap_or(0), f[4].parse().unwrap_or(0));
        assert_eq!(run(f[0], pw), (Ok((who, vector(f[0]).2)), work), "{case}");
    }
    assert_eq!(run("r3empty", Some("")), run("r3empty", None));
}

/// A wrong password is `IncorrectPassword`, no password `PasswordRequired`, after exactly the
/// bounded work: two user checks and two owner checks when the text has two candidates.
#[test]
fn a_wrong_or_missing_password_fails_after_the_bounded_work() {
    let wrong = Err(CryptError::IncorrectPassword);
    assert_eq!(run("r2", Some("nope")), (wrong.clone(), (3, 3)));
    assert_eq!(run("r3", Some("nope")), (wrong.clone(), (155, 60)));
    assert_eq!(run("r3", Some("é")), (wrong.clone(), (310, 120)));
    assert_eq!(run("r3", Some("")), (wrong.clone(), (155, 60)));
    let required = Err(CryptError::PasswordRequired);
    assert_eq!(run("r3", None), (required.clone(), (155, 60)));
    assert_eq!(run("r4aes", None), (required, (155, 60)));
    // A key shorter than 16 bytes: the same work as a 16-byte key, since each owner check runs
    // one reading of Algorithm 3 step c, the engines' (specs/core/security-handler.md item 7).
    assert_eq!(run("r3l40", Some("nope")), (wrong.clone(), (155, 60)));
    assert_eq!(run("r3l40", Some("é")), (wrong.clone(), (310, 120)));
    // r3l40's /O was computed with ISO's whole-digest reading of Algorithm 3, which the engines
    // and jpdf don't read: its owner password doesn't open it (its user password does).
    assert_eq!(run("r3l40", Some("owner40")), (wrong, (155, 60)));
}

/// The password input bound: 1024 bytes are checked, 1025 fail before any work; bytes count,
/// not characters.
#[test]
fn password_input_boundary() {
    let at = "a".repeat(MAX_PASSWORD_INPUT_BYTES);
    let past = "a".repeat(MAX_PASSWORD_INPUT_BYTES + 1);
    assert_eq!(
        run("r3", Some(&at)),
        (Err(CryptError::IncorrectPassword), (155, 60))
    );
    assert_eq!(
        run("r3", Some(&past)),
        (Err(CryptError::PasswordInputTooLong), (0, 0))
    );
    assert!(matches!(candidates(Some(&"é".repeat(512))), Ok(c) if c.iter().count() == 2));
    let past = format!("{}a", "é".repeat(512));
    assert!(matches!(
        candidates(Some(&past)),
        Err(CryptError::PasswordInputTooLong)
    ));
}

/// The first `/ID` element: 1024 bytes are hashed, 1025 are `Malformed` before any work.
#[test]
fn id_boundary() {
    assert_eq!(MAX_ID_BYTES, 1024);
    let (d, mut id, key) = vector("r3idlong");
    assert_eq!(id.len(), 1024);
    assert_eq!(
        run_on(&d, &id, Some("user")),
        (Ok((Unlock::User, key)), (52, 20))
    );
    // Every byte is hashed: the last one changed, the key no longer matches.
    if let Some(last) = id.last_mut() {
        *last ^= 1;
    }
    let wrong = (Err(CryptError::IncorrectPassword), (155, 60));
    assert_eq!(run_on(&d, &id, Some("user")), wrong);
    let past = run_on(&d, &[0; 1025], Some("user"));
    let m = CryptError::Malformed("first /ID element longer than 1024 bytes");
    assert_eq!(past, (Err(m), (0, 0)));
}

/// Spec item 2's order: the password length, then the dictionary, then the `/ID` length.
#[test]
fn the_first_failure_in_order_is_the_result() {
    let (bad_dict, _) = edited("r3", "O -");
    let long_pw = "a".repeat(MAX_PASSWORD_INPUT_BYTES + 1);
    let r = run_on(&bad_dict, &[0; MAX_ID_BYTES + 1], Some(&long_pw));
    assert_eq!(r, (Err(CryptError::PasswordInputTooLong), (0, 0)));
    let r = run_on(&bad_dict, &[0; MAX_ID_BYTES + 1], Some("user3"));
    assert_eq!(r, (Err(CryptError::Malformed("/O missing")), (0, 0)));
}

/// The entry bounds checked before any lookup: the encryption dictionary, its `/CF` and the
/// `/CF` entry a filter names have at most 64 entries, and a filter name at most 127 bytes.
#[test]
fn dictionary_entry_bounds() {
    let pad_to = |d: &mut Dict, n: usize| {
        let mut i = 0;
        while d.0.len() < n {
            d.0.push((format!("X{i}").into_bytes(), Object::Integer(0)));
            i += 1;
        }
    };
    let over = Err(CryptError::Malformed(
        "dictionary with more than 64 entries",
    ));
    let open = |d: &Dict, id: &[u8]| {
        unlock(d, id, Some("user4"), &OwnCrypto, &OwnCrypto).map(|h| h.unlocked_by())
    };
    for n in [64, 65] {
        let want = if n == 64 {
            Ok(Unlock::User)
        } else {
            over.clone()
        };
        let (mut d, id, _) = vector("r4rc4");
        pad_to(&mut d, n);
        assert_eq!(open(&d, &id), want, "encryption dictionary {n}");
        // /CF: /StdCF plus padding.
        let (mut d, id, _) = vector("r4rc4");
        if let Some((_, Object::Dict(cf))) = d.0.iter_mut().find(|(k, _)| k.as_slice() == b"CF") {
            pad_to(cf, n);
        }
        assert_eq!(open(&d, &id), want, "/CF {n}");
        // The /StdCF entry: /CFM, /Length plus padding.
        let (mut d, id, _) = vector("r4rc4");
        if let Some((_, Object::Dict(cf))) = d.0.iter_mut().find(|(k, _)| k.as_slice() == b"CF")
            && let Some((_, Object::Dict(e))) = cf.0.first_mut()
        {
            pad_to(e, n);
        }
        assert_eq!(open(&d, &id), want, "/StdCF {n}");
    }
    // The bound comes before any lookup: past it, a dictionary that a lookup would also refuse
    // gives the bound's error, not the lookup's.
    let (mut d, id, _) = vector("r4rc4");
    d.0.retain(|(k, _)| k.as_slice() != b"Filter");
    pad_to(&mut d, 65);
    let lookups = || crate::dict::LOOKUPS.with(|n| n.get());
    let before = lookups();
    assert_eq!(open(&d, &id), over, "65 entries, no /Filter");
    assert_eq!(
        lookups().wrapping_sub(before),
        0,
        "a lookup before the bound"
    );
    let (mut d, id, _) = vector("r4rc4");
    if let Some((_, cf)) = d.0.iter_mut().find(|(k, _)| k.as_slice() == b"CF") {
        let mut empty = Dict(Vec::new());
        pad_to(&mut empty, 65);
        *cf = Object::Dict(empty);
    }
    let before = lookups();
    assert_eq!(open(&d, &id), over, "65-entry /CF without /StdCF");
    // The lookups before /CF's bound: /Filter, /V, /R, /P, /O, /U, /EncryptMetadata, /StmF and
    // /CF itself; none in /CF.
    assert_eq!(lookups().wrapping_sub(before), 9, "a lookup in /CF");
    let (mut d, id, _) = vector("r4rc4");
    if let Some((_, Object::Dict(cf))) = d.0.iter_mut().find(|(k, _)| k.as_slice() == b"CF")
        && let Some((_, Object::Dict(e))) = cf.0.first_mut()
    {
        e.0.retain(|(k, _)| k.as_slice() != b"CFM");
        e.0.push((key("CFM"), Object::Name(key("Bad"))));
        pad_to(e, 65);
    }
    let before = lookups();
    assert_eq!(open(&d, &id), over, "65-entry /StdCF with /CFM /Bad");
    // The same 9, then the lookup of /StdCF in /CF; none in /StdCF.
    assert_eq!(lookups().wrapping_sub(before), 10, "a lookup in /StdCF");
    for (len, want) in [
        (127, CryptError::Malformed("crypt filter not in /CF")),
        (
            128,
            CryptError::Malformed("crypt filter name longer than 127 bytes"),
        ),
    ] {
        let (d, id) = edited("r4rc4", &format!("StmF /{}", "N".repeat(len)));
        assert_eq!(open(&d, &id), Err(want), "{len}");
    }
}

/// Edits of one vector's dictionary and what `unlock` with its user password gives: `ok`
/// (unlocked by the user password), `pw` (a valid dictionary this password doesn't open,
/// since the key changed), or the error. Each bound has its value at the bound and past it.
const EDITS: &str = "\
r3 | O s:30f43e8562441bf23f658f89d105b22fb7bf367d02d04964998ceff7c6982d72 => ok
r3 | O s:30f43e8562441bf23f658f89d105b22fb7bf367d02d04964998ceff7c6982d => M:/O not 32 bytes
r3 | O s:30f43e8562441bf23f658f89d105b22fb7bf367d02d04964998ceff7c6982d7200 => M:/O not 32 bytes
r3 | O - => M:/O missing
r3 | U s:34957f9d5aa16d3f1f001a5765939c330021446990b9e4114071a4d9104984c100 => M:/U not 32 bytes
r3 | U s:34957f9d5aa16d3f1f001a5765939c330021446990b9e4114071a4d9104984 => ok
r3 | U s:34957f9d5aa16d3f1f001a5765939c330021446990b9e4114071a4d91049 => ok
r3 | U s:34957f9d5aa16d3f1f001a5765939c33 => ok
r3 | U s:34957f9d5aa16d3f1f001a5765939c => M:/U not 32 bytes
r4rc4 | U s:193fcdcb0e8842225b1e6be9c1caa5e0 => ok
r4rc4 | U s:193fcdcb0e8842225b1e6be9c1caa5 => M:/U not 32 bytes
r2 | U s:7b84121201f7c222e5de0f7c070bf0c63d528361ccc487daed8e92b8e7af6c => M:/U not 32 bytes
r3 | U - => M:/U missing
r3 | U 1 => M:/U not 32 bytes
r3 | Length 40 => pw
r3 | Length 48 => pw
r3 | Length 120 => pw
r3 | Length - => pw
r3 | Length 32 => M:/Length not a multiple of 8 from 40 to 128
r3 | Length 41 => M:/Length not a multiple of 8 from 40 to 128
r3 | Length 127 => M:/Length not a multiple of 8 from 40 to 128
r3 | Length 136 => M:/Length not a multiple of 8 from 40 to 128
r3 | Length -128 => M:/Length not a multiple of 8 from 40 to 128
r3 | Length 128.0 => M:an integer entry is not an integer
r3 | Filter - => M:/Filter missing
r3 | Filter /Adobe.PubSec => U:security handler other than /Standard
r3 | Filter s:00 => M:/Filter is not a name
r3 | R - => M:/R missing
r3 | R 7 => U:security handler revision above 6
r3 | R 2 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | R 4 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | R -1 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V - => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V 0 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V 3 => U:/V 3 (unpublished algorithm)
r3 | V 1 => pw
r3 | V 4 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V 5 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V 6 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | V 5; R 5 => M:/U not 48 bytes or more
r3 | V 5; R 6 => M:/U not 48 bytes or more
r2 | V 1; R 3 => pw
r2 | V 2; R 2 => M:/V and /R are not a pair ISO 32000-2 defines
r3 | P - => M:/P missing
r3 | P 4294967292 => ok
r3 | P 2147483647 => pw
r3 | P 2147483648 => pw
r3 | P 8589934588 => ok
r3 | P -4294967300 => ok
r3 | P 4294967296 => pw
r3 | P -2147483649 => pw
r3 | P 1.5 => M:an integer entry is not an integer
r3 | P -2147483648 => pw
r3 | P 4294967295 => pw
r3 | P R => U:indirect value in the encryption dictionary
r3 | O R => U:indirect value in the encryption dictionary
r3 | EncryptMetadata false => ok
r3 | EncryptMetadata 0 => ok
r4rc4 | EncryptMetadata true => ok
r4rc4 | EncryptMetadata false => pw
r4rc4 | EncryptMetadata /false => M:/EncryptMetadata is not a boolean
r4rc4 | Length 40 => ok
r4rc4 | Length - => ok
r4rc4 | StmF /Other => M:crypt filter not in /CF
r4rc4 | StmF s:00 => M:/StmF, /StrF or /EFF is not a name
r4rc4 | StrF R => U:indirect value in the encryption dictionary
r4rc4 | StrF /Missing => M:crypt filter not in /CF
r4rc4 | EFF /Other => M:crypt filter not in /CF
r4rc4 | EFF s:00 => M:/StmF, /StrF or /EFF is not a name
r4rc4 | CF - => M:crypt filter not in /CF
r4rc4 | CF 1 => M:/CF is not a dictionary
r4rc4 | CF cfx => M:a /CF entry is not a dictionary
r4rc4 | CF cf:CFM=/AESV3 => M:/CFM not /None, /V2 or /AESV2 for /V 4
r4rc4 | CF cf:CFM=2 => M:/CFM is not a name
r4rc4 | CF cf:CFM=/V2,Length=5 => U:crypt filter /Length not in the engine table
r4rc4 | CF cf:CFM=/V2,Length=17 => U:crypt filter /Length not in the engine table
r4rc4 | CF cf:CFM=/V2,Length=1.5 => U:crypt filter /Length not in the engine table
r4rc4 | CF cf:CFM=/V2,Length=128 => ok
r4rc4 | CF cf:CFM=/V2,Length=/16 => ok
r4rc4 | CF cf:CFM=/V2,Length=R => U:indirect value in the encryption dictionary
r4rc4 | CF cf:CFM=/V2 => ok";

#[test]
fn dictionary_edits() {
    let mut n = 0;
    for line in EDITS.lines() {
        let Some((file, rest)) = line.split_once(" | ") else {
            panic!("{line}")
        };
        let Some((edits, want)) = rest.split_once(" => ") else {
            panic!("{line}")
        };
        let (d, id) = edited(file, edits);
        let pw = vector_password(file);
        let got = unlock(&d, &id, Some(pw), &OwnCrypto, &OwnCrypto).map(|h| h.unlocked_by());
        let want = if want == "ok" {
            Ok(Unlock::User)
        } else {
            Err(error(want))
        };
        assert_eq!(got, want, "{line}");
        n += 1;
    }
    assert_eq!(n, 81);
}

fn vector_password(file: &str) -> &'static str {
    match file {
        "r2" => "user2",
        "r3" => "user3",
        _ => "user4",
    }
}

/// `/P`: every integer spelling of the probe table in specs/core/security-handler.md item 7
/// (`r234_table`'s `/P` rows, which also unlock each with its own key) gives the low 32 bits its
/// jpdf column names, and a spelling outside the signed 32-bit range (`t`) reports its
/// tolerance (specs/core/recovery.md).
#[test]
fn permissions_are_the_low_32_bits() {
    let table = "-4:fffffffc 4294967292:fffffffc:t 2147483647:7fffffff \
        2147483648:80000000:t 4294967295:ffffffff:t -2147483648:80000000 \
        -2147483649:7fffffff:t 4294967296:00000000:t 8589934588:fffffffc:t \
        -4294967300:fffffffc:t 1:00000001 9223372036854775807:ffffffff:t \
        -9223372036854775808:00000000:t";
    for row in table.split_whitespace() {
        let mut fields = row.split(':');
        let (Some(p), Some(bits)) = (fields.next(), fields.next()) else {
            panic!("{row}")
        };
        let kinds = match fields.next() {
            Some("t") => Tolerances::of(&[Tolerance::PermissionsOutOfRange]),
            _ => Tolerances::NONE,
        };
        let (d, _) = edited("r3", &format!("P {p}"));
        let got = crate::dict::parse(&d).map(|s| (s.permissions, s.tolerances));
        let Ok(bits) = u32::from_str_radix(bits, 16) else {
            panic!("{row}")
        };
        assert_eq!(got, Ok((bits, kinds)), "{p}");
    }
}

/// `/V 4`: the filters `/StrF`, `/StmF` and `/EFF` choose, in that order, and their defaults.
#[test]
fn version_4_crypt_filters() {
    let (rc4, aes, id) = (CryptFilter::Rc4, CryptFilter::AesV2, CryptFilter::Identity);
    let cases = [
        ("", [rc4, rc4, rc4]),
        ("EFF /Identity", [rc4, rc4, id]),
        ("StrF /Identity", [id, rc4, rc4]),
        ("StrF -", [id, rc4, rc4]),
        ("StmF -", [rc4, id, id]),
        ("StmF -; EFF /StdCF", [rc4, id, rc4]),
        ("CF cf:CFM=/AESV2", [aes, aes, aes]),
        ("CF cf:CFM=/None,Length=5", [id, id, id]),
        ("CF cf:", [id, id, id]),
        ("CF cf2; StrF /TextCF; StmF /StreamCF", [aes, rc4, rc4]),
        (
            "CF cf2; StrF /TextCF; StmF /StreamCF; EFF /TextCF",
            [aes, rc4, aes],
        ),
        ("CF cf2; StrF /StreamCF; StmF /TextCF", [rc4, aes, aes]),
        (
            "CF cf2; StrF /Identity; StmF /StreamCF; EFF /TextCF",
            [id, rc4, aes],
        ),
    ];
    for (edits, want) in cases {
        let (d, i) = edited("r4rc4", edits);
        let h = unlock(&d, &i, Some("user4"), &OwnCrypto, &OwnCrypto);
        let got = h.map(|h| {
            let s = h.scheme();
            [s.strings, s.streams, s.embedded_files]
        });
        assert_eq!(got, Ok(want), "{edits}");
    }
}

/// A backend that returns a digest or an RC4 output of the wrong length is a `Backend` error.
#[test]
fn a_backend_returning_the_wrong_length_is_an_error() {
    // r3's user check makes RC4 calls of 16 bytes, its owner check of 32 (on /O, after a
    // failed user check), r2's of 32.
    for (file, pw, short_md5, long_rc4, short_rc4, rc4_len, what) in [
        ("r3", "user3", true, false, false, 0, "MD5 digest length"),
        ("r3", "user3", false, true, false, 0, "RC4 output length"),
        ("r3", "user3", false, false, true, 0, "RC4 output length"),
        ("r3", "owner3", false, true, false, 32, "RC4 output length"),
        ("r3", "owner3", false, false, true, 32, "RC4 output length"),
        ("r2", "user2", false, true, false, 0, "RC4 output length"),
        ("r2", "user2", false, false, true, 0, "RC4 output length"),
    ] {
        let (d, id, _) = vector(file);
        let c = Counting {
            short_md5,
            long_rc4,
            short_rc4,
            rc4_len,
            ..Counting::default()
        };
        let got = unlock(&d, &id, Some(pw), &c, &c).map(|h| h.unlocked_by());
        assert_eq!(
            got,
            Err(CryptError::Backend(BackendError::InvalidArgument(what)))
        );
    }
}

/// Candidates: PDFDocEncoding first when every character has a code, then UTF-8 when it
/// differs; both cut to 32 bytes and compared after the cut.
#[test]
fn password_candidates() {
    let got = |t: &str| -> Vec<Vec<u8>> {
        let c = candidates(Some(t)).map(|c| c.iter().map(|x| x.as_slice().to_vec()).collect());
        c.unwrap_or_default()
    };
    assert_eq!(got("abc"), [b"abc".to_vec()]);
    assert_eq!(got(""), [Vec::<u8>::new()]);
    assert_eq!(got("é"), [vec![0xE9], vec![0xC3, 0xA9]]);
    assert_eq!(got("\u{0}\u{7F}"), [vec![0x00, 0x7F]]);
    // U+0001 to U+0017 have codes; U+0018 to U+001F and U+007F don't, as qpdf 12.4.2 encodes
    // them after a non-ASCII character.
    assert_eq!(
        got("é\u{1}\u{17}"),
        [vec![0xE9, 0x01, 0x17], "é\u{1}\u{17}".as_bytes().to_vec()]
    );
    for t in ["é\u{18}", "é\u{1F}", "é\u{7F}"] {
        assert_eq!(got(t), [t.as_bytes().to_vec()], "{t:?}");
    }
    assert_eq!(got("日本"), ["日本".as_bytes().to_vec()]);
    // U+00A0, U+00AD and U+0080 to U+009F have no PDFDocEncoding code.
    for t in ["é\u{A0}", "é\u{AD}", "é\u{80}", "é\u{9F}"] {
        assert_eq!(got(t), [t.as_bytes().to_vec()], "{t:?}");
    }
    let a32 = "a".repeat(32);
    assert_eq!(got(&"a".repeat(40)), [vec![b'a'; 32]]);
    // A character after the cut still decides whether (a) exists ...
    assert_eq!(got(&format!("{a32}日")), [vec![b'a'; 32]]);
    // ... and (a) and (b) that differ only after the cut are one candidate.
    assert_eq!(got(&format!("{a32}é")), [vec![b'a'; 32]]);
    // 31 × "a" + "é": (a) ends E9, (b) is cut inside é's UTF-8.
    let (mut a, mut b) = (vec![b'a'; 31], vec![b'a'; 31]);
    a.push(0xE9);
    b.push(0xC3);
    assert_eq!(got(&format!("{}é", "a".repeat(31))), [a, b]);
    assert_eq!(candidates(None).map(|c| c.iter().count()), Ok(1));
    // A character after the cut with no code removes (a) also when the cut prefixes differ.
    let t = format!("é{}日", "a".repeat(31));
    assert_eq!(got(&t), [t.as_bytes().get(..32).unwrap_or(&[]).to_vec()]);
}

/// The 40 PDFDocEncoding characters outside U+0000 to U+00FF, as qpdf 12.4.2 encodes them.
#[test]
fn pdfdoc_specials() {
    let table = "02d8:18 02c7:19 02c6:1a 02d9:1b 02dd:1c 02db:1d 02da:1e 02dc:1f 2022:80 2020:81 \
        2021:82 2026:83 2014:84 2013:85 0192:86 2044:87 2039:88 203a:89 2212:8a 2030:8b 201e:8c \
        201c:8d 201d:8e 2018:8f 2019:90 201a:91 2122:92 fb01:93 fb02:94 0141:95 0152:96 0160:97 \
        0178:98 017d:99 0131:9a 0142:9b 0153:9c 0161:9d 017e:9e 20ac:a0";
    let pairs: Vec<&str> = table.split_whitespace().collect();
    assert_eq!(pairs.len(), 40);
    for pair in pairs {
        let Some((u, b)) = pair.split_once(':') else {
            panic!("{pair}")
        };
        let c = u32::from_str_radix(u, 16).ok().and_then(char::from_u32);
        let Some(c) = c else { panic!("{u}") };
        let first = candidates(Some(&c.to_string()))
            .map(|v| v.iter().next().map(|x| x.as_slice().to_vec()));
        assert_eq!(first, Ok(Some(hex(b))), "{u}");
    }
}

/// The leak test (ADR 0022 Enforcement 3): no error variant, and no `Debug` of the handler or
/// of a secret (candidates, padded candidates, the file key), holds the marker
/// password, a candidate or the file key; every text is pinned, so an empty formatter fails.
#[test]
fn nothing_formatted_holds_a_secret() {
    let marker = "Marker-Pässwörd-1";
    let (d, id, file_key) = vector("r3");
    let encodings = |b: &[u8]| {
        let lower: String = b.iter().map(|x| format!("{x:02x}")).collect();
        [
            lower.to_uppercase(),
            lower,
            format!("{b:?}"),
            String::from_utf8_lossy(b).into_owned(),
        ]
    };
    let mut needles: Vec<String> = vec![marker.to_string(), "user3".to_string()];
    needles.extend(encodings(&file_key));
    let Ok(marker_candidates) = candidates(Some(marker)) else {
        panic!("candidates")
    };
    assert_eq!(marker_candidates.iter().count(), 2);
    for c in marker_candidates.iter() {
        needles.extend(encodings(c.as_slice()));
        needles.extend(encodings(pad(c).as_slice()));
    }
    let backend = |c: Counting| unlock(&d, &id, Some(marker), &c, &c).err();
    let errors = [
        run("r3", Some(marker)).0.err(),
        run("r3", None).0.err(),
        run("r3", Some(&"a".repeat(1025))).0.err(),
        run_on(&edited("r3", "O -").0, &id, Some(marker)).0.err(),
        run_on(&edited("r3", "Filter /X").0, &id, Some(marker))
            .0
            .err(),
        backend(Counting {
            long_rc4: true,
            ..Counting::default()
        }),
        backend(Counting {
            fail_rc4: true,
            ..Counting::default()
        }),
    ];
    let texts: Vec<String> = errors
        .iter()
        .flatten()
        .flat_map(|e| [format!("{e}"), format!("{e:?}")])
        .collect();
    let want = [
        ("incorrect password", "IncorrectPassword"),
        ("a password is required", "PasswordRequired"),
        ("password longer than 1024 bytes", "PasswordInputTooLong"),
        (
            "malformed encryption dictionary: /O missing",
            "Malformed(\"/O missing\")",
        ),
        (
            "not implemented: security handler other than /Standard",
            "Unsupported(\"security handler other than /Standard\")",
        ),
        (
            "crypto backend: invalid argument: RC4 output length",
            "Backend(InvalidArgument(\"RC4 output length\"))",
        ),
        (
            "crypto backend: malformed input: test backend",
            "Backend(Malformed(\"test backend\"))",
        ),
    ];
    let want: Vec<String> = want
        .iter()
        .flat_map(|(a, b)| [a.to_string(), b.to_string()])
        .collect();
    assert_eq!(texts, want);
    let Ok(h) = unlock(&d, &id, Some("user3"), &OwnCrypto, &OwnCrypto) else {
        panic!("unlock")
    };
    assert_eq!(h.file_key(), file_key, "the needle is the real key");
    let handler = format!("{h:?}");
    assert!(handler.starts_with("StandardHandler { scheme: Scheme { version: 2, revision: 3"));
    let tail = "unlocked_by: User, permissions: 4294967292, perms_check: NotChecked, .. }";
    assert!(handler.ends_with(tail), "{handler}");
    let mut secrets: Vec<String> = marker_candidates.iter().map(|c| format!("{c:?}")).collect();
    secrets.extend(marker_candidates.iter().map(|c| format!("{:?}", pad(c))));
    secrets.push(format!("{:?}", Secret::<16>::from_prefix(&file_key)));
    assert_eq!(secrets, ["Secret"; 5]);
    for t in texts.iter().chain([&handler]) {
        for n in needles.iter().filter(|n| n.len() >= 4) {
            assert!(!t.contains(n.as_str()), "{t:?} holds {n:?}");
        }
    }
}

/// `wipe` overwrites a backend's buffer; `Secret` keeps at most `N` bytes.
#[test]
fn secret_storage() {
    let mut v = vec![1u8, 2, 3];
    wipe(&mut v);
    assert_eq!(v, [0, 0, 0]);
    // The conversion overwrites the buffer it reads, whether it keeps the bytes or not.
    let mut kept = vec![1u8, 2];
    assert_eq!(
        Secret::<2>::from_vec(&mut kept).map(|s| s.as_slice().to_vec()),
        Some(vec![1, 2])
    );
    assert_eq!(kept, [0, 0]);
    let mut over = vec![1u8, 2, 3];
    assert!(Secret::<2>::from_vec(&mut over).is_none());
    assert_eq!(over, [0, 0, 0]);
    let mut p = Secret::<2>::from_prefix(&[]);
    assert!(p.push(7) && p.push(8) && !p.push(9));
    assert_eq!(p.as_slice(), [7, 8]);
    let s = Secret::<4>::from_prefix(&[1, 2, 3, 4, 5]);
    assert_eq!(s.as_slice(), [1, 2, 3, 4]);
    assert_eq!(s.prefix(2), [1, 2]);
    assert_eq!(s.prefix(9), [1, 2, 3, 4]);
    assert_eq!(s.xor_each(1).as_slice(), [0, 3, 2, 5]);
    assert_eq!(format!("{s:?}"), "Secret");
}
