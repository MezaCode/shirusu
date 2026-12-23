//! Saving a file that belongs to the administrator. The desktop asks for the
//! password; this program never sees it and never runs as administrator itself.

use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `$1`: the file, `$2`: how many bytes come in, `$3`: the file as it was when
/// the user agreed. A copy next to the file gets the new text and takes its
/// place when all of it has arrived and it has the same owner and permissions.
const SCRIPT: &str = r#"
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
LC_ALL=C
export LC_ALL
umask 077
fail() { echo "$1" >&2; exit 3; }
same() {
    [ ! -L "$1" ] || fail "it is a link now"
    [ -f "$1" ] || fail "it is not a regular file any more"
    [ "$(stat -c '%d:%i:%s:%.9Y:%.9Z:%h' -- "$1")" = "$2" ] || fail "another program changed the file meanwhile"
}
access() {
    stat -c '%u:%g:%a:%C' -- "$1" 2>/dev/null
    case "$(ls -ldn -- "$1")" in
        ??????????+*) getfacl -cnp -- "$1" ;;
    esac
}
same "$1" "$3"
new=$(mktemp -- "${1%/*}/.shirusu-XXXXXXXXXX")
trap 'rm -f -- "$new"' EXIT
trap 'fail "it was interrupted"' HUP INT TERM
if command -v setfacl >/dev/null; then setfacl -b -- "$new" 2>/dev/null || true; fi
cp --attributes-only --preserve=all --no-dereference -- "$1" "$new"
old_access=$(access "$1") || fail "its permissions could not be read"
new_access=$(access "$new") || fail "its permissions could not be read"
[ "$old_access" = "$new_access" ] || fail "its permissions could not be kept"
cat > "$new"
[ "$(stat -c %s -- "$new")" = "$2" ] || fail "the text did not arrive completely"
sync -- "$new"
same "$1" "$3"
trap '' HUP INT TERM
mv -fT -- "$new" "$1"
"#;

/// The real file behind a path, if an administrator may write it without a
/// trick: nobody else can put something different in its place meanwhile.
pub fn target(path: &Path) -> Result<PathBuf, String> {
    let real = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let m = std::fs::symlink_metadata(&real).map_err(|e| e.to_string())?;
    if !m.is_file() {
        return Err("this is not a regular file".into());
    }
    if m.nlink() > 1 {
        return Err("this file has a second name (a hard link), which saving would break".into());
    }
    if m.mode() & 0o6000 != 0 || has_capabilities(&real) {
        return Err("this program runs with special rights, which saving would remove".into());
    }
    for dir in real.ancestors().skip(1) {
        let m = std::fs::symlink_metadata(dir).map_err(|e| e.to_string())?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err(format!("other users can change the folder {}", dir.display()));
        }
    }
    Ok(real)
}

fn has_capabilities(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(p) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return true };
    // SAFETY: two strings that end with a zero; only the size is asked for.
    unsafe { libc::getxattr(p.as_ptr(), c"security.capability".as_ptr(), std::ptr::null_mut(), 0) > 0 }
}

/// Tells whether a file is still the same one, unchanged.
pub fn state(real: &Path) -> Option<String> {
    let m = std::fs::symlink_metadata(real).ok()?;
    // The way `stat` writes times before 1970.
    let time = |s: i64, n: i64| if s < 0 && n > 0 { format!("{}{}.{:09}", if s == -1 { "-" } else { "" }, s + 1, 1_000_000_000 - n) } else { format!("{s}.{n:09}") };
    Some(format!("{}:{}:{}:{}:{}:{}", m.dev(), m.ino(), m.size(), time(m.mtime(), m.mtime_nsec()), time(m.ctime(), m.ctime_nsec()), m.nlink()))
}

/// Asks for the password and waits for it: call it on a thread of its own.
pub fn save(real: &Path, state: &str, bytes: &[u8]) -> Result<(), String> {
    run(Path::new("/usr/bin/pkexec"), real, state, bytes)
}

fn run(pkexec: &Path, real: &Path, state: &str, bytes: &[u8]) -> Result<(), String> {
    let mut child = Command::new(pkexec)
        .args(["/bin/sh", "-c", SCRIPT, "shirusu-save"])
        .arg(real)
        .arg(bytes.len().to_string())
        .arg(state)
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "the program “pkexec” is needed for that (package polkit)".to_string() } else { e.to_string() })?;
    // Fails when the password was not given; the exit code says so.
    let sent = child.stdin.take().map(|mut i| i.write_all(bytes));
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => sent.unwrap_or(Ok(())).map_err(|e| e.to_string()),
        Some(126 | 127) => Err("the administrator password was not given, or could not be asked for".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("it did not work").to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Only whose folder it is is checked, so no real password is needed.
    #[test]
    fn whole_or_not_at_all() {
        let d = std::env::temp_dir().join(format!("shirusu-admin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // Stands in for pkexec: runs the command as it is.
        let ok = d.join("yes");
        std::fs::write(&ok, "#!/bin/sh\nexec \"$@\"\n").unwrap();
        let no = d.join("no");
        std::fs::write(&no, "#!/bin/sh\nexit 126\n").unwrap();
        let cut = d.join("cut");
        std::fs::write(&cut, "#!/bin/sh\nhead -c 3 | \"$@\"\n").unwrap();
        for p in [&ok, &no, &cut] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let f = d.join("-a \"b\" $(touch x) 'c'.conf");
        std::fs::write(&f, "old").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
        let go = |by: &Path, f: &Path, t: &[u8]| run(by, f, &state(f).unwrap(), t);
        go(&ok, &f, b"new text\n").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new text\n");
        assert_eq!(std::fs::metadata(&f).unwrap().mode() & 0o777, 0o640);
        go(&ok, &f, b"").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"");
        go(&ok, &f, b"kept").unwrap();
        assert!(go(&no, &f, b"x").unwrap_err().contains("password"));
        // Cut off on the way: nothing changes.
        assert!(go(&cut, &f, b"much longer").unwrap_err().contains("completely"));
        // Changed by someone else since the user agreed.
        let old = state(&f).unwrap();
        std::fs::write(&f, "theirs").unwrap();
        assert!(run(&ok, &f, &old, b"mine").unwrap_err().contains("another program"));
        assert_eq!(std::fs::read(&f).unwrap(), b"theirs");
        // The same while the text is on its way.
        let slow = d.join("slow");
        std::fs::write(&slow, format!("#!/bin/sh\n(cat; sleep 0.5; echo x >> '{}') | \"$@\"\n", d.join("plain").display())).unwrap();
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(d.join("plain"), "a").unwrap();
        assert!(go(&slow, &d.join("plain"), b"mine").unwrap_err().contains("another program"));
        assert_eq!(std::fs::read(d.join("plain")).unwrap(), b"ax\n");
        // A link put there afterwards is not followed.
        std::os::unix::fs::symlink(&f, d.join("link")).unwrap();
        assert!(go(&ok, &d.join("link"), b"x").unwrap_err().contains("link"));
        assert_eq!(std::fs::read(&f).unwrap(), b"theirs");
        assert!(run(&ok, &d, &state(&d).unwrap(), b"x").unwrap_err().contains("regular"));
        // Rights that new files in the folder get are not given to this one.
        let acl = |args: &[&str]| Command::new("setfacl").args(args).arg(&d).output().is_ok_and(|o| o.status.success());
        if acl(&["-d", "-m", "u:65534:rwx"]) {
            go(&ok, &f, b"secret").unwrap();
            let out = Command::new("getfacl").arg("-cnp").arg(&f).output().unwrap();
            assert!(!String::from_utf8_lossy(&out.stdout).contains("65534"));
            assert_eq!(std::fs::metadata(&f).unwrap().mode() & 0o777, 0o640);
        }
        assert!(!std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".shirusu")), "nothing left behind");
        // A second name would be lost.
        std::fs::hard_link(&f, d.join("twin")).unwrap();
        assert!(target(&f).unwrap_err().contains("second name"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn only_safe_places() {
        assert_eq!(target(Path::new("/etc/passwd")).unwrap(), Path::new("/etc/passwd"));
        assert!(target(Path::new("/etc")).is_err());
        let mine = std::env::temp_dir().join(format!("shirusu-admin-x{}", std::process::id()));
        std::fs::write(&mine, "").unwrap();
        assert!(target(&mine).unwrap_err().contains("other users"));
        std::fs::remove_file(&mine).unwrap();
    }
}
