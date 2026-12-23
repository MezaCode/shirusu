//! Proofs for round 1 (session store). Every test asserts the CORRECT behaviour.
use super::*;

fn root(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("prove-state-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A tab with undecodable bytes, edited, must still warn after a restart.
/// (`x\xc3` : UTF-8 cut in the middle, which is detected as UTF-8.)
#[test]
fn m11_decode_errors_survive_a_restart() {
    let r = root("dec");
    let f = r.join("a.txt");
    std::fs::write(&f, b"plain text that was cut \xe2\x82").unwrap();
    let mut d = Document::open(&f).unwrap();
    assert!(d.decode_errors, "test setup");
    d.insert_block("x");
    let mut a = Store::open_in(r.join("s"));
    a.save(&[d], 0, &[], 1).unwrap();
    drop(a);
    let got = Store::open_in(r.join("s")).load(true);
    assert!(got.docs[0].decode_errors, "the warning that saving replaces bytes is lost");
}

/// Same cause: `mixed_eol` is not stored either.
#[test]
fn m11_related_mixed_eol_survives_a_restart() {
    let r = root("eol");
    let f = r.join("a.txt");
    std::fs::write(&f, "a\r\nb\nc\r\n").unwrap();
    let mut d = Document::open(&f).unwrap();
    assert!(d.mixed_eol, "test setup");
    d.insert_block("x");
    let mut a = Store::open_in(r.join("s"));
    a.save(&[d], 0, &[], 1).unwrap();
    drop(a);
    assert!(Store::open_in(r.join("s")).load(true).docs[0].mixed_eol);
}
