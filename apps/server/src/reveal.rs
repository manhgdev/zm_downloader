//! Shows finished files in the OS file manager (app mode only). The caller never supplies a path: the server
//! resolves the job's own file, checks it lies inside the data directory and builds a fixed command line
//! (no shell, no interpolation).
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What to hand to the OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Select the file in the file manager.
    Reveal,
    /// Open the file with the default application.
    Open,
    /// Open a folder.
    Folder,
}

/// Whether this build can launch a file manager (phones cannot).
pub const fn supported() -> bool {
    !cfg!(any(target_os = "ios", target_os = "android"))
}

/// The program and arguments that perform `action` on the absolute `path` on `os` (a `std::env::consts::OS`
/// value), or `None` where nothing can be launched. Pure, so it can be tested without starting anything.
pub fn command(os: &str, action: Action, path: &Path) -> Option<(&'static str, Vec<OsString>)> {
    if !path.is_absolute() {
        return None;
    }
    let arg = |p: &Path| p.as_os_str().to_owned();
    match os {
        "macos" => Some((
            "open",
            match action {
                Action::Reveal => vec!["-R".into(), arg(path)],
                Action::Open | Action::Folder => vec![arg(path)],
            },
        )),
        "windows" => Some(match action {
            // `/select,<path>` is one argument; explorer does its own parsing of it.
            Action::Reveal => {
                let mut a = OsString::from("/select,");
                a.push(path);
                ("explorer", vec![a])
            }
            Action::Folder => ("explorer", vec![arg(path)]),
            Action::Open => (
                "rundll32",
                vec!["url.dll,FileProtocolHandler".into(), arg(path)],
            ),
        }),
        "linux" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" | "solaris" | "illumos" => {
            let target = match action {
                // There is no portable "select" on Linux: open the containing folder.
                Action::Reveal => path.parent()?,
                Action::Open | Action::Folder => path,
            };
            Some(("xdg-open", vec![arg(target)]))
        }
        _ => None,
    }
}

/// `path` resolved (symlinks included) if it exists and lies inside `root`.
pub fn inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let real = path.canonicalize().ok()?;
    real.starts_with(&root).then_some(real)
}

/// The path to hand to the OS: Windows dislikes the `\\?\` form `canonicalize` returns.
pub fn shown(original: &Path, resolved: PathBuf) -> PathBuf {
    if cfg!(windows) {
        std::path::absolute(original).unwrap_or(resolved)
    } else {
        resolved
    }
}

/// Launches `action` detached. `ZM_REVEAL_DRY_RUN=1` skips the launch (tests).
pub fn run(action: Action, path: &Path) -> Result<(), &'static str> {
    let (program, args) = command(std::env::consts::OS, action, path).ok_or("UNSUPPORTED")?;
    if std::env::var("ZM_REVEAL_DRY_RUN").is_ok_and(|v| v == "1") {
        return Ok(());
    }
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "REVEAL")?;
    // Reap the launcher in the background so it never lingers as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Vec<OsString>) -> Vec<String> {
        v.into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    #[cfg(unix)]
    fn commands_never_go_through_a_shell() {
        let file = Path::new("/data/7/1/clip $(rm -rf ~) & \"x\".mp4");
        let (p, a) = command("macos", Action::Reveal, file).unwrap();
        assert_eq!(
            (p, s(a)),
            ("open", vec!["-R".into(), file.display().to_string()])
        );
        let (p, a) = command("macos", Action::Open, file).unwrap();
        assert_eq!((p, s(a)), ("open", vec![file.display().to_string()]));
        let (p, a) = command("linux", Action::Reveal, file).unwrap();
        assert_eq!((p, s(a)), ("xdg-open", vec!["/data/7/1".into()]));
        let (p, a) = command("linux", Action::Open, file).unwrap();
        assert_eq!((p, s(a)), ("xdg-open", vec![file.display().to_string()]));
        let (p, a) = command("linux", Action::Folder, Path::new("/data")).unwrap();
        assert_eq!((p, s(a)), ("xdg-open", vec!["/data".into()]));
        let (p, a) = command("macos", Action::Folder, Path::new("/data")).unwrap();
        assert_eq!((p, s(a)), ("open", vec!["/data".into()]));
    }

    #[test]
    fn windows_selects_with_one_argument() {
        // `is_absolute` is platform specific, so this shape is only checked where it applies.
        if cfg!(windows) {
            let file = Path::new(r"C:\Users\me\Downloads\ZM\a b.mp4");
            let (p, a) = command("windows", Action::Reveal, file).unwrap();
            assert_eq!(p, "explorer");
            assert_eq!(s(a), vec![format!("/select,{}", file.display())]);
            let (p, a) = command("windows", Action::Open, file).unwrap();
            assert_eq!(p, "rundll32");
            assert_eq!(s(a)[0], "url.dll,FileProtocolHandler");
        }
    }

    #[test]
    fn relative_paths_and_unknown_systems_are_refused() {
        assert!(command("macos", Action::Reveal, Path::new("clip.mp4")).is_none());
        assert!(command("linux", Action::Reveal, Path::new("-rf/clip.mp4")).is_none());
        assert!(command("ios", Action::Reveal, Path::new("/a/b")).is_none());
        assert!(command("android", Action::Folder, Path::new("/a/b")).is_none());
    }

    #[test]
    fn only_files_inside_the_data_dir_pass() {
        let base = std::env::temp_dir().join(format!("zm-test-reveal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("data");
        std::fs::create_dir_all(root.join("1")).unwrap();
        std::fs::create_dir_all(base.join("other")).unwrap();
        let (inner, outer) = (root.join("1/a.mp4"), base.join("other/b.mp4"));
        std::fs::write(&inner, b"x").unwrap();
        std::fs::write(&outer, b"x").unwrap();
        assert!(inside(&root, &inner).is_some());
        assert!(inside(&root, &outer).is_none());
        // `..` segments and missing files do not get through either
        assert!(inside(&root, &root.join("1/../../other/b.mp4")).is_none());
        assert!(inside(&root, &root.join("1/missing.mp4")).is_none());
        // a sibling that merely shares the name prefix is not inside
        std::fs::create_dir_all(base.join("data-evil")).unwrap();
        std::fs::write(base.join("data-evil/c.mp4"), b"x").unwrap();
        assert!(inside(&root, &base.join("data-evil/c.mp4")).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outer, root.join("1/link.mp4")).unwrap();
            assert!(
                inside(&root, &root.join("1/link.mp4")).is_none(),
                "symlinks out of the data dir"
            );
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
