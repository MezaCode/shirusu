//! Reading and writing files: encoding detection, BOM handling, line endings.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Eol {
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    pub fn as_str(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::CrLf => "CRLF",
            Eol::Cr => "CR",
        }
    }
    pub fn long_label(self) -> &'static str {
        match self {
            Eol::Lf => "Unix (LF)",
            Eol::CrLf => "Windows (CR LF)",
            Eol::Cr => "Macintosh (CR)",
        }
    }
}

pub struct Loaded {
    /// Text with every line ending normalised to `\n`.
    pub text: String,
    pub encoding: &'static Encoding,
    pub bom: bool,
    pub eol: Eol,
    /// The file mixed several line-ending styles.
    pub mixed_eol: bool,
    /// Bytes that could not be decoded were replaced with U+FFFD.
    pub decode_errors: bool,
    pub stamp: Option<Stamp>,
    pub read_only: bool,
    /// Of the bytes on disk, see `sum`.
    pub sum: u64,
}

/// What `sum` begins with.
pub const NO_BYTES: u64 = 0xcbf29ce484222325;

/// Tells contents of a file apart. Always the same, unlike the hashes of the
/// library, and it can go on where it stopped.
pub fn sum(before: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(before, |n, b| (n ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// Identifies one state of a file on disk, to notice changes made elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    mtime: Option<SystemTime>,
    len: u64,
    ino: u64,
}

impl Stamp {
    fn of(m: &std::fs::Metadata) -> Stamp {
        use std::os::unix::fs::MetadataExt;
        // Times before 1970 cannot be written to the session file: they become
        // ones in the far future, which are as good for noticing a change.
        let mtime = m.modified().ok().map(|t| match SystemTime::UNIX_EPOCH.duration_since(t) {
            Ok(before) if !before.is_zero() => SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1 << 40) + before,
            _ => t,
        });
        Stamp { mtime, len: m.len(), ino: m.ino() }
    }
}

impl Stamp {
    pub fn len(&self) -> u64 {
        self.len
    }

    /// It is the same file, whatever is in it.
    pub fn same_node(&self, o: &Stamp) -> bool {
        self.ino == o.ino
    }
}

/// The bytes from one place in a file to another.
pub fn read_part(path: &Path, from: u64, to: u64) -> std::io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let f = std::fs::File::open(path)?;
    let mut b = vec![0; (to - from) as usize];
    f.read_exact_at(&mut b, from)?;
    Ok(b)
}

/// The file's current stamp, or `None` when it does not exist (or cannot be reached).
pub fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| Stamp::of(&m))
}

/// Files bigger than this are refused instead of exhausting memory.
const MAX_FILE: u64 = 1 << 30;

/// Read a regular file of at most `limit` bytes. Devices, pipes and folders
/// are refused: they can block forever or never end.
pub fn read_regular(path: &Path, limit: u64) -> std::io::Result<(Vec<u8>, std::fs::Metadata)> {
    use std::io::{Error, ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    // Non-blocking, so that opening a pipe returns at once.
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "this is not a regular file"));
    }
    let too_big = || Error::new(ErrorKind::FileTooLarge, format!("the file is larger than {} MB", limit >> 20));
    if meta.len() > limit {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    // What is added while reading belongs to the next time. (Files in /proc say 0.)
    f.take(if meta.len() > 0 { meta.len() } else { limit + 1 }).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(too_big());
    }
    Ok((bytes, meta))
}

/// Read a file from disk, guessing its encoding unless one is forced.
pub fn load(path: &Path, forced: Option<&'static Encoding>) -> std::io::Result<Loaded> {
    let (bytes, meta) = read_regular(path, MAX_FILE)?;
    let mut loaded = decode(&bytes, forced);
    loaded.stamp = Some(Stamp::of(&meta));
    loaded.read_only = meta.permissions().readonly();
    Ok(loaded)
}

pub fn decode(bytes: &[u8], forced: Option<&'static Encoding>) -> Loaded {
    let (encoding, bom_len) = match forced {
        Some(enc) => {
            // Still skip a BOM that matches the forced encoding.
            match Encoding::for_bom(bytes) {
                Some((b, len)) if b == enc => (enc, len),
                _ => (enc, 0),
            }
        }
        None => detect(bytes),
    };
    let body = &bytes[bom_len..];
    let (decoded, decode_errors) = encoding.decode_without_bom_handling(body);
    let (text, eol, mixed_eol) = normalize_eol(&decoded);
    Loaded {
        text,
        encoding,
        bom: bom_len > 0,
        eol,
        mixed_eol,
        decode_errors,
        stamp: None,
        read_only: false,
        sum: sum(NO_BYTES, bytes),
    }
}

/// The encoding these bytes would be opened with.
pub fn guess(bytes: &[u8]) -> &'static Encoding {
    detect(bytes).0
}

/// Returns the encoding and the length of the BOM to skip.
fn detect(bytes: &[u8]) -> (&'static Encoding, usize) {
    if let Some((enc, len)) = Encoding::for_bom(bytes) {
        return (enc, len);
    }
    if let Some(enc) = guess_utf16_without_bom(bytes) {
        return (enc, 0);
    }
    // Japanese mail encoding: plain ASCII bytes, switched by escape codes.
    let iso2022 = [&b"\x1b$B"[..], b"\x1b$@", b"\x1b(J", b"\x1b(I"];
    if bytes.is_ascii() && bytes.contains(&0x1b) && iso2022.iter().any(|e| bytes.windows(3).any(|w| w == *e)) {
        let enc = encoding_rs::ISO_2022_JP;
        // Without other letters they are codes for something else.
        if enc.decode_without_bom_handling_and_without_replacement(bytes).is_some_and(|t| !t.is_ascii()) {
            return (enc, 0);
        }
    }
    if std::str::from_utf8(bytes).is_ok() {
        return (UTF_8, 0);
    }
    // A file may be valid UTF-8 except for a sequence cut at the end of a
    // truncated file; check the bulk of it.
    if bytes.len() > 4 {
        if let Err(e) = std::str::from_utf8(bytes) {
            let (before, rest) = bytes.split_at(e.valid_up_to());
            // A single byte and else only ASCII: an old file that ends in é, à
            // or ß, unless it is one that hardly ends a word there (Â Ã Ä Å â ð).
            let old = before.is_ascii() && rest.len() == 1 && !matches!(rest[0], 0xc2..=0xc5 | 0xe2 | 0xf0);
            if e.valid_up_to() + 4 >= bytes.len() && e.error_len().is_none() && !old {
                return (UTF_8, 0);
            }
        }
    }
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    // 4 MB are enough, but from where it stops being plain ASCII.
    let plain = bytes.iter().position(|b| !b.is_ascii()).unwrap_or(0);
    let from = if bytes.len() > 4 << 20 { plain.saturating_sub(1024) } else { 0 };
    let sample = &bytes[from..bytes.len().min(from + (4 << 20))];
    det.feed(sample, from + sample.len() == bytes.len());
    let enc = det.guess(None, chardetng::Utf8Detection::Allow);
    // It reads all of gb18030, but cannot write it.
    if enc == encoding_rs::GBK && enc.encode(&enc.decode_without_bom_handling(bytes).0).2 {
        let (t, bad) = encoding_rs::GB18030.decode_without_bom_handling(bytes);
        if !bad && encoding_rs::GB18030.encode(&t).0 == bytes {
            return (encoding_rs::GB18030, 0);
        }
    }
    (enc, 0)
}

/// UTF-16 text without a BOM shows up as a NUL in every other byte.
fn guess_utf16_without_bom(bytes: &[u8]) -> Option<&'static Encoding> {
    let sample = &bytes[..bytes.len().min(4096) & !1];
    if sample.len() < 4 {
        return None;
    }
    let pairs = sample.len() / 2;
    let (mut even_nul, mut odd_nul) = (0, 0);
    for pair in sample.chunks_exact(2) {
        if pair[0] == 0 {
            even_nul += 1;
        }
        if pair[1] == 0 {
            odd_nul += 1;
        }
    }
    let threshold = pairs * 6 / 10;
    if odd_nul > threshold && even_nul < pairs / 10 {
        Some(UTF_16LE)
    } else if even_nul > threshold && odd_nul < pairs / 10 {
        Some(UTF_16BE)
    } else {
        None
    }
}

fn normalize_eol(s: &str) -> (String, Eol, bool) {
    let b = s.as_bytes();
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let mut i = 0;
    while let Some(off) = memchr2(b'\r', b'\n', &b[i..]) {
        let j = i + off;
        if b[j] == b'\r' {
            if b.get(j + 1) == Some(&b'\n') {
                crlf += 1;
                i = j + 2;
                continue;
            }
            cr += 1;
        } else {
            lf += 1;
        }
        i = j + 1;
    }
    let eol = if crlf >= lf && crlf >= cr && crlf > 0 {
        Eol::CrLf
    } else if cr > lf && cr > crlf {
        Eol::Cr
    } else {
        Eol::Lf
    };
    let kinds = (crlf > 0) as u8 + (lf > 0) as u8 + (cr > 0) as u8;
    if crlf == 0 && cr == 0 {
        return (s.to_owned(), eol, false);
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.char_indices().peekable();
    let mut last = 0;
    while let Some((idx, c)) = chars.next() {
        if c == '\r' {
            out.push_str(&s[last..idx]);
            out.push('\n');
            if let Some(&(_, '\n')) = chars.peek() {
                chars.next();
                last = idx + 2;
            } else {
                last = idx + 1;
            }
        }
    }
    out.push_str(&s[last..]);
    (out, eol, kinds > 1)
}

fn memchr2(a: u8, b: u8, hay: &[u8]) -> Option<usize> {
    hay.iter().position(|&c| c == a || c == b)
}

#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    /// Characters that the chosen encoding cannot represent.
    Unmappable(&'static str),
    /// Another program changed the file since the caller looked at it.
    Changed,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Io(e) => write!(f, "{e}"),
            SaveError::Changed => write!(f, "another program changed it meanwhile"),
            SaveError::Unmappable(enc) => write!(
                f,
                "This file contains characters that {enc} cannot store. Convert it to UTF-8 first (Encoding menu)."
            ),
        }
    }
}

/// Encode text (with `\n` line endings) for writing.
pub fn encode(text: &str, encoding: &'static Encoding, bom: bool, eol: Eol) -> Result<Vec<u8>, SaveError> {
    let converted;
    let text = if eol == Eol::Lf {
        text
    } else {
        converted = text.replace('\n', eol.as_str());
        &converted
    };
    let mut out = Vec::with_capacity(text.len() + 4);
    if encoding == UTF_16LE || encoding == UTF_16BE {
        let le = encoding == UTF_16LE;
        if bom {
            out.extend_from_slice(if le { &[0xFF, 0xFE] } else { &[0xFE, 0xFF] });
        }
        for unit in text.encode_utf16() {
            out.extend_from_slice(&if le { unit.to_le_bytes() } else { unit.to_be_bytes() });
        }
        return Ok(out);
    }
    if encoding == UTF_8 {
        if bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(text.as_bytes());
        return Ok(out);
    }
    let mut encoder = encoding.new_encoder();
    let mut buf = vec![0u8; encoder.max_buffer_length_from_utf8_without_replacement(text.len()).unwrap_or(text.len() * 4 + 16)];
    let (result, _read, written) = encoder.encode_from_utf8_without_replacement(text, &mut buf, true);
    match result {
        encoding_rs::EncoderResult::InputEmpty => {
            buf.truncate(written);
            // Some are quietly replaced by a relative: half-width kana, `¥`.
            if encoding.is_single_byte() || encoding.decode_without_bom_handling(&buf).0 == text {
                Ok(buf)
            } else {
                Err(SaveError::Unmappable(encoding.name()))
            }
        }
        _ => Err(SaveError::Unmappable(encoding.name())),
    }
}

/// A name nobody can predict, for temporary and backup files.
pub fn random_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let r = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", r(), r())
}

/// Create a new file only we can read. Fails if anything (a symlink included)
/// already has that name.
fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// Write a private file (settings, backups) through a temporary one.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_file_name(format!(".{}.tmp", random_name()));
    let r = create_private(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_data())).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Write bytes safely: write a temporary file next to the target, then
/// rename it over the original, keeping the original's permissions. If
/// anything goes wrong (a full disk, say) the original is left as it was.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<Option<Stamp>, SaveError> {
    write_if(path, bytes, None)
}

/// The same, but only if the file is still as it was `seen` (`Some(None)`: not
/// there). Asked right before it is replaced: writing a big file takes a while.
pub fn write_if(path: &Path, bytes: &[u8], seen: Option<Option<Stamp>>) -> Result<Option<Stamp>, SaveError> {
    use std::io::{Error, ErrorKind};
    use std::os::unix::fs::{MetadataExt, fchown};
    let target = real_target(path);
    let dir = target.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let tmp = dir.join(format!(".shirusu-{}.tmp", random_name()));
    let changed = || seen.is_some_and(|s| stamp(&target) != s);
    let meta = std::fs::metadata(&target).ok();
    if let Some(m) = &meta {
        if !m.is_file() {
            return Err(SaveError::Io(Error::new(ErrorKind::InvalidInput, "this is not a regular file")));
        }
        if m.permissions().readonly() {
            return Err(SaveError::Io(Error::new(ErrorKind::PermissionDenied, "the file is read-only")));
        }
    }
    // A new one gets the rights that are usual in its folder.
    let made = if meta.is_some() { create_private(&tmp) } else { std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) };
    let mut f = match made {
        Ok(f) => f,
        // The folder may not be writable even though the file is.
        Err(e) if meta.is_some() && matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem | ErrorKind::Unsupported) => {
            if changed() {
                return Err(SaveError::Changed);
            }
            return write_in_place(&target, bytes).map(Some).map_err(SaveError::Io);
        }
        Err(e) => return Err(SaveError::Io(e)),
    };
    let attempt = (|| -> std::io::Result<bool> {
        f.write_all(bytes)?;
        if let Some(m) = &meta {
            let mine = f.metadata()?;
            // Replacing the file would break hard links or change its owner.
            let owner_kept = (mine.uid(), mine.gid()) == (m.uid(), m.gid()) || fchown(&f, Some(m.uid()), Some(m.gid())).is_ok();
            if m.nlink() > 1 || !owner_kept {
                return Ok(false);
            }
            drop_acl(&f);
            // Some network and phone folders refuse this.
            if f.set_permissions(m.permissions()).is_err() && mine.mode() != m.mode() {
                return Ok(false);
            }
            if !copy_acl(&target, &f) || !copy_attributes(&target, &f) {
                return Ok(false);
            }
        }
        synced(f.sync_all())?;
        if changed() {
            return Ok(false);
        }
        match std::fs::rename(&tmp, &target) {
            // Such as a file that is a mount point: it can only be written to.
            Err(e) if meta.is_some() && matches!(e.raw_os_error(), Some(libc::EBUSY | libc::EXDEV | libc::EPERM | libc::EACCES | libc::ENOTSUP)) => Ok(false),
            r => r.map(|()| true),
        }
    })();
    if !matches!(attempt, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    // Of what was written here, not of what is there by now.
    let stamp = if attempt.map_err(SaveError::Io)? {
        f.metadata().ok().map(|m| Stamp::of(&m))
    } else if changed() {
        return Err(SaveError::Changed);
    } else {
        Some(write_in_place(&target, bytes).map_err(SaveError::Io)?)
    };
    if let Ok(d) = std::fs::File::open(&dir) {
        let _ = d.sync_all();
    }
    Ok(stamp)
}

/// Whether the user may change this file. One that is not there counts as writable.
pub fn can_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return true };
    // SAFETY: a string that ends with a zero.
    if unsafe { libc::faccessat(libc::AT_FDCWD, p.as_ptr(), libc::W_OK, libc::AT_EACCESS) } == 0 {
        return true;
    }
    !matches!(std::io::Error::last_os_error().raw_os_error(), Some(libc::EACCES | libc::EPERM | libc::EROFS))
}

/// The file that is really written: links are followed, also one whose file
/// does not exist yet.
fn real_target(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    for _ in 0..40 {
        if let Ok(real) = std::fs::canonicalize(&p) {
            return real;
        }
        let Ok(to) = std::fs::read_link(&p) else { break };
        p = p.parent().map(|d| d.join(&to)).unwrap_or(to);
    }
    p
}

/// Give the new file the original's own attributes (tags, comments, where it
/// was downloaded from) and security label.
fn copy_attributes(from: &Path, to: &std::fs::File) -> bool {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    let Ok(path) = std::ffi::CString::new(from.as_os_str().as_bytes()) else { return true };
    let mut names = vec![0u8; 65536];
    // SAFETY: a valid C string, and a buffer of the length given.
    let n = unsafe { libc::listxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len()) };
    if n <= 0 {
        return true;
    }
    names.truncate(n as usize);
    let mut value = vec![0u8; 65536];
    for name in names.split_inclusive(|&b| b == 0) {
        let label = name == b"security.selinux\0";
        if !name.starts_with(b"user.") && !label {
            continue;
        }
        let Ok(name) = std::ffi::CStr::from_bytes_with_nul(name) else { continue };
        // SAFETY: as above.
        let copied = unsafe {
            let n = libc::getxattr(path.as_ptr(), name.as_ptr(), value.as_mut_ptr().cast(), value.len());
            n < 0 || libc::fsetxattr(to.as_raw_fd(), name.as_ptr(), value.as_ptr().cast(), n as usize, 0) == 0
        };
        if !copied && !label {
            return false;
        }
    }
    true
}

/// Give the new file the original's access control list, if it has one.
fn copy_acl(from: &Path, to: &std::fs::File) -> bool {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    let Ok(path) = std::ffi::CString::new(from.as_os_str().as_bytes()) else { return true };
    let name = c"system.posix_acl_access";
    let mut buf = vec![0u8; 65536];
    // SAFETY: valid C strings, and a buffer of the length given.
    unsafe {
        let n = libc::getxattr(path.as_ptr(), name.as_ptr(), buf.as_mut_ptr().cast(), buf.len());
        n <= 0 || libc::fsetxattr(to.as_raw_fd(), name.as_ptr(), buf.as_ptr().cast(), n as usize, 0) == 0
    }
}

/// Rights that a new file gets from its folder.
fn drop_acl(f: &std::fs::File) {
    use std::os::fd::AsRawFd;
    // SAFETY: a valid C string.
    unsafe { libc::fremovexattr(f.as_raw_fd(), c"system.posix_acl_access".as_ptr()) };
}

/// Overwrite a file without replacing it, putting the old contents back if
/// writing fails half-way.
fn write_in_place(target: &Path, bytes: &[u8]) -> std::io::Result<Stamp> {
    use std::io::{Seek, SeekFrom};
    let (old, _) = read_regular(target, MAX_FILE)?;
    let mut f = std::fs::OpenOptions::new().write(true).open(target)?;
    let mut put = |data: &[u8]| -> std::io::Result<Stamp> {
        f.seek(SeekFrom::Start(0))?;
        f.write_all(data)?;
        f.set_len(data.len() as u64)?;
        synced(f.sync_all())?;
        f.metadata().map(|m| Stamp::of(&m))
    };
    put(bytes).inspect_err(|_| {
        let _ = put_back(target, &old);
    })
}

/// Not every file system can be told to write to the disk at once.
fn synced(r: std::io::Result<()>) -> std::io::Result<()> {
    r.or_else(|e| if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOTSUP | libc::ENOSYS)) { Ok(()) } else { Err(e) })
}

fn put_back(target: &Path, old: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).open(target)?;
    f.write_all(old)?;
    f.set_len(old.len() as u64)?;
    f.sync_all()
}

/// Encodings offered in the Encoding menu, grouped like Notepad++.
pub const CHARSET_GROUPS: &[(&str, &[&str])] = &[
    ("Arabic", &["windows-1256", "ISO-8859-6"]),
    ("Baltic", &["windows-1257", "ISO-8859-4", "ISO-8859-13"]),
    ("Celtic", &["ISO-8859-14"]),
    ("Central European", &["windows-1250", "ISO-8859-2"]),
    ("Chinese", &["GBK", "gb18030", "Big5"]),
    ("Cyrillic", &["windows-1251", "KOI8-R", "KOI8-U", "ISO-8859-5", "IBM866", "x-mac-cyrillic"]),
    ("Greek", &["windows-1253", "ISO-8859-7"]),
    ("Hebrew", &["windows-1255", "ISO-8859-8", "ISO-8859-8-I"]),
    ("Japanese", &["Shift_JIS", "EUC-JP", "ISO-2022-JP"]),
    ("Korean", &["EUC-KR"]),
    ("Nordic", &["ISO-8859-10"]),
    ("Romanian", &["ISO-8859-16"]),
    ("South European", &["ISO-8859-3"]),
    ("Thai", &["windows-874"]),
    ("Turkish", &["windows-1254"]),
    ("Vietnamese", &["windows-1258"]),
    ("Western European", &["windows-1252", "ISO-8859-15", "macintosh"]),
];

/// A friendly name for the status bar.
pub fn encoding_label(enc: &'static Encoding, bom: bool) -> String {
    if enc == UTF_8 {
        if bom { "UTF-8 BOM".into() } else { "UTF-8".into() }
    } else if enc == UTF_16LE {
        if bom { "UTF-16 LE BOM".into() } else { "UTF-16 LE".into() }
    } else if enc == UTF_16BE {
        if bom { "UTF-16 BE BOM".into() } else { "UTF-16 BE".into() }
    } else {
        enc.name().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_roundtrip() {
        let l = decode(b"a\r\nb\r\nc", None);
        assert_eq!(l.text, "a\nb\nc");
        assert_eq!(l.eol, Eol::CrLf);
        assert!(!l.mixed_eol);
        let out = encode(&l.text, l.encoding, l.bom, l.eol).unwrap();
        assert_eq!(out, b"a\r\nb\r\nc");
    }

    #[test]
    fn utf16_bom_roundtrip() {
        let src = encode("héllo\nwörld", UTF_16LE, true, Eol::CrLf).unwrap();
        let l = decode(&src, None);
        assert_eq!(l.encoding, UTF_16LE);
        assert!(l.bom);
        assert_eq!(l.text, "héllo\nwörld");
        assert_eq!(encode(&l.text, l.encoding, l.bom, l.eol).unwrap(), src);
    }

    #[test]
    fn utf16_without_bom() {
        let src = encode("plain ascii text here", UTF_16BE, false, Eol::Lf).unwrap();
        assert_eq!(decode(&src, None).encoding, UTF_16BE);
    }

    #[test]
    fn legacy_detect_and_unmappable() {
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode("Привет, как дела? Это проверка кодировки.");
        let l = decode(&bytes, None);
        assert_eq!(l.encoding.name(), "windows-1251");
        assert!(matches!(encode("日本", encoding_rs::WINDOWS_1252, false, Eol::Lf), Err(SaveError::Unmappable(_))));
    }

    #[test]
    fn mixed_and_cr() {
        let l = decode(b"a\rb\rc\n", None);
        assert_eq!(l.text, "a\nb\nc\n");
        assert_eq!(l.eol, Eol::Cr);
        assert!(l.mixed_eol);
    }
}

#[cfg(test)]
mod disk_tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shirusu-io-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saving_keeps_mode_links_and_leaves_nothing_behind() {
        let d = dir("save");
        let f = d.join("a.txt");
        std::fs::write(&f, "old").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&f, d.join("link")).unwrap();
        write_atomic(&d.join("link"), b"new").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&f).unwrap().mode() & 0o777, 0o600);
        assert!(d.join("link").is_symlink());
        // Hard links stay linked.
        std::fs::hard_link(&f, d.join("hard")).unwrap();
        write_atomic(&f, b"x").unwrap();
        assert_eq!(std::fs::read(d.join("hard")).unwrap(), b"x");
        // Read-only files are refused.
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(write_atomic(&f, b"no").is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"x");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn devices_and_pipes_are_refused() {
        assert!(load(Path::new("/dev/zero"), None).is_err());
        let d = dir("fifo");
        let p = d.join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&p).status().unwrap().success());
        assert!(load(&p, None).is_err());
        assert!(read_regular(&d, 10).is_err());
        std::fs::write(d.join("big"), "12345").unwrap();
        assert!(read_regular(&d.join("big"), 4).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_private_file_never_follows_a_planted_link() {
        let d = dir("plant");
        std::fs::write(d.join("victim"), "safe").unwrap();
        symlink(d.join("victim"), d.join("tmp")).unwrap();
        assert!(create_private(&d.join("tmp")).is_err());
        assert_eq!(std::fs::read(d.join("victim")).unwrap(), b"safe");
        let _ = std::fs::remove_dir_all(d);
    }
}
