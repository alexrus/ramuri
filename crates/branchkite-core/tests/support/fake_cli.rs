//! Fake generator CLIs: `/bin/sh` scripts that record how they were called.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Writes an executable `/bin/sh` script `dir/name` that saves its argv to
/// `dir/args.txt` (NUL-separated, so an empty argument stays visible) and its
/// stdin to `dir/stdin.txt`, then runs `script` with stdin replayed from
/// `stdin.txt`. Returns the script's path.
pub fn fake_cli(dir: &Path, name: &str, script: &str) -> PathBuf {
    let d = dir.to_str().expect("utf-8 temp path");
    let body = format!(
        "#!/bin/sh\n\
         d='{d}'\n\
         : > \"$d/args.txt\"\n\
         for a in \"$@\"; do printf '%s\\0' \"$a\" >> \"$d/args.txt\"; done\n\
         cat > \"$d/stdin.txt\"\n\
         exec < \"$d/stdin.txt\"\n\
         {script}\n"
    );
    let path = dir.join(name);
    fs::write(&path, body).expect("write fake cli");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake cli");
    path
}

/// Writes an executable `/bin/sh` script `dir/name` that only runs `script`:
/// stdin is not saved first, so `cat` streams stdin straight to stdout.
pub fn fake_cli_streaming(dir: &Path, name: &str, script: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("write fake cli");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake cli");
    path
}

/// The argv a fake CLI in `dir` recorded (without the program name).
pub fn recorded_args(dir: &Path) -> Vec<String> {
    let raw = fs::read(dir.join("args.txt")).expect("read args.txt");
    let mut args: Vec<String> = raw
        .split(|b| *b == 0)
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    // The trailing NUL leaves one empty tail.
    args.pop();
    args
}

/// The stdin a fake CLI in `dir` recorded.
pub fn recorded_stdin(dir: &Path) -> String {
    fs::read_to_string(dir.join("stdin.txt")).expect("read stdin.txt")
}
