//! Foreground process inspection (macOS libc).

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Longest label kept; the UI truncates further for display.
pub const LABEL_MAX_BYTES: usize = 1024;

/// The process's command line from `KERN_PROCARGS2`: argv joined by
/// spaces, argv[0] reduced to its basename, capped at 1024 bytes.
pub fn command_line(pid: i32) -> Option<String> {
    let args = procargs(pid)?;
    let argv: Vec<String> = parse_procargs(&args)?
        .into_iter()
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let base = std::cell::OnceCell::new();
    let is_file = |p: &str| {
        let path = std::path::Path::new(p);
        if path.is_absolute() {
            return path.is_file();
        }
        // Relative scripts resolve against the process's own cwd.
        base.get_or_init(|| cwd(pid))
            .as_ref()
            .is_some_and(|d: &PathBuf| d.join(path).is_file())
    };
    let start = label_start(&argv, &is_file);
    let mut line = String::new();
    for (i, arg) in argv[start..].iter().enumerate() {
        if i == 0 {
            line.push_str(basename(arg));
        } else {
            line.push(' ');
            line.push_str(arg);
        }
        if line.len() > LABEL_MAX_BYTES {
            break;
        }
    }
    let line = cap(line, LABEL_MAX_BYTES);
    (!line.trim().is_empty()).then_some(line)
}

/// Interpreters whose script, when given as a file path, names the command.
const INTERPRETERS: &[&str] = &[
    "node", "python", "python3", "ruby", "perl", "bash", "sh", "zsh",
];

fn basename(arg: &str) -> &str {
    arg.rsplit('/').next().unwrap_or(arg)
}

/// Index in `argv` where the shown command starts. `env` and its
/// `VAR=x` / flag arguments are skipped; an interpreter followed by an
/// existing script file is dropped, so `node /opt/homebrew/bin/npm run dev`
/// shows as `npm run dev` (argv[0] is shown by basename).
fn label_start(argv: &[String], is_file: &dyn Fn(&str) -> bool) -> usize {
    let mut start = 0;
    if argv.first().is_some_and(|a| basename(a) == "env") {
        // `-u NAME` takes the next argument; `-uNAME` is a single one.
        let mut i = 1;
        while let Some(a) = argv.get(i) {
            if !a.starts_with('-') && !a.contains('=') {
                break;
            }
            i += if a == "-u" { 2 } else { 1 };
        }
        if i >= argv.len() {
            return 0;
        }
        start = i;
    }
    let is_interpreter = argv
        .get(start)
        .is_some_and(|a| INTERPRETERS.contains(&basename(a)));
    if is_interpreter {
        if let Some(script) = argv.get(start + 1) {
            if !script.starts_with('-') && is_file(script) {
                return start + 1;
            }
        }
    }
    start
}

/// How long a foreground label is reused before `KERN_PROCARGS2` is read
/// again.
pub const LABEL_TTL: Duration = Duration::from_secs(5);

/// Foreground labels by process group, so a poll does not re-read the
/// process arguments of a long-running command every time.
#[derive(Default)]
pub struct LabelCache {
    entries: HashMap<i32, (Instant, String)>,
}

impl LabelCache {
    /// The label of `pgid`: cached if read less than `LABEL_TTL` ago, else
    /// `read()` and stored.
    pub fn get(&mut self, pgid: i32, now: Instant, read: impl FnOnce() -> String) -> String {
        if let Some((at, label)) = self.entries.get(&pgid) {
            if now.saturating_duration_since(*at) < LABEL_TTL {
                return label.clone();
            }
        }
        let label = read();
        self.entries.insert(pgid, (now, label.clone()));
        label
    }

    /// Forget groups that are not in front any more.
    pub fn retain(&mut self, live: &HashSet<i32>) {
        self.entries.retain(|pgid, _| live.contains(pgid));
    }
}

/// The process name (`proc_name`, at most 32 bytes).
pub fn proc_name(pid: i32) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is valid for `buf.len()` bytes.
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    let name = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
    (!name.is_empty()).then_some(name)
}

/// Command line, else process name, else `"?"`.
pub fn label(pid: i32) -> String {
    command_line(pid)
        .or_else(|| proc_name(pid))
        .unwrap_or_else(|| "?".to_string())
}

/// The process's current directory (`proc_pidinfo` `PROC_PIDVNODEPATHINFO`).
pub fn cwd(pid: i32) -> Option<PathBuf> {
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: plain C struct; all-zero is a valid value.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is valid for `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    // SAFETY: `vip_path` is a contiguous `[[c_char; 32]; 32]` (MAXPATHLEN bytes).
    let path: &[u8; 1024] = unsafe { &*(&info.pvi_cdir.vip_path as *const _ as *const [u8; 1024]) };
    let path = CStr::from_bytes_until_nul(path).ok()?.to_bytes();
    (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path)))
}

/// Raw `KERN_PROCARGS2` buffer of `pid`.
fn procargs(pid: i32) -> Option<Vec<u8>> {
    let mut argmax: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
    // SAFETY: `argmax` is valid for `size` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            2,
            (&mut argmax as *mut libc::c_int).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || argmax <= 0 {
        return None;
    }
    let mut buf = vec![0u8; argmax as usize];
    let mut size = buf.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    // SAFETY: `buf` is valid for `size` bytes.
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    buf.truncate(size);
    Some(buf)
}

/// `KERN_PROCARGS2` layout: `argc` (native i32), exec path, NUL padding,
/// then `argc` NUL-terminated arguments (environment follows).
fn parse_procargs(buf: &[u8]) -> Option<Vec<&[u8]>> {
    let argc = i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?);
    if argc <= 0 {
        return None;
    }
    let rest = &buf[4..];
    let exec_end = rest.iter().position(|&b| b == 0)?;
    let mut rest = &rest[exec_end..];
    let start = rest.iter().position(|&b| b != 0)?;
    rest = &rest[start..];
    let mut argv = Vec::with_capacity(argc as usize);
    for _ in 0..argc {
        if rest.is_empty() {
            break;
        }
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        argv.push(&rest[..end]);
        rest = rest.get(end + 1..).unwrap_or(&[]);
    }
    (!argv.is_empty()).then_some(argv)
}

/// Cuts `s` to at most `max` bytes on a char boundary.
fn cap(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(argv: &[&str], files: &[&str]) -> Vec<String> {
        let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
        let start = label_start(&argv, &|p| files.contains(&p));
        argv[start..].to_vec()
    }

    #[test]
    fn label_strips_interpreter_for_scripts() {
        let npm = "/opt/homebrew/bin/npm";
        assert_eq!(
            shown(&["node", npm, "run", "dev"], &[npm]),
            ["/opt/homebrew/bin/npm", "run", "dev"]
        );
        assert_eq!(
            shown(&["/usr/local/bin/node", "server.js"], &["server.js"]),
            ["server.js"]
        );
        assert_eq!(
            shown(
                &["/usr/bin/env", "FOO=1", "-i", "node", npm, "run", "dev"],
                &[npm]
            ),
            [npm, "run", "dev"]
        );
        assert_eq!(shown(&["env", "FOO=1", "make"], &[]), ["make"]);
        // Not an existing file: the interpreter stays.
        assert_eq!(shown(&["node", "gone.js"], &[]), ["node", "gone.js"]);
        // Not an interpreter: unchanged.
        assert_eq!(
            shown(&["make", "Makefile"], &["Makefile"]),
            ["make", "Makefile"]
        );
        // Bare env: unchanged.
        assert_eq!(shown(&["env"], &[]), ["env"]);
    }

    #[test]
    fn env_unset_option_skipped() {
        let want = ["npm", "run", "dev"];
        assert_eq!(shown(&["env", "-u", "FOO", "npm", "run", "dev"], &[]), want);
        assert_eq!(shown(&["env", "-uFOO", "npm", "run", "dev"], &[]), want);
    }

    #[test]
    fn label_cache_reuses_within_ttl() {
        let t0 = Instant::now();
        let mut c = LabelCache::default();
        assert_eq!(c.get(10, t0, || "a".into()), "a");
        assert_eq!(c.get(10, t0 + Duration::from_secs(1), || "b".into()), "a");
        assert_eq!(c.get(10, t0 + Duration::from_secs(6), || "b".into()), "b");
    }

    #[test]
    fn label_cache_retain_drops_gone() {
        let t0 = Instant::now();
        let mut c = LabelCache::default();
        c.get(10, t0, || "a".into());
        c.retain(&HashSet::new());
        assert_eq!(c.get(10, t0 + Duration::from_secs(1), || "b".into()), "b");
    }

    #[test]
    fn label_keeps_python_module() {
        assert_eq!(
            shown(&["python3", "-m", "http.server"], &["-m"]),
            ["python3", "-m", "http.server"]
        );
    }

    fn procargs_buf(exec: &str, argv: &[&str]) -> Vec<u8> {
        let mut b = (argv.len() as i32).to_ne_bytes().to_vec();
        b.extend_from_slice(exec.as_bytes());
        b.extend_from_slice(&[0, 0, 0, 0]);
        for a in argv {
            b.extend_from_slice(a.as_bytes());
            b.push(0);
        }
        b.extend_from_slice(b"HOME=/x\0");
        b
    }

    #[test]
    fn parses_argv_without_env() {
        let buf = procargs_buf(
            "/usr/bin/npm",
            &["/usr/local/bin/node", "npm", "run", "dev"],
        );
        let argv = parse_procargs(&buf).unwrap();
        assert_eq!(
            argv,
            vec![&b"/usr/local/bin/node"[..], b"npm", b"run", b"dev"]
        );
    }

    #[test]
    fn parse_rejects_garbage() {
        assert_eq!(parse_procargs(&[]), None);
        assert_eq!(parse_procargs(&0i32.to_ne_bytes()), None);
        assert_eq!(parse_procargs(&1i32.to_ne_bytes()), None);
    }

    #[test]
    fn cap_on_char_boundary() {
        assert_eq!(cap("abc".into(), 5), "abc");
        assert_eq!(cap("aăb".into(), 2), "a");
        assert_eq!(cap("aăb".into(), 3), "aă");
        let long = "ș".repeat(600);
        let capped = cap(long, LABEL_MAX_BYTES);
        assert_eq!(capped.len(), LABEL_MAX_BYTES);
    }
}
