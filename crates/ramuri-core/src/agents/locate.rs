//! Find the process hosting a live session: read `sessions/<pid>.json`,
//! check the pid still is that session, then classify its host app.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::model::{AgentHost, HostPlace};

/// Most parent hops followed when looking for the host app.
const MAX_CHAIN: usize = 32;
/// Slack between process start and the session's `startedAt`.
pub(crate) const START_SLACK_SECS: i64 = 5;

/// What the OS tells about one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub ppid: u32,
    pub sid: i32,
    /// `None` when the OS won't tell (another user's process).
    pub start_secs: Option<i64>,
    pub tty: Option<String>,
    pub path: Option<PathBuf>,
}

/// Process lookup, faked in tests.
pub trait ProcTable {
    fn info(&self, pid: u32) -> Option<ProcInfo>;
    /// Every running pid; empty when unknown.
    fn pids(&self) -> Vec<u32> {
        Vec::new()
    }
    /// Working folder of `pid`; `None` when unknown.
    fn cwd(&self, _pid: u32) -> Option<PathBuf> {
        None
    }
}

/// Process table backed by macOS libproc.
pub struct MacProcTable;

#[cfg(target_os = "macos")]
impl ProcTable for MacProcTable {
    fn info(&self, pid: u32) -> Option<ProcInfo> {
        use std::ffi::{c_void, CStr};

        let raw_pid = libc::c_int::try_from(pid).ok()?;
        // SAFETY: proc_bsdinfo is plain data; zeroed is a valid value.
        let mut bsd: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        // SAFETY: buffer is a valid proc_bsdinfo of `size` bytes.
        let got = unsafe {
            libc::proc_pidinfo(
                raw_pid,
                libc::PROC_PIDTBSDINFO,
                0,
                &mut bsd as *mut _ as *mut c_void,
                size,
            )
        };
        if got != size {
            // Another user's process (e.g. Terminal.app's root `login`): the
            // full info is denied, the short one only gives the parent.
            return short_info(raw_pid).map(|ppid| ProcInfo {
                ppid,
                sid: session_id_of(raw_pid),
                start_secs: None,
                tty: None,
                path: pid_path(raw_pid),
            });
        }

        // e_tdev is NODEV (all ones) when the process has no controlling tty.
        let tty = if bsd.e_tdev == u32::MAX {
            None
        } else {
            // SAFETY: devname returns null or a NUL-terminated static buffer.
            let name = unsafe { libc::devname(bsd.e_tdev as libc::dev_t, libc::S_IFCHR) };
            if name.is_null() {
                None
            } else {
                // SAFETY: non-null, NUL-terminated; copied before any other call.
                let name = unsafe { CStr::from_ptr(name) }
                    .to_string_lossy()
                    .into_owned();
                Some(format!("/dev/{name}"))
            }
        };

        Some(ProcInfo {
            ppid: bsd.pbi_ppid,
            sid: session_id_of(raw_pid),
            start_secs: i64::try_from(bsd.pbi_start_tvsec).ok(),
            tty,
            path: pid_path(raw_pid),
        })
    }

    fn pids(&self) -> Vec<u32> {
        use std::ffi::c_void;
        // SAFETY: a null buffer asks only for the count.
        let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        let Ok(n) = usize::try_from(n) else {
            return Vec::new();
        };
        // Room for processes started since the count.
        let mut buf = vec![0 as libc::c_int; n + 64];
        let bytes = libc::c_int::try_from(std::mem::size_of_val(buf.as_slice())).unwrap_or(0);
        // SAFETY: buf is writable for `bytes` bytes.
        let got = unsafe { libc::proc_listallpids(buf.as_mut_ptr() as *mut c_void, bytes) };
        buf.truncate(usize::try_from(got).unwrap_or(0).min(buf.len()));
        buf.into_iter()
            .filter_map(|p| u32::try_from(p).ok())
            .filter(|p| *p > 0)
            .collect()
    }

    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let raw_pid = libc::c_int::try_from(pid).ok()?;
        // SAFETY: proc_vnodepathinfo is plain data; zeroed is a valid value.
        let mut vi: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
        // SAFETY: buffer is a valid proc_vnodepathinfo of `size` bytes.
        let got = unsafe {
            libc::proc_pidinfo(
                raw_pid,
                libc::PROC_PIDVNODEPATHINFO,
                0,
                &mut vi as *mut _ as *mut std::ffi::c_void,
                size,
            )
        };
        if got != size {
            return None;
        }
        // vip_path is a MAXPATHLEN byte buffer, NUL-terminated.
        let raw: Vec<u8> = vi
            .pvi_cdir
            .vip_path
            .iter()
            .flatten()
            .map(|c| *c as u8)
            .take_while(|b| *b != 0)
            .collect();
        (!raw.is_empty()).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&raw)))
    }
}

/// Parent pid from the short BSD info, readable for any user's process.
#[cfg(target_os = "macos")]
fn short_info(pid: libc::c_int) -> Option<u32> {
    // SAFETY: proc_bsdshortinfo is plain data; zeroed is a valid value.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    // SAFETY: buffer is a valid proc_bsdshortinfo of `size` bytes.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            &mut info as *mut _ as *mut std::ffi::c_void,
            size,
        )
    };
    (got == size).then_some(info.pbsi_ppid)
}

#[cfg(target_os = "macos")]
fn pid_path(pid: libc::c_int) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: buf is writable for buf.len() bytes.
    let n = unsafe {
        libc::proc_pidpath(
            pid,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            buf.len() as u32,
        )
    };
    (n > 0).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..n as usize])))
}

#[cfg(target_os = "macos")]
fn session_id_of(pid: libc::c_int) -> i32 {
    // SAFETY: getsid has no memory-safety preconditions.
    unsafe { libc::getsid(pid) }
}

#[cfg(not(target_os = "macos"))]
impl ProcTable for MacProcTable {
    fn info(&self, _pid: u32) -> Option<ProcInfo> {
        None
    }
}

/// One entry of `<claude_dir>/sessions/*.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionProc {
    pub pid: u32,
    pub session_id: String,
    pub entrypoint: Option<String>,
    pub host_session_id: Option<String>,
    pub started_at_ms: i64,
}

/// Read every valid session file; unreadable, non-JSON or incomplete ones are skipped.
pub fn read_session_procs(sessions_dir: &Path) -> Vec<SessionProc> {
    let Ok(entries) = std::fs::read_dir(sessions_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let (Some(pid), Some(session_id)) = (
            v.get("pid").and_then(|x| x.as_u64()),
            v.get("sessionId").and_then(|x| x.as_str()),
        ) else {
            continue;
        };
        let Ok(pid) = u32::try_from(pid) else {
            continue;
        };
        let text_field = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
        out.push(SessionProc {
            pid,
            session_id: session_id.to_string(),
            entrypoint: text_field("entrypoint"),
            host_session_id: text_field("hostSessionId"),
            started_at_ms: v.get("startedAt").and_then(|x| x.as_i64()).unwrap_or(0),
        });
    }
    out
}

fn is_local_id(id: &str) -> bool {
    id.strip_prefix("local_").is_some_and(|rest| {
        (1..=64).contains(&rest.len())
            && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// Host of the live session `session_id`, or `None` when it is not running.
pub fn locate(claude_dir: &Path, session_id: &str, procs: &dyn ProcTable) -> Option<AgentHost> {
    let session = read_session_procs(&claude_dir.join("sessions"))
        .into_iter()
        .filter(|s| s.session_id == session_id)
        .max_by_key(|s| s.started_at_ms)?;
    let info = live_info(&session, procs)?;
    let place = classify(&session, &info, procs);
    Some(AgentHost {
        pid: session.pid,
        sid: info.sid,
        place,
    })
}

/// Ids of the sessions in `<claude_dir>/sessions` whose process still runs.
pub fn live_session_ids(claude_dir: &Path, procs: &dyn ProcTable) -> HashSet<String> {
    read_session_procs(&claude_dir.join("sessions"))
        .into_iter()
        .filter(|s| live_info(s, procs).is_some())
        .map(|s| s.session_id)
        .collect()
}

/// The session's process, when its pid is alive and still that session.
fn live_info(session: &SessionProc, procs: &dyn ProcTable) -> Option<ProcInfo> {
    let info = procs.info(session.pid)?;
    // A start after the session's (or an unknown one) means a reused pid.
    if info.start_secs? > session.started_at_ms / 1000 + START_SLACK_SECS {
        return None;
    }
    Some(info)
}

fn classify(session: &SessionProc, info: &ProcInfo, procs: &dyn ProcTable) -> HostPlace {
    if session.entrypoint.as_deref() == Some("claude-desktop") {
        if let Some(id) = session
            .host_session_id
            .as_deref()
            .filter(|id| is_local_id(id))
        {
            return HostPlace::ClaudeDesktop {
                local_id: id.to_string(),
            };
        }
    }
    chain_place(info, procs)
}

/// Host app found by walking the parent chain of `info`.
fn chain_place(info: &ProcInfo, procs: &dyn ProcTable) -> HostPlace {
    let mut pid = info.ppid;
    for _ in 0..MAX_CHAIN {
        if pid <= 1 {
            break;
        }
        let Some(parent) = procs.info(pid) else { break };
        if let Some(path) = parent.path.as_ref().map(|p| p.to_string_lossy()) {
            if path.contains("/Terminal.app/") {
                return match &info.tty {
                    Some(tty) => HostPlace::TerminalApp { tty: tty.clone() },
                    None => HostPlace::Other,
                };
            }
            if path.contains("/Visual Studio Code.app/") {
                return HostPlace::VsCode;
            }
        }
        pid = parent.ppid;
    }
    HostPlace::Other
}

/// Host of the Codex process `pid` (named by a hook), or `None` when it is
/// dead. The desktop app is told by `originator`; CLI sessions by the chain.
/// A TUI can hand its session to a background `codex app-server`, which then
/// runs the hooks: with no tty and no host in its chain, the host is that of
/// the one Codex TUI working in `cwd`, when there is exactly one.
pub fn locate_codex(
    pid: u32,
    originator: Option<&str>,
    _source: Option<&str>,
    cwd: Option<&Path>,
    procs: &dyn ProcTable,
) -> Option<AgentHost> {
    let info = procs.info(pid)?;
    if originator.is_some_and(|o| o.contains("desktop")) {
        return Some(AgentHost {
            pid,
            sid: info.sid,
            place: HostPlace::CodexDesktop,
        });
    }
    let place = chain_place(&info, procs);
    if place == HostPlace::Other && info.tty.is_none() {
        if let Some((tui, tui_info)) = cwd.and_then(|c| codex_tui_in(c, procs)) {
            return Some(AgentHost {
                pid: tui,
                sid: tui_info.sid,
                place: chain_place(&tui_info, procs),
            });
        }
    }
    Some(AgentHost {
        pid,
        sid: info.sid,
        place,
    })
}

/// The only process named `codex` with a tty whose working folder is `cwd`.
fn codex_tui_in(cwd: &Path, procs: &dyn ProcTable) -> Option<(u32, ProcInfo)> {
    let mut found = procs.pids().into_iter().filter_map(|p| {
        let info = procs.info(p)?;
        let named_codex = info.path.as_ref()?.file_name()? == "codex";
        (named_codex && info.tty.is_some() && procs.cwd(p).as_deref() == Some(cwd))
            .then_some((p, info))
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}
