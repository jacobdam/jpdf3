//! Tests of revisions 5 and 6 (specs/core/security-handler.md, Tests). `r5`, `r6`, `r6empty`,
//! `r6meta`, `r6perm` and `r6utf8` come from files qpdf 12.4.2 encrypted (`--bits=256`, with
//! `--force-R5` for `r5`; fixtures we created, CONSTITUTION 18: only their dictionary values
//! are committed), each key qpdf's `--show-encryption-key` output. The others an independent
//! Python implementation (`crates/jpdf-crypt/probe/r56.py`: hashlib, LibreSSL's AES) wrote from
//! chosen salts and keys (its `forge` mode): `r6cut` (user `x` × 127 then `yz`, owner `x` × 127
//! then `ow`: both cut to the same 127 bytes), `r6pmis` (`/Perms` encrypts the permissions
//! -3392 with the marker, `/P` is -4), `r6pnom` (`/Perms` without the marker), `r6pf` (`/P` is
//! -3904 in both), `r5f`, `r6long` (user `user`, owner `o` × 127 then `p`) and `r6eq`, whose
//! `/U` validation hash stops at round 76 on a last byte of 44 (76 − 32). Passwords:
//! `userN`/`ownerN` with the name's suffix (`r6empty`: the empty user password, owner `owner6e`;
//! `r6utf8`: `日本` and `ö`), `user`/`owner` for the Python's.
//!
//! The round counts of each Algorithm 2.B run, and each key, come from that Python
//! implementation, not from this crate: its `check` mode unlocks every case of
//! `aes_vectors_unlock_with_the_user_and_the_owner_password` and exits non-zero when a who, a
//! key or a round count differs (`crates/jpdf-crypt/probe/r56.txt` holds its output).

use super::*;
use crate::aesv3::{Ctx, MAX_ROUNDS, stop};
use crate::password::aes_candidate;
use crate::{MAX_AES_FIELD_BYTES, PermsCheck};

/// Name, `/R`, `/P`, `/EncryptMetadata`, `/O`, `/U`, `/OE`, `/UE`, `/Perms`, the file key.
pub(super) const VECTORS: &str = "\
r5 5 -4 true 4b813a68b33b0618761fda51be07722d21e8929035a78f9cbfc36cd524f0dffc8063604376e02ad6bac95d7acef8f4e3 0f42fdd239c3e792df667f3db3a2d9b0fa194e328106d96ceb05c4e75dbf7f73ee7133da0abfba8179bc2f5430145a86 a35c75310bbf720c98e50eb174884565c0ed06f177b92dac4418bf6410a178b7 fddb3b00570cf14c9dd0e77b5da08788a8753fa91516d4f3d8ad078d92840c0b 4b751d6667e221bdc717f12dba3d69fa 9d38586f24e630ced9cca7f3ddcc764cbf6d01af46fd74f41382cba511053e97
r6 6 -4 true 581adb583ff7007d2e4c33ebd48e37318d7e0880462a8cd4ef5dfecc551e340184b9cabda19024c37a4e14efbb26f8d7 390eeb2408ff97f14232ef4f0250dee714b2af3e23aac392deebb8117a9bad8cc6c63c424bebc9532bfc0c3de6559b8a 22c085ac3ef06f22bbdbd2770d31281266c27e30c03b32fe917c70b885b02d26 dad2d796f08202d803512898c8b77363ac4d9683ee77645164bc32bdcff03f9c ce7450777d7771d53bc6e71f41a1ee8b c064fbe2ea544381e3c118f091f9c77000fca42dd8d9f8f725a4bcc3428512f8
r6empty 6 -4 true 8f0fc7538836d8be7d9f6bfc90b95eaa9c877582814551f23230d6eae02778a270d29e32cb052ae480228bfd7c5e55b6 d631d3a5260834329b7590c6de4ac0748bb1e059616572ab4851bccc871780eeca94bc97ff95ec9c1cb41bb6ed7a9de7 7e0a4cea0aa87323125329a9f5b120147ded07b4b5e9533715efed3809abd752 769c9585de1a4ee92015dbdb2c2a882a7b3003b3c0fa7276a45a9a22bf6a361d 9d123d33677f3ca66f32fd0fb9580b2e 3a678ed8737b8626e02c194c3856caf6623f3c517dca2599d4a1753ccf6a9d2c
r6meta 6 -4 false 04b9c17bf1cafd4686824959b9348e351ce16851e573c4fd7f2728b6b3d30cf6ced6bcb1de07c8c6a60c7cc844b5370c 42622a5c2b9617909c8e062fdb203fb6fb2f01acb843bbb17d2359a11d910be1f1430a86661a22d41155fc57754bf140 3f7df38c833bad377690c712749cd77478b758091eea06a878535817fb78676c f3bffbd893bf13ba9889ad6ff7a14d9671c56adcbc83101e0773646af8453426 878400057fdd1a92311bd79104697101 fe1c142ebef420904399245c8451aac83feb0939f48664e870724e54e92400b7
r6perm 6 -3392 true ac9d12960ddd525523b3f1af2c80c3369ecffb02fd79d6f4e31862ed9fb76c6d720cc15a5205f981065f0473d442ba12 fbbe3b47bf2205f16c294d901cdc6974af16479bbaeccc562cb22cdec6f6ffd89924ef54e8769369d985d44186991b34 b984cd6d32c4f38e4ea125dc659d82af4b1395dd5fd6fb519e027182bd05d738 fac21fd65528e594807bac86edf758263ca0010c2ff63850a406f840ff32e422 769d5a6da864c0b0e35df941ba0597e5 decd5f073b9fec70c93335e2a4d61a450d55acb4ae39ab720ce4dc093d366dd3
r6utf8 6 -4 true 5402c9ac6dec492b794f3976e167cb25c7fed50cf7f4bd0bbe280d6c5edb9d36b7c8b58366c1bb834bb6a32a6b4f58c7 e47534af634d795c42ec1dab4f14122996823fd1d64b0107fb99f7191500c972e73f2101650fa7a3708c68f49516b63a ea5a4f3369b3ee79ae3d6015f1b47492c2490d226320e91864fb4ed8daa0d5fd 043a81c415937c4ed983d080e54738ef072e457c6c9ef10940fa373a99d09ace 932abc65438c65a8d63251c263593b77 37a8a3fa1ce4d00fcdce2cbbe2492f1be1286985ca946bedf485bd413844bfc0
r6cut 6 -4 true 11a8e1351bbfdff75c8e734c8e1e1591650c30a47906aa0554e64303ec261922cdebd791f0f1892c7ad2a0b0c6ba291c 102134d5ddf5a7a3e15d641d78104df1842d41028394292f5238e6ffe121bde528afa62fda2da80cba3e32cc17df8bfa e5aee2d212499fd614f29cd225d2e6fce87c5e0ee33fa512d5773e2666002142 16e206d08700a5c2d4c8bfba9ac2318ffbead79d290875d97bba8f24e5d628e8 7243e4cf1dae9c1ffbfb1cfb57a66fd3 86c8259835a5e9b9bce059076bb03b58ea059639c7ee8570c6bea9373ab3684c
r6pmis 6 -4 true 668eeba2d7b14530d468c95af5bb17f026da7cf8c864787201edd7da7376caa4bdb109551199fa288b47fa218b84bad3 55141fa25bbe2a333005240612560aa051f704a08a0424ce45a332f35d672f3966f9520641d6d40a4557d96bcdae9890 d8133f252d7e174ac36d85e2e0995e7439e33b8b636f77b1d0c353a1c5256ca0 d409009b710a4c08a3d1834c3de42600c8eaa3b21a83771e6e866c80b94954bc 924a49f54963eeb23dcde3698bf54f9e bb2da17850180eae02c8cdacf2189bcceeb8cc551797b7f22813f6fc27e8f6a8
r6pnom 6 -4 true b46d9536f4320074d3dfe1ee16923f4d5d925639067c3928920f3b632d456ad3ed2751da8c1de5feede8ea7bc5bceb6e 4246379f6a700b64ef58943bdd2297ce7269e6b20c13253f59069d9bcac47eccad5a050fbc7cd65aa87f338b1a75b7c3 2ac6c40e3df105ff6a0fa7613d38f3d3adbbb89175f9c5eea51ef1c2941cc348 fa461fdc9e1c69f43c98b736a6de8462c5434d1488cd87e05ab0a3f6ab3d6dbc f4a61dd732fa4887ca7a702be6b59830 2b5ea7998f5a35b8febe43f25a9773bf6730e8423acf03c23e56b367f6a30ea5
r6pf 6 -3904 true 29d5fe2dfceffbbf50f39f86e40f40d383744df429ffde47484da13e3fa667df8598ed4345ac3a70c03fec6e3cb591fb 6956a3544a68605441e20de46078d35740b2511a6afde62c8f250697b0627e6387237b9aa9ba81d4fb4255d73dc5a1c6 6cdae1d78704365c27042a46ec5db342c3af2089c1b697466765fb07ca5ce2d5 8ed270c58a34b869af007445f8de6cd9e8c5ab72ad904f1f380a2cb52aee373d f34e5548cac45db10f943cf2b60536f5 e92dcfb123daecf9809130d06e10f0601bdfccd764aee5de3dc324faeeddaf33
r5f 5 -4 true d03020f379bd7b6d11c2699a1b751b5643c1c4525d61d74ab34090fb455887efa3b96f28d8724ab32b569c6888cc5dd3 b49c8e9e4ac518196ae32dc434d4cd0b01828ea21a7526293eb7d49ffeb5602569072c8522f8a965bcbb48fd888bfd22 df5ddc62cf8af330bda3fae5ed27a2c4501180b2d40f65f2450b61719a24fb6a 044fa2ba8a682b518b8dcbea906a655c7d63c27386148e0c69eb194e4764791d 8f173c1954d561a298e332339b1f1db7 df348668c539895d4ee4ff708215731e5b4fc4f618ec265c284c571521c50808
r6eq 6 -4 true d41e79d178c83f9550d76f815aaefa768f4c69d5ab574763cf66158f8e43ec54b0799dd83460206ca537e833f546b073 90cc9bedeceeffe84b80092e45e9476709d256706bc9e2ad0a0edf24d6d7d5f8a50ddbf8cbfa68d32c5926127f807d7d 449496e375b3eaf86ad3291480a0a1e2ea453cfc18c1f55a0d5ca2faddf2384a 464ea2fdb4c9fd92b43bec64f49b590378068f224c86e9a564765fee409ea349 c830f604fb952c61dd9c91a406deef6b e1f2bd9d7ee8428840f80c1edea723519b76e5b9911f2adf7cbe0c1290b85bda
r6long 6 -4 true 262a7e5918b62fa1085ee9ad5d821cfdc7b0a32c98fb94dbf08dea61c8abcb97bd9eceaa3fdf6ef24cde2004e5224f4f 9c8ccc78c67284fef01821767efd1424ac4ca03e7f47dcbf038052fc3f903b6fa5b74b8a01c6393dfb5f16b7cf714e15 0fb8b34a05530bbd9d272ef7c398e75bf74ac70f59f1ae8ea775c45e34b43a6e 7cb6671f5941fb7a36e63f5b127924b4a11d489774c0dc90244908002911df64 594651b1b147a34674da742d04dc48d1 a0eb9ea49ee9ea8c9eaaa64353a5156cb0c36d941f86d3c1ab53643a7dcc27d4";

/// A vector's encryption dictionary (`/V 5`, `/Length 256`, one `/StdCF` filter with `/CFM
/// /AESV3` and `/Length 32` for strings and streams, as qpdf writes it) and its file key.
fn vector(file: &str) -> (Dict, Vec<u8>) {
    let Some(f) = VECTORS
        .lines()
        .map(|l| l.split(' ').collect::<Vec<_>>())
        .find(|f| f[0] == file)
    else {
        panic!("{file}")
    };
    let mut d = vec![
        (key("Filter"), Object::Name(key("Standard"))),
        (key("V"), Object::Integer(5)),
        (key("R"), Object::Integer(f[1].parse().unwrap_or(0))),
        (key("Length"), Object::Integer(256)),
        (key("P"), Object::Integer(f[2].parse().unwrap_or(0))),
        (key("O"), Object::String(hex(f[4]))),
        (key("U"), Object::String(hex(f[5]))),
        (key("OE"), Object::String(hex(f[6]))),
        (key("UE"), Object::String(hex(f[7]))),
        (key("Perms"), Object::String(hex(f[8]))),
        (key("CF"), value("cf:CFM=/AESV3,Length=32")),
        (key("StmF"), Object::Name(key("StdCF"))),
        (key("StrF"), Object::Name(key("StdCF"))),
    ];
    if f[3] == "false" {
        d.push((key("EncryptMetadata"), Object::Bool(false)));
    }
    (Dict(d), hex(f[9]))
}

/// `file`'s dictionary with `edits` applied: `Key value` sets an entry, `Key -` removes it,
/// `Key +n` appends n zero bytes to a string and `Key -n` drops its last n bytes.
fn edited(file: &str, edits: &str) -> Dict {
    let (mut d, _) = vector(file);
    for e in edits.split(';').filter(|e| !e.is_empty()) {
        let Some((k, v)) = e.trim().split_once(' ') else {
            panic!("{e}")
        };
        let signed = v.len() > 1 && v.starts_with(['+', '-']);
        let n: Option<i64> = signed.then(|| v.parse().ok()).flatten();
        let string = d.0.iter_mut().find(|(dk, _)| dk.as_slice() == k.as_bytes());
        if let (Some(n), Some((_, Object::String(s)))) = (n, string) {
            let len = s.len().saturating_add_signed(n.try_into().unwrap_or(0));
            s.resize(len, 0);
            continue;
        }
        d.0.retain(|(dk, _)| dk.as_slice() != k.as_bytes());
        if v != "-" {
            d.0.push((key(k), value(v)));
        }
    }
    d
}

/// What an unlock gave: who, the file key, the permissions and the `/Perms` check.
type Unlocked = (Unlock, Vec<u8>, u32, PermsCheck);

/// The result of an unlock and its (SHA-2 runs, AES calls) counts.
type Outcome = (Result<Unlocked, CryptError>, (u32, u32));

fn run_on(d: &Dict, id: &[u8], password: Option<&str>) -> Outcome {
    run_rounds(d, id, password).0
}

/// An unlock, its work, and the rounds of each hash in order (`66,66`): a SHA-2 run over
/// fewer than 2048 bytes is a hash's first SHA-256 (at most 127 + 8 + 48 bytes), and each run
/// over more is one Algorithm 2.B round (E is at least 64 × 32 bytes).
fn run_rounds(d: &Dict, id: &[u8], password: Option<&str>) -> (Outcome, String) {
    let c = Counting::default();
    let r = unlock(d, id, password, &c, &c).map(|h| {
        let k = h.file_key().to_vec();
        (h.unlocked_by(), k, h.permissions(), h.perms_check())
    });
    assert_eq!((c.md5.get(), c.rc4.get()), (0, 0), "MD5 or RC4 for /V 5");
    let mut rounds: Vec<u32> = Vec::new();
    for &len in c.sha_lens.borrow().iter() {
        match rounds.last_mut() {
            Some(n) if len >= 2048 => *n = n.saturating_add(1),
            _ => rounds.push(0),
        }
    }
    let rounds: Vec<String> = rounds.iter().map(u32::to_string).collect();
    ((r, (c.sha.get(), c.aes.get())), rounds.join(","))
}

fn run(file: &str, password: Option<&str>) -> Outcome {
    run_on(&vector(file).0, &[], password)
}

/// The work of an unlock whose Algorithm 2.B runs took `rounds` rounds each (0 for revision
/// 5's SHA-256): one SHA-256 run per hash plus one SHA-2 run and one AES call per round, then,
/// when it unlocks, one AES call for `/UE` or `/OE` and, for revision 6, one for `/Perms`.
fn work(rounds: &str, unlocked: bool, revision: u8) -> (u32, u32) {
    let r: Vec<u32> = rounds.split(',').filter_map(|n| n.parse().ok()).collect();
    let sum: u32 = r.iter().sum();
    let n = u32::try_from(r.len()).unwrap_or(0);
    let extra = match (unlocked, revision) {
        (false, _) => 0,
        (true, 5) => 1,
        _ => 2,
    };
    (n.saturating_add(sum), sum.saturating_add(extra))
}

const X127: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";

/// Every vector unlocks with its user and its owner password to its key, and the work pins
/// how many rounds each Algorithm 2.B run took (the Python's counts) and which checks ran: a
/// user unlock is two hashes (validation, key), an owner unlock three (the failed user
/// validation, then the owner's two), a failure two. Columns: file, password (`~` for none,
/// `X127` for 127 × `x`, `X126` for 126, `O127` for 127 × `o`), who (`-` for
/// `IncorrectPassword`, `?` for `PasswordRequired`), the rounds of each hash.
#[test]
fn aes_vectors_unlock_with_the_user_and_the_owner_password() {
    assert_eq!(X127.len(), 127);
    let cases = "\
        r5 user5 User 0,0; r5 owner5 Owner 0,0,0; r5 nope - 0,0; r5 ~ ? 0,0;\
        r6 user6 User 66,66; r6 owner6 Owner 69,65,75; r6 nope - 69,67; r6 ~ ? 68,75;\
        r6empty ~ User 65,67; r6empty owner6e Owner 64,66,68;\
        r6meta user6m User 68,68; r6meta owner6m Owner 66,74,65;\
        r6perm user6p User 64,64; r6perm owner6p Owner 78,71,89; r6perm nope - 71,66;\
        r6utf8 日本 User 64,66; r6utf8 ö Owner 65,69,67;\
        r5f user User 0,0; r5f owner Owner 0,0,0;\
        r6cut X127 User 66,77; r6cut X127y User 66,77; r6cut X127yz User 66,77;\
        r6cut X127ow User 66,77; r6cut X126 - 64,66;\
        r6pmis user User 74,98; r6pmis owner Owner 69,68,67; r6pnom user User 74,67;\
        r6pf user User 83,64; r6pf owner Owner 73,68,66;\
        r6eq user User 76,76; r6eq owner Owner 73,71,70;\
        r6long user User 73,68; r6long O127 Owner 72,69,67; r6long O127p Owner 72,69,67";
    let mut n = 0;
    for case in cases.split(';') {
        let f: Vec<&str> = case.split_whitespace().collect();
        let pw = match f[1] {
            "~" => None,
            "X126" => Some(X127.get(1..).unwrap_or("").to_string()),
            p => Some(p.replace("X127", X127).replace("O127", &"o".repeat(127))),
        };
        let (_, file_key) = vector(f[0]);
        let revision = if f[0].starts_with("r5") { 5 } else { 6 };
        let (got, rounds) = run_rounds(&vector(f[0]).0, &[], pw.as_deref());
        assert_eq!(rounds, f[3], "{case}: the rounds of each hash");
        let got = (got.0.map(|(who, key, ..)| (who, key)), got.1);

        let want = match f[2] {
            "User" => Ok((Unlock::User, file_key)),
            "Owner" => Ok((Unlock::Owner, file_key)),
            "-" => Err(CryptError::IncorrectPassword),
            _ => Err(CryptError::PasswordRequired),
        };
        let unlocked = want.is_ok();
        assert_eq!(got, (want, work(f[3], unlocked, revision)), "{case}");
        n += 1;
    }
    assert_eq!(n, 34);
    // The empty password given as text is the missing one.
    assert_eq!(run("r6empty", Some("")), run("r6empty", None));
}

/// Algorithm 2.B's stop test (ADR 0022 point 11), driven on its own with an injected last
/// byte of E: 32 stops after 64 rounds and 33 doesn't; 100 after 132 and not 131; 255 after
/// 287 and not 286; nothing stops before 64.
#[test]
fn the_stop_test() {
    for (last, round) in [(32, 64), (33, 65), (100, 132), (255, 287), (0, 64)] {
        assert!(stop(round, last), "{last} at {round}");
        let before = round.saturating_sub(1);
        assert!(!stop(before, last), "{last} at {before}");
    }
    assert!(!stop(63, 0));
    assert!(!stop(1, 0));
    assert!(stop(u32::MAX, 255));
    assert_eq!(MAX_ROUNDS, 287);
}

/// The explicit loop cap: a stop test that never stops ends after 287 rounds, one AES call
/// and one SHA-2 run each; one that stops at round 5 after 5.
#[test]
fn the_loop_cap() {
    let d = vector("r6").0;
    let Ok(scheme) = crate::dict::parse(&d) else {
        panic!("parse")
    };
    let Some(fields) = &scheme.aes else {
        panic!("fields")
    };
    for (stop_at, want) in [(None, 287), (Some(5), 5), (Some(1), 1)] {
        let c = Counting::default();
        let ctx = Ctx {
            scheme: &scheme,
            fields,
            hasher: &c,
            cipher: &c,
        };
        let pw = aes_candidate("user6");
        let k = Secret::<64>::from_prefix(&[7; 32]);
        let r = match stop_at {
            None => ctx.rounds(&pw, k, &[], |_, _| false),
            Some(5) => ctx.rounds(&pw, k, &[], |r, _| r == 5),
            Some(_) => ctx.rounds(&pw, k, &[], |_, _| true),
        };
        assert!(r.is_ok());
        assert_eq!((c.sha.get(), c.aes.get()), (want, want), "{stop_at:?}");
    }
    // K1 at its bound (a 127-byte candidate, a 64-byte K, 48 bytes of `/U`) is 15 296 bytes,
    // the AES call's cap, which the tests' backend checks as a literal; one byte more of `/U`
    // is refused before any AES call.
    for (udata, want_aes) in [(48, 1), (49, 0)] {
        let c = Counting::default();
        let ctx = Ctx {
            scheme: &scheme,
            fields,
            hasher: &c,
            cipher: &c,
        };
        let pw = aes_candidate(X127);
        let k = Secret::<64>::from_prefix(&[7; 64]);
        let r = ctx.rounds(&pw, k, &vec![1; udata], |_, _| true);
        let want = if udata == 48 {
            Ok(())
        } else {
            Err(CryptError::Backend(BackendError::InvalidArgument(
                "Algorithm 2.B input length",
            )))
        };
        assert_eq!(r.map(|_| ()), want, "{udata}");
        assert_eq!(c.aes.get(), want_aes, "{udata}");
        // At the bound, the whole 15 296 bytes of K1 reach AES, and E's 15 296 bytes SHA-2.
        let hashed: &[usize] = if udata == 48 { &[15_296] } else { &[] };
        assert_eq!(c.sha_lens.borrow().as_slice(), hashed, "{udata}");
    }
}

/// Hostile `/U` and `/O` (every byte 0xFF, every byte 0): a wrong password fails after the
/// two validation hashes, whose rounds PR #888's Python counted (68 and 66; 81 and 70), within
/// the bound of two capped runs.
#[test]
fn hostile_u_and_o_fail_after_the_bounded_work() {
    for (fill, rounds) in [("ff", "68,66"), ("00", "81,70")] {
        let v = format!("s:{}", fill.repeat(48));
        let d = edited("r6", &format!("U {v}; O {v}"));
        let (r, w) = run_on(&d, &[], Some("x"));
        assert_eq!(
            (r, w),
            (Err(CryptError::IncorrectPassword), work(rounds, false, 6))
        );
        assert!(w.1 <= MAX_ROUNDS.saturating_mul(2), "{fill}");
    }
}

/// `/Perms` (Algorithm 13, revision 6 only): the permissions that apply and what the check
/// found. Columns: file, edits, password, permissions (hex), check.
#[test]
fn the_perms_check() {
    let cases = "\
        r6 | - | user6 | fffffffc Match
        r6 | - | owner6 | fffffffc Match
        r6perm | - | user6p | fffff2c0 Match
        r6pf | - | user | fffff0c0 Match
        r6pmis | - | user | fffff2c0 Mismatch
        r6pmis | - | owner | fffff2c0 Mismatch
        r6pmis | P -3900 | user | fffff0c0 Mismatch
        r6pmis | P -3900 | owner | fffff0c0 Mismatch
        r6 | P -3392 | user6 | fffff2c0 Mismatch
        r6 | P 0 | user6 | 00000000 Mismatch
        r6 | P 4294963904 | user6 | fffff2c0 Mismatch
        r6pnom | - | user | fffffffc NoMarker
        r6pnom | P 0 | user | 00000000 NoMarker
        r6pnom | P -1 | user | ffffffff NoMarker
        r6meta | - | user6m | fffffffc Match
        r6meta | EncryptMetadata true | user6m | fffffffc Match
        r6 | EncryptMetadata false | user6 | fffffffc Match
        r5 | - | user5 | fffffffc NotChecked
        r5 | P 0 | user5 | 00000000 NotChecked
        r5f | - | user | fffffffc NotChecked
        r6 | Perms -1 | user6 | fffffffc NotChecked
        r6 | Perms -16 | user6 | fffffffc NotChecked
        r6 | Perms +1 | user6 | fffffffc Match
        r6 | Perms +17 | user6 | fffffffc Match
        r6pmis | Perms -1 | user | fffffffc NotChecked
        r6pmis | Perms +1 | user | fffff2c0 Mismatch
        r6pmis | Perms +17 | owner | fffff2c0 Mismatch";
    for line in cases.lines() {
        let f: Vec<&str> = line.split(" | ").map(str::trim).collect();
        let edits = if f[1] == "-" { "" } else { f[1] };
        let (r, _) = run_on(&edited(f[0], edits), &[], Some(f[2]));
        let got = r.map(|(_, _, p, c)| format!("{p:08x} {c:?}"));
        assert_eq!(got, Ok(f[3].to_string()), "{line}");
    }
}

/// The marker and the permission bytes, on `/Perms` blocks encrypted here with `r6`'s file key
/// (AES-256, one block, a zero IV): bytes 0 to 3 (low-order first), 4 to 7 (not read), 8
/// (`/EncryptMetadata`'s letter, not read), 9 to 11 (the marker), 12 to 15 (not read). With
/// `adb`, the block's permissions meet `r6`'s `/P` -4: -3392 (`c0f2ffff`, also with bytes 4 to 8
/// and 12 to 15 changed) and two blocks whose bytes 2 and 3 are not `ffff` give their
/// intersection, -4 itself `Match`. A marker that differs from `adb` in one byte, in case, by a
/// NUL, or by a shift of one byte either way is `NoMarker`, `/P` applying whole though the
/// block grants less. Columns: the block (hex), the permissions (hex) and the check.
#[test]
fn the_perms_block() {
    let cases = "c0f2ffffffffffff54616462a4b22b39:fffff2c0:Mismatch \
        c0f2ffff000000004661646200000000:fffff2c0:Mismatch \
        fcffffffffffffff54616462a4b22b39:fffffffc:Match \
        fcff0000ffffffff54616462a4b22b39:0000fffc:Mismatch \
        fcff3412ffffffff54616462a4b22b39:1234fffc:Mismatch \
        c0f2ffffffffffff54786462a4b22b39:fffffffc:NoMarker \
        c0f2ffffffffffff54617862a4b22b39:fffffffc:NoMarker \
        c0f2ffffffffffff54616478a4b22b39:fffffffc:NoMarker \
        c0f2ffffffffffff54414442a4b22b39:fffffffc:NoMarker \
        c0f2ffffffffffff54006462a4b22b39:fffffffc:NoMarker \
        c0f2ffffffffffff616462a4b22b3900:fffffffc:NoMarker \
        c0f2ffffffffffffff54616462a4b22b:fffffffc:NoMarker";
    let (base, file_key) = vector("r6");
    let limits = DecodeLimits {
        max_output_bytes: 16,
        max_image_pixels: 0,
        max_image_dimension: 0,
        max_image_components: 0,
        max_working_bytes: 0,
        max_ops: 0,
    };
    for row in cases.split_whitespace() {
        let f: Vec<&str> = row.split(':').collect();
        let enc = OwnCrypto.aes_cbc(
            Direction::Encrypt,
            &file_key,
            &[0; 16],
            &hex(f[0]),
            Padding::None,
            &limits,
        );
        let Ok(perms) = enc else { panic!("{row}") };
        let mut d = base.clone();
        for (k, v) in &mut d.0 {
            if k.as_slice() == b"Perms" {
                *v = Object::String(perms.clone());
            }
        }
        let (r, _) = run_on(&d, &[], Some("user6"));
        let got = r.map(|(_, _, p, c)| format!("{p:08x}:{c:?}"));
        assert_eq!(got, Ok(format!("{}:{}", f[1], f[2])), "{row}");
    }
}

/// Edits of `r6`'s (or `r5`'s) dictionary and what `unlock` with its user password gives:
/// `ok` (unlocked by the user password), `pw` (a valid dictionary this password doesn't
/// open), or the error. The `/V 5` dictionary reads the lengths its engine table marks
/// agreed (ADR 0033 Decision point 5; `r56_table` holds every row): each accepted length and
/// range has its ends and the values one byte past them.
const EDITS: &str = "\
r6 | O +1 => ok
r6 | O +16 => ok
r6 | O -1 => M:/O not 32 bytes or 48 or more
r6 | O -16 => ok
r6 | O -15 => M:/O not 32 bytes or 48 or more
r6 | O -17 => M:/O not 32 bytes or 48 or more
r6 | O - => M:/O missing
r6 | O 1 => M:/O is not a string
r6 | O R => U:indirect value in the encryption dictionary
r6 | U +1 => ok
r6 | U +16 => ok
r6 | U -1 => M:/U not 48 bytes or more
r6 | U -16 => M:/U not 48 bytes or more
r6 | U - => M:/U missing
r6 | U /U => M:/U is not a string
r6 | OE +1 => M:/OE not 32 bytes
r6 | OE -1 => M:/OE not 32 bytes
r6 | OE - => M:/OE missing
r6 | OE 1 => M:/OE not 32 bytes
r6 | OE R => U:indirect value in the encryption dictionary
r6 | UE +1 => M:/UE not 32 bytes
r6 | UE -1 => M:/UE not 32 bytes
r6 | UE - => M:/UE missing
r6 | Perms +1 => ok
r6 | Perms -1 => ok
r6 | Perms -16 => ok
r6 | Perms +17 => ok
r6 | Perms +18 => M:/Perms longer than 33 bytes
r6 | Perms - => M:/Perms missing
r6 | Perms 1 => M:/Perms is not a string
r5 | Perms - => M:/Perms missing
r5 | Perms -1 => ok
r5 | O +1 => ok
r5 | O -1 => M:/O not 32 bytes or 48 or more
r5 | O -16 => ok
r5 | U +1 => ok
r5 | U -1 => M:/U not 48 bytes or more
r5 | UE -1 => M:/UE not 32 bytes
r6 | R 5 => pw
r5 | R 6 => pw
r6 | R 4 => M:/V and /R are not a pair ISO 32000-2 defines
r6 | R 7 => U:security handler revision above 6
r6 | V 4 => M:/V and /R are not a pair ISO 32000-2 defines
r6 | V 6 => M:/V and /R are not a pair ISO 32000-2 defines
r6 | V 4; R 4 => M:/O not 32 bytes
r6 | Length 40 => ok
r6 | Length - => ok
r6 | EncryptMetadata false => ok
r6 | EncryptMetadata 1 => M:/EncryptMetadata is not a boolean
r6 | CF cf:CFM=/AESV3 => ok
r6 | CF cf:CFM=/AESV3,Length=32 => ok
r6 | CF cf:CFM=/None => ok
r6 | CF cf: => ok
r6 | CF cf:CFM=/AESV3,Length=256 => ok
r6 | CF cf:CFM=/AESV3,Length=16 => ok
r6 | CF cf:CFM=/AESV3,Length=15 => ok
r6 | CF cf:CFM=/AESV3,Length=17 => ok
r6 | CF cf:CFM=/AESV3,Length=31 => ok
r6 | CF cf:CFM=/AESV3,Length=33 => ok
r6 | CF cf:CFM=/AESV3,Length=255 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=257 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=0 => ok
r6 | CF cf:CFM=/AESV3,Length=-1 => ok
r6 | CF cf:CFM=/AESV3,Length=-2 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=40 => ok
r6 | CF cf:CFM=/AESV3,Length=41 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=47 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=48 => ok
r6 | CF cf:CFM=/AESV3,Length=1016 => ok
r6 | CF cf:CFM=/AESV3,Length=1023 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=1024 => ok
r6 | CF cf:CFM=/AESV3,Length=1025 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=1032 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=-2147483648 => ok
r6 | CF cf:CFM=/AESV3,Length=-2147483649 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=2147483647 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=2147483648 => ok
r6 | CF cf:CFM=/AESV3,Length=4294967295 => ok
r6 | CF cf:CFM=/AESV3,Length=4294967296 => ok
r6 | CF cf:CFM=/AESV3,Length=4294967297 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=9223372036854775807 => ok
r6 | CF cf:CFM=/AESV3,Length=9223372036854775806 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=/32 => ok
r6 | CF cf:CFM=/AESV3,Length=32.0 => ok
r6 | CF cf:CFM=/AESV3,Length=47.9 => ok
r6 | CF cf:CFM=/AESV3,Length=4294967296.0 => ok
r6 | CF cf:CFM=/AESV3,Length=-2.0 => ok
r6 | CF cf:CFM=/AESV3,Length=0.0 => ok
r6 | CF cf:CFM=/AESV3,Length=-0.0 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=1.0 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=40.9 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=41.0 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=2147483648.0 => U:crypt filter /Length not in the engine table
r6 | CF cf:CFM=/AESV3,Length=/41 => ok
r6 | CF cf:CFM=/AESV3,Length=true => ok
r6 | CF cf:CFM=/AESV3,Length=R => U:indirect value in the encryption dictionary
r6 | CF cf:CFM=/None,Length=16 => ok
r6 | CF cf:CFM=/AESV2,Length=16 => M:/CFM not /None or /AESV3 for /V 5
r6 | CF cf:CFM=/V2 => M:/CFM not /None or /AESV3 for /V 5
r6 | CF cf:CFM=/AESV4 => M:/CFM not /None or /AESV3 for /V 5
r6 | StmF /Other => M:crypt filter not in /CF
r6 | StrF /Identity => ok
r6 | CF - => M:crypt filter not in /CF";

/// `MAX_AES_FIELD_BYTES` at its exact boundary in the handler (ADR 0033 Decision point 5): a
/// `/U` or `/O` of that many bytes unlocks by its leading 48, with the user and the owner
/// password; one byte more is `Malformed` before any hash. In a file the parser's default
/// string limit stops both first (`r56_table`'s tails).
#[test]
fn aes_field_length_boundary() {
    let at = MAX_AES_FIELD_BYTES.saturating_sub(48);
    for (k, wrong) in [
        ("U", "M:/U not 48 bytes or more"),
        ("O", "M:/O not 32 bytes or 48 or more"),
    ] {
        let d = edited("r6", &format!("{k} +{at}"));
        for (pw, who) in [("user6", Unlock::User), ("owner6", Unlock::Owner)] {
            let got = run_on(&d, &[], Some(pw)).0.map(|r| r.0);
            assert_eq!(got, Ok(who), "{k} {pw}");
        }
        let over = edited("r6", &format!("{k} +{}", at.saturating_add(1)));
        let got = run_on(&over, &[], Some("user6"));
        assert_eq!(got, (Err(error(wrong)), (0, 0)), "{k}");
    }
}

#[test]
fn aes_dictionary_edits() {
    let mut n = 0;
    for line in EDITS.lines() {
        let Some((file, rest)) = line.split_once(" | ") else {
            panic!("{line}")
        };
        let Some((edits, want)) = rest.split_once(" => ") else {
            panic!("{line}")
        };
        let pw = if file == "r5" { "user5" } else { "user6" };
        let (got, work) = run_on(&edited(file, edits), &[], Some(pw));
        let got = got.map(|r| r.0);
        // A malformed or unsupported dictionary fails before any hash or cipher call.
        if want.starts_with("M:") || want.starts_with("U:") {
            assert_eq!(work, (0, 0), "{line}");
        }
        let want = if want == "ok" {
            Ok(Unlock::User)
        } else {
            Err(error(want))
        };
        assert_eq!(got, want, "{line}");
        n += 1;
    }
    assert_eq!(n, 103);
    // The owner password meets the same lengths: the refusal comes before any work.
    for (edits, want) in [
        ("U -1", "M:/U not 48 bytes or more"),
        ("O -1", "M:/O not 32 bytes or 48 or more"),
    ] {
        let got = run_on(&edited("r6", edits), &[], Some("owner6"));
        assert_eq!(got, (Err(error(want)), (0, 0)), "{edits}");
    }
}

/// The lookups `parse` makes on the largest `/V 5` dictionary it reads: its 10 entries, 5 each
/// for `/StmF` and `/StrF` (the name, `/CF`, the entry, `/CFM`, `/Length`) and 6 for `/EFF`
/// (read once to see whether it is there).
#[test]
fn lookups_are_bounded() {
    let lookups = || crate::dict::LOOKUPS.with(|n| n.get());
    // `r6meta` has an explicit `/EncryptMetadata false`, `r6` none.
    for file in ["r6", "r6meta"] {
        let d = edited(file, "EFF /StdCF");
        let before = lookups();
        assert!(crate::dict::parse(&d).is_ok());
        assert_eq!(lookups().wrapping_sub(before), 26, "{file}");
    }
}

/// `/V 5`'s filters and their defaults; the scheme's other fields. Each accepted `/Length` (none,
/// 32, 256) is also read with `/StmF /Identity` and `/EFF /StdCF`, so the filter it gives is
/// told apart from the default (PR #888's S4.8).
#[test]
fn aes_scheme() {
    // Edits (`~` none), then the filters for strings, streams and embedded files (`a` AESV3,
    // `i` none).
    let rows = "~ | aaa
        StrF - | iaa
        StmF - | aii
        StmF -; EFF /StdCF | aia
        EFF /Identity | aai
        CF cf:CFM=/None | iii
        CF cf:CFM=/AESV3,Length=256; EFF /StdCF | aaa
        CF cf:CFM=/AESV3,Length=32; EFF /StdCF | aaa
        CF cf:CFM=/AESV3; EFF /StdCF | aaa
        CF cf:CFM=/AESV3; StmF /Identity; EFF /StdCF | aia
        CF cf:CFM=/AESV3,Length=32; StmF /Identity; EFF /StdCF | aia
        CF cf:CFM=/AESV3,Length=256; StmF /Identity; EFF /StdCF | aia";
    let filter = |c: char| match c {
        'a' => CryptFilter::AesV3,
        _ => CryptFilter::Identity,
    };
    for row in rows.lines() {
        let Some((edits, want)) = row.trim().split_once(" | ") else {
            panic!("{row}")
        };
        let d = edited("r6", edits.trim_start_matches('~'));
        let got = unlock(&d, &[], Some("user6"), &OwnCrypto, &OwnCrypto).map(|h| {
            let s = h.scheme();
            let filters = vec![s.strings, s.streams, s.embedded_files];
            (filters, h.file_key().to_vec())
        });
        let want = want.chars().map(filter).collect();
        assert_eq!(got, Ok((want, vector("r6").1)), "{row}");
    }
    let r6meta = vector("r6meta").0;
    let Ok(h) = unlock(&r6meta, &[], Some("user6m"), &OwnCrypto, &OwnCrypto) else {
        panic!("unlock")
    };
    let s = h.scheme();
    let got = (s.version, s.revision, s.key_len, s.permissions);
    assert_eq!((got, s.encrypt_metadata), ((5, 6, 32, 0xFFFF_FFFC), false));
}

/// Revisions 5 and 6 don't read `/ID`: a first element past the bound of revisions 2 to 4
/// still opens. The order: the password length, then the dictionary, with no work before.
#[test]
fn aes_id_and_order() {
    let (d, key) = vector("r6");
    let r = run_on(&d, &[0; MAX_ID_BYTES + 1], Some("user6"));
    assert_eq!(r.0.map(|r| (r.0, r.1)), Ok((Unlock::User, key)));
    let bad = edited("r6", "OE -");
    let long = "a".repeat(MAX_PASSWORD_INPUT_BYTES + 1);
    let r = run_on(&bad, &[], Some(&long));
    assert_eq!(r, (Err(CryptError::PasswordInputTooLong), (0, 0)));
    let r = run_on(&bad, &[], Some("user6"));
    assert_eq!(r, (Err(CryptError::Malformed("/OE missing")), (0, 0)));
    // The input bound holds for revision 6 too: 1024 bytes reach the checks.
    let at = "a".repeat(MAX_PASSWORD_INPUT_BYTES);
    let (r, (sha, _)) = run("r6", Some(&at));
    assert_eq!(r, Err(CryptError::IncorrectPassword));
    assert!(sha >= 130, "{sha}");
    assert_eq!(
        run("r6", Some(&long)),
        (Err(CryptError::PasswordInputTooLong), (0, 0))
    );
}

/// The candidate is the UTF-8 bytes cut to 127, also inside a character.
#[test]
fn aes_candidates() {
    let got = |t: &str| aes_candidate(t).as_slice().to_vec();
    assert_eq!(got("user6"), b"user6");
    assert_eq!(got(""), b"");
    assert_eq!(got("日本"), "日本".as_bytes());
    assert_eq!(got(X127), X127.as_bytes());
    assert_eq!(got(&format!("{X127}yz")), X127.as_bytes());
    // 126 × "x" + "é": the cut falls inside é's UTF-8.
    let t = format!("{}é", X127.get(1..).unwrap_or(""));
    let mut want = vec![b'x'; 126];
    want.push(0xC3);
    assert_eq!(got(&t), want);
}

/// A backend that returns a digest or an AES output of the wrong length, or fails, is a
/// `Backend` error, on every kind of call: the 2.B rounds (any input length but 16 and 32),
/// `/UE` (32 bytes, after a validation that passed) and `/Perms` (16, after the key).
#[test]
fn a_backend_returning_the_wrong_length_is_an_error() {
    // File, what the backend does wrong (`+` one AES output byte more, `-` one less, `x` a
    // failed AES call, `h` a short SHA-2 digest), the AES input length it does it on (0: any),
    // and the error.
    let cases = "r6 h 0 SHA-2 digest length; r5 h 0 SHA-2 digest length; r6 + 0 AES output length;\
        r6 - 0 AES output length; r6 + 32 AES output length; r5 - 32 AES output length;\
        r6 x 0 test backend; r6 + 16 AES output length; r6 - 16 AES output length;\
        r6 x 16 test backend, a 16-byte call";
    for case in cases.split(';') {
        let f: Vec<&str> = case.trim().splitn(4, ' ').collect();
        let c = Counting {
            short_sha: f[1] == "h",
            long_aes: f[1] == "+",
            short_aes: f[1] == "-",
            fail_aes: f[1] == "x",
            aes_len: f[2].parse().unwrap_or(0),
            ..Counting::default()
        };
        let text: &'static str = Box::leak(f[3].to_string().into_boxed_str());
        let want = match f[1] {
            "x" => BackendError::Malformed(text),
            _ => BackendError::InvalidArgument(text),
        };
        let pw = if f[0] == "r5" { "user5" } else { "user6" };
        let got = unlock(&vector(f[0]).0, &[], Some(pw), &c, &c).map(|h| h.unlocked_by());
        assert_eq!(got, Err(CryptError::Backend(want)), "{case}");
    }
}

/// The leak test for revisions 5 and 6 (ADR 0022 Enforcement 3): no error of this path, and
/// no `Debug` of the handler or of the candidate, holds the marker password, its candidate or
/// the file key.
#[test]
fn nothing_formatted_holds_an_aes_secret() {
    let marker = "Marker-Pässwörd-6";
    let (d, file_key) = vector("r6");
    let encodings = |b: &[u8]| {
        let lower: String = b.iter().map(|x| format!("{x:02x}")).collect();
        [
            lower.to_uppercase(),
            lower,
            format!("{b:?}"),
            String::from_utf8_lossy(b).into_owned(),
        ]
    };
    let mut needles = vec![marker.to_string(), "user6".to_string()];
    needles.extend(encodings(&file_key));
    needles.extend(encodings(aes_candidate(marker).as_slice()));
    let backend = |c: Counting| unlock(&d, &[], Some(marker), &c, &c).err();
    // A failure of the `/UE` call, made with the key hash after the right password.
    let c = Counting {
        fail_aes: true,
        aes_len: 32,
        ..Counting::default()
    };
    let after_key = unlock(&d, &[], Some("user6"), &c, &c).err();
    // The failed call is the `/UE` decryption.
    let ue = d.0.iter().find(|(k, _)| k.as_slice() == b"UE");
    let Some((_, Object::String(ue))) = ue else {
        panic!("/UE")
    };
    let Some((hash, data)) = c.failed.borrow().clone() else {
        panic!("no failed call")
    };
    assert_eq!((&data, hash.len()), (ue, 32));
    // The hash that would decrypt `/UE` is a secret too.
    needles.extend(encodings(&hash));
    // A failure of the `/Perms` call, made with the file key after the right password.
    let c = perms_fails();
    let after_perms = unlock(&d, &[], Some("user6"), &c, &c).err();
    let perms = d.0.iter().find(|(k, _)| k.as_slice() == b"Perms");
    let Some((_, Object::String(perms))) = perms else {
        panic!("/Perms")
    };
    assert_eq!(*c.failed.borrow(), Some((file_key.clone(), perms.clone())));
    let errors = [
        run("r6", Some(marker)).0.err(),
        run("r6", None).0.err(),
        run_on(&edited("r6", "OE -"), &[], Some(marker)).0.err(),
        backend(Counting {
            short_sha: true,
            ..Counting::default()
        }),
        backend(Counting {
            fail_aes: true,
            ..Counting::default()
        }),
        after_key,
        after_perms,
        run_on(&edited("r6", "Perms +18"), &[], Some(marker))
            .0
            .err(),
        run_on(&edited("r6", "UE -1"), &[], Some(marker)).0.err(),
    ];
    let texts: Vec<String> = errors
        .iter()
        .flatten()
        .flat_map(|e| [format!("{e}"), format!("{e:?}")])
        .collect();
    let want = [
        "incorrect password",
        "IncorrectPassword",
        "a password is required",
        "PasswordRequired",
        "malformed encryption dictionary: /OE missing",
        "Malformed(\"/OE missing\")",
        "crypto backend: invalid argument: SHA-2 digest length",
        "Backend(InvalidArgument(\"SHA-2 digest length\"))",
        "crypto backend: malformed input: test backend",
        "Backend(Malformed(\"test backend\"))",
        "crypto backend: malformed input: test backend, a 32-byte call",
        "Backend(Malformed(\"test backend, a 32-byte call\"))",
        "crypto backend: malformed input: test backend, a 16-byte call",
        "Backend(Malformed(\"test backend, a 16-byte call\"))",
        "malformed encryption dictionary: /Perms longer than 33 bytes",
        "Malformed(\"/Perms longer than 33 bytes\")",
        "malformed encryption dictionary: /UE not 32 bytes",
        "Malformed(\"/UE not 32 bytes\")",
    ];
    assert_eq!(texts, want);
    let Ok(h) = unlock(&d, &[], Some("user6"), &OwnCrypto, &OwnCrypto) else {
        panic!("unlock")
    };
    assert_eq!(h.file_key(), file_key, "the needle is the real key");
    let handler = format!("{h:?}");
    assert!(handler.starts_with("StandardHandler { scheme: Scheme { version: 5, revision: 6"));
    let tail = "unlocked_by: User, permissions: 4294967292, perms_check: Match, .. }";
    assert!(handler.ends_with(tail), "{handler}");
    assert_eq!(format!("{:?}", aes_candidate(marker)), "Secret");
    assert_eq!(
        format!("{:?}", Secret::<64>::from_prefix(&file_key)),
        "Secret"
    );
    assert_eq!(
        format!("{:?}", Secret::<15_296>::from_prefix(&file_key)),
        "Secret"
    );
    for t in texts.iter().chain([&handler]) {
        for n in needles.iter().filter(|n| n.len() >= 4) {
            assert!(!t.contains(n.as_str()), "{t:?} holds {n:?}");
        }
    }
}

/// `extend` appends only what fits; `clear` zeroes the bytes in use.
#[test]
fn secret_extend_and_clear() {
    let mut s = Secret::<4>::from_prefix(&[]);
    assert!(s.extend(&[1, 2]) && s.extend(&[3, 4]));
    assert!(!s.extend(&[5]));
    assert!(s.extend(&[]));
    assert_eq!(s.as_slice(), [1, 2, 3, 4]);
    s.clear();
    assert_eq!(s.as_slice(), [] as [u8; 0]);
    assert!(s.extend(&[9]));
    assert_eq!(s.as_slice(), [9]);
    assert_eq!(s.prefix(4), [9]);
}

/// A backend whose 16-byte AES call (`/Perms`) fails.
fn perms_fails() -> Counting {
    Counting {
        fail_aes: true,
        aes_len: 16,
        ..Counting::default()
    }
}

/// The dictionary at `path` (`CF`, `CF.StdCF`; empty for the encryption dictionary), read
/// through `Dict::get`.
fn at<'a>(d: &'a Dict, path: &[&str]) -> Option<&'a Dict> {
    path.iter().try_fold(d, |d, k| match d.get(k.as_bytes()) {
        Some(Object::Dict(inner)) => Some(inner),
        _ => None,
    })
}

/// The same, to change it.
fn at_mut<'a>(d: &'a mut Dict, path: &[&str]) -> Option<&'a mut Dict> {
    path.iter().try_fold(d, |d, k| {
        d.0.iter_mut()
            .rev()
            .find(|(dk, _)| dk.as_slice() == k.as_bytes())
            .and_then(|(_, v)| match v {
                Object::Dict(inner) => Some(inner),
                _ => None,
            })
    })
}

/// `d` with every entry of `path`'s last key removed and `values` appended under it, in order.
fn with_entries(d: &Dict, path: &[&str], values: &[Object]) -> Dict {
    let mut d = d.clone();
    let Some((k, inner)) = path.split_last() else {
        panic!("empty path")
    };
    if let Some(t) = at_mut(&mut d, inner) {
        t.0.retain(|(dk, _)| dk.as_slice() != k.as_bytes());
        t.0.extend(values.iter().map(|v| (key(k), v.clone())));
    }
    d
}

/// The dictionary rebuilt from `Dict::get`'s answer for `path`'s key holding `values`: no entry
/// for `None`, one entry holding the value for `Some` (ADR 0033's invariant).
fn rebuilt(d: &Dict, path: &[&str], values: &[Object]) -> Dict {
    let k = path.last().copied().unwrap_or("");
    let alone = Dict(values.iter().map(|v| (key(k), v.clone())).collect());
    let answer: Vec<Object> = alone.get(k.as_bytes()).into_iter().cloned().collect();
    with_entries(d, path, &answer)
}

/// A value of the repeat tables: `=` the base dictionary's own value, `#hh*n` a string of n
/// bytes hh, `e:K=v,…` a `/CF` entry with those entries, `d` the dictionary `<< /X 1 >>`, `n`
/// null, else `value`'s syntax.
fn item(base: &Dict, path: &[&str], t: &str) -> Object {
    let (k, inner) = path.split_last().unwrap_or((&"", &[]));
    if t == "=" {
        return at(base, inner)
            .and_then(|d| d.get(k.as_bytes()))
            .cloned()
            .unwrap_or(Object::Null);
    }
    if let Some((b, n)) = t.strip_prefix('#').and_then(|f| f.split_once('*')) {
        let byte = u8::from_str_radix(b, 16).unwrap_or(0);
        return Object::String(vec![byte; n.parse().unwrap_or(0)]);
    }
    if let Some(e) = t.strip_prefix("e:") {
        return match value(&format!("cf:{e}")) {
            Object::Dict(Dict(mut v)) if !v.is_empty() => v.remove(0).1,
            o => o,
        };
    }
    match t {
        "n" => Object::Null,
        "d" => Object::Dict(Dict(vec![(key("X"), Object::Integer(1))])),
        _ => value(t),
    }
}

/// A base dictionary for the repeat tables, its first `/ID` element and its passwords.
fn base(file: &str) -> (Dict, Vec<u8>, [Option<&'static str>; 3]) {
    match file {
        "r4rc4" => {
            let (d, id, _) = super::vector("r4rc4");
            (d, id, [Some("user4"), Some("owner4"), None])
        }
        "r3" => {
            let (d, id, _) = super::vector("r3");
            (d, id, [Some("user3"), Some("owner3"), None])
        }
        "r5" => (
            vector("r5").0,
            Vec::new(),
            [Some("user5"), Some("owner5"), None],
        ),
        _ => (
            vector("r6").0,
            Vec::new(),
            [Some("user6"), Some("owner6"), None],
        ),
    }
}

/// What an unlock gave, compared whole: who, the file key, the scheme, the permissions and the
/// `/Perms` check, or the error; and
/// its (MD5, RC4, SHA-2, AES) counts.
type Whole = (
    Result<(Unlock, Vec<u8>, crate::Scheme, u32, PermsCheck), CryptError>,
    [u32; 4],
);

fn whole(d: &Dict, id: &[u8], password: Option<&str>) -> Whole {
    let c = Counting::default();
    let r = unlock(d, id, password, &c, &c).map(|h| {
        let who = h.unlocked_by();
        let (p, check) = (h.permissions(), h.perms_check());
        (who, h.file_key().to_vec(), h.scheme().clone(), p, check)
    });
    (r, [c.md5.get(), c.rc4.get(), c.sha.get(), c.aes.get()])
}

/// For each key the handler reads (and the dictionary `/Length` of `/V` 4 and 5, `Foo`, `/CF`'s
/// `Other` and a `/CF` entry's `AuthEvent`, which it doesn't), in the encryption dictionary,
/// `/CF` and the `/CF` entry `/StdCF`: file, the key's path, its value `a` and another value
/// `b`. `/Length` is read for `/V 2` only, so `r3` (`/V 2`) has its row.
const REPEATS: &str = "\
r5,r4rc4 | Filter | /Standard /Foo
r5 | V | 5 4
r4rc4 | V | 4 2
r5 | R | 5 6
r4rc4 | R | 4 3
r5 | Length | 256 40
r4rc4 | Length | 128 40
r3 | Length | 128 40
r5,r4rc4 | P | -4 -8
r5 | O | = #11*48
r5 | U | = #22*48
r4rc4 | O | = #11*32
r4rc4 | U | = #22*32
r5 | OE | = #33*32
r5 | UE | = #44*32
r5 | Perms | = #55*16
r5,r4rc4 | EncryptMetadata | true false
r5,r4rc4 | CF | = cf:CFM=/None
r5,r4rc4 | StmF | /StdCF /Identity
r5,r4rc4 | StrF | /StdCF /Identity
r5,r4rc4 | EFF | /StdCF /Identity
r5,r4rc4 | Foo | 1 2
r5,r4rc4 | CF.StdCF | = e:CFM=/None
r5,r4rc4 | CF.Other | 1 2
r5 | CF.StdCF.CFM | /AESV3 /None
r4rc4 | CF.StdCF.CFM | /V2 /AESV2
r5 | CF.StdCF.Length | 32 16
r4rc4 | CF.StdCF.Length | 16 5
r5,r4rc4 | CF.StdCF.AuthEvent | /DocOpen /EFOpen
r6 | O | = #11*48
r6 | U | = #22*48
r6 | R | 6 5
r6 | P | -4 -3392
r6 | Perms | = #55*16";

/// ADR 0033 Enforcement 3 (P22): for each row of `REPEATS`, each shape of the key's entries
/// (letters in file order: `a`, `b`, `n` null, `d` a dictionary, `s` a 1025-byte string) and
/// each password (user, owner, none), `unlock` gives what it gives on the dictionary rebuilt
/// from `Dict::get`'s answer, the work counts included. It compares with `Dict::get`'s
/// answer, not with "first" or "last", so it holds whatever jpdf-syntax's rule reads. Revision
/// 6's rows take four shapes, and the outcome of each rebuilt or one-entry dictionary is
/// computed once (each revision 6 unlock runs Algorithm 2.B).
#[test]
fn repeats_read_as_the_rebuilt_dictionary() {
    let shapes = "aa ab ba na an nn ad da as sa aba bab abn";
    let (mut compared, mut opened, mut not_first) = (0, 0, 0);
    let mut seen: std::collections::HashMap<String, Whole> = std::collections::HashMap::new();
    let mut once = |d: &Dict, id: &[u8], pw: Option<&str>| {
        let k = format!("{d:?} {id:?} {pw:?}");
        seen.entry(k).or_insert_with(|| whole(d, id, pw)).clone()
    };
    let rows = REPEATS.lines().flat_map(|row| {
        let (files, rest) = row.split_once(" | ").unwrap_or_default();
        files.split(',').map(move |file| (file, rest, row))
    });
    for (file, rest, row) in rows {
        let f: Vec<&str> = rest.split(" | ").collect();
        let path: Vec<&str> = f[0].split('.').collect();
        let (d, id, passwords) = base(file);
        let ab: Vec<&str> = f[1].split(' ').collect();
        let pick = |c: char| match c {
            'a' => item(&d, &path, ab[0]),
            'b' => item(&d, &path, ab[1]),
            'n' => Object::Null,
            'd' => item(&d, &path, "d"),
            _ => item(&d, &path, "#01*1025"),
        };
        let row_shapes = if file == "r6" { "ab ba an na" } else { shapes };
        for shape in row_shapes.split(' ') {
            let values: Vec<Object> = shape.chars().map(pick).collect();
            let repeat = with_entries(&d, &path, &values);
            let rebuilt = rebuilt(&d, &path, &values);
            assert_ne!(repeat, rebuilt, "{row} {shape}: a repeat");
            let first = with_entries(&d, &path, values.get(..1).unwrap_or(&[]));
            for pw in passwords {
                let got = whole(&repeat, &id, pw);
                assert_eq!(got, once(&rebuilt, &id, pw), "{row} {shape} {pw:?}");
                compared += 1;
                opened += usize::from(got.0.is_ok());
                not_first += usize::from(got != once(&first, &id, pw));
            }
        }
    }
    // 40 rows of 13 shapes and 5 rows of 4, each with 3 passwords. 776 of the 1 620 unlocks
    // open, and 779 read otherwise than the dictionary with the first entry alone (a test
    // that only built repeats read as their first entry couldn't tell the rules apart); both
    // counts are this crate's, pinned so that a change of reading shows here (#912's engine
    // table moved them from 763 and 793: a 1025-byte `/O` or `/U` and a `/Length` of 16 now
    // open; #881's from 772 and 783: both engines open a `/V2` filter's `/Length` that is a
    // dictionary or a string (`r234_table`), so in `r4rc4`'s `/StdCF` `/Length` row the shapes
    // `ad` and `as` now open with the user and the owner password (still read otherwise than
    // `/Length 16` alone, which sets no `CryptFilterLength`), and with no password `ad`, `da`,
    // `as` and `sa` now give `PasswordRequired` as the first entry alone does, where they were
    // `Malformed`).
    assert_eq!(compared, (40 * 13 + 5 * 4) * 3);
    assert_eq!((compared, opened, not_first), (1620, 776, 779));
}

/// The entry bound counts stored entries, a repeat included (ADR 0033 Enforcement 3), in the
/// encryption dictionary, `/CF` and the `/CF` entry `/StdCF`, for revisions 4 and 5: 64 stored
/// entries with one repeated key read as the 63-entry dictionary rebuilt from `Dict::get`'s
/// answer, whichever entry is the good one, and 65 with one repeat are `Malformed` whatever
/// the 64-entry rebuilt dictionary does (it opens when the good entry is the last). Columns:
/// file, the repeated key's path, a good value and a value that fails.
#[test]
fn the_entry_bound_counts_a_repeat() {
    let over = Err(CryptError::Malformed(
        "dictionary with more than 64 entries",
    ));
    let rows = "r5 | P | -4 /Wrong; r5 | CF.StdCF | = 1; r5 | CF.StdCF.CFM | /AESV3 /Foo;\
        r4rc4 | P | -4 /Wrong; r4rc4 | CF.StdCF | = 1; r4rc4 | CF.StdCF.CFM | /V2 /Foo";
    for row in rows.split(';') {
        let f: Vec<&str> = row.split(" | ").map(str::trim).collect();
        let path: Vec<&str> = f[1].split('.').collect();
        let (d, id, passwords) = base(f[0]);
        let ab: Vec<&str> = f[2].split(' ').collect();
        let (good, bad) = (item(&d, &path, ab[0]), item(&d, &path, ab[1]));
        let inner = path.get(..path.len().saturating_sub(1)).unwrap_or(&[]);
        let padded = |values: &[Object], stored: usize| {
            let mut x = with_entries(&d, &path, values);
            if let Some(t) = at_mut(&mut x, inner) {
                let mut i = 0;
                while t.0.len() < stored {
                    t.0.push((format!("X{i}").into_bytes(), Object::Integer(0)));
                    i += 1;
                }
            }
            x
        };
        for (values, opens) in [([bad.clone(), good.clone()], true), ([good, bad], false)] {
            let at64 = padded(&values, 64);
            let rebuilt = rebuilt(&at64, &path, &values);
            assert_eq!(at(&at64, inner).map(|t| t.0.len()), Some(64), "{row}");
            assert_eq!(at(&rebuilt, inner).map(|t| t.0.len()), Some(63), "{row}");
            let at65 = padded(&values, 65);
            let rebuilt64 = padded(values.get(1..).unwrap_or(&[]), 64);
            for pw in passwords {
                let got = whole(&at64, &id, pw);
                assert_eq!(got, whole(&rebuilt, &id, pw), "{row} 64 {pw:?}");
                let unlocked = got.0.as_ref().map(|r| r.0);
                assert_eq!(unlocked.is_ok(), opens && pw.is_some(), "{row} 64 {pw:?}");
                let got = whole(&at65, &id, pw);
                assert_eq!((got.0.map(|r| r.0), got.1), (over.clone(), [0; 4]), "{row}");
                // The 64-entry dictionary that holds the last entry alone reads as the 63.
                assert_eq!(
                    whole(&rebuilt64, &id, pw),
                    whole(&rebuilt, &id, pw),
                    "{row}"
                );
            }
        }
    }
}
