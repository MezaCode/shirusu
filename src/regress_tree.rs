//! Proofs for round 1 (folder panel). Every test asserts the CORRECT behaviour.
use super::*;

fn root(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("prove-tree-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The panel says "Only the first 10000 are shown": they must be the first.
#[test]
fn l17_a_cut_listing_shows_the_first_entries() {
    let d = root("big");
    for i in 0..MAX_ENTRIES + 500 {
        std::fs::write(d.join(format!("f{i:05}")), "").unwrap();
    }
    std::fs::create_dir(d.join("zzz_dir")).unwrap();
    let l = list(&d);
    let _ = std::fs::remove_dir_all(&d);
    assert!(l.more && l.entries.len() == MAX_ENTRIES);
    let names: HashSet<_> = l.entries.iter().map(|e| e.name.clone()).collect();
    let missing: Vec<_> = (0..MAX_ENTRIES - 1).map(|i| format!("f{i:05}")).filter(|n| !names.contains(n)).collect();
    println!("folder shown: {}; {} of the first files missing, e.g. {:?}", names.contains("zzz_dir"), missing.len(), missing.first());
    assert!(names.contains("zzz_dir") && missing.is_empty());
}

/// Refreshing (done on every window focus) must not start a thread per folder.
#[test]
fn l21_refresh_uses_few_threads() {
    let d = root("thr");
    let big = d.join("big");
    std::fs::create_dir(&big).unwrap();
    for i in 0..5000 {
        std::fs::write(big.join(format!("f{i}")), "").unwrap();
    }
    let ctx = egui::Context::default();
    let mut t = Tree::new(d.clone(), &ctx);
    for i in 0..400 {
        let p = d.join(format!("d{i}"));
        std::os::unix::fs::symlink(&big, &p).unwrap();
        t.open.insert(p.clone());
        t.lists.insert(p, Listing::default());
    }
    let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
    let before = threads();
    let mut most = before;
    t.refresh(&ctx);
    for _ in 0..200 {
        most = most.max(threads());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    for _ in 0..600 {
        t.receive(&ctx);
        if t.pending.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&d);
    println!("threads: {before} before, up to {most} after one refresh of 400 unfolded folders");
    assert!(most - before <= 32, "{} threads at once", most - before);
}
