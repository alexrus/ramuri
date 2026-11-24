//! Foreground process inspection (macOS libc).

use std::ffi::{CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// Longest label kept; the UI truncates further for display.
pub const LABEL_MAX_BYTES: usize = 1024;

/// The process's command line from `KERN_PROCARGS2`: argv joined by
/// spaces, argv[0] reduced to its basename, capped at 1024 bytes.
pub fn command_line(pid: i32) -> Option<String> {
    let args = procargs(pid)?;
    let argv = parse_procargs(&args)?;
    let mut line = String::new();
    for (i, arg) in argv.iter().enumerate() {
        let arg = String::from_utf8_lossy(arg);
        if i == 0 {
            line.push_str(arg.rsplit('/').next().unwrap_or(&arg));
        } else {
            line.push(' ');
            line.push_str(&arg);
        }
        if line.len() > LABEL_MAX_BYTES {
            break;
        }
    }
    let line = cap(line, LABEL_MAX_BYTES);
    (!line.trim().is_empty()).then_some(line)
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
