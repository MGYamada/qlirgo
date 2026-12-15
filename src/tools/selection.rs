//! Resolve exactly one selected auxiliary, without execution fallback.

use crate::report::Diagnostic;
use std::fs;
use std::path::{Path, PathBuf};

fn error(id: &str, category: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(id, category, message)
}

fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| {
        if !metadata.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

fn search_path() -> impl Iterator<Item = PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|directory| directory.is_absolute())
        .collect::<Vec<_>>()
        .into_iter()
}

// Linux resolves /proc/self/exe before returning current_exe. Recover a
// symlink launch only if its path actually resolves to this executable.
fn launch_directory(resolved: &Path) -> Option<PathBuf> {
    let argument = PathBuf::from(std::env::args_os().next()?);
    let launch = if argument.parent()?.as_os_str().is_empty() {
        search_path()
            .map(|directory| directory.join(&argument))
            .find(|path| executable(path))?
    } else {
        argument
    };
    if fs::canonicalize(&launch).ok()? != resolved {
        return None;
    }
    fs::canonicalize(launch.parent()?).ok()
}

pub(super) fn find_tool(tool_name: &str, explicit: Option<&Path>) -> Result<PathBuf, Diagnostic> {
    if let Some(path) = explicit {
        if executable(path) {
            return fs::canonicalize(path).map_err(|e| {
                error(
                    "tool_missing",
                    "tool",
                    format!("Cannot resolve selected {tool_name}: {e}"),
                )
            });
        }
        return Err(error(
            "tool_missing",
            "tool",
            format!("The explicit {tool_name} path is not an executable file."),
        ));
    }
    let name = if cfg!(windows) {
        format!("{tool_name}.exe")
    } else {
        tool_name.to_owned()
    };
    let image = std::env::current_exe().and_then(fs::canonicalize).ok();
    let bundle = image.as_deref().and_then(Path::parent);
    let launch = image.as_deref().and_then(launch_directory);
    for directory in bundle
        .into_iter()
        .chain(launch.as_deref().filter(|dir| Some(*dir) != bundle))
    {
        let sibling = directory.join(&name);
        if executable(&sibling) {
            return fs::canonicalize(&sibling).map_err(|failure| {
                error(
                    "tool_missing",
                    "tool",
                    format!("Cannot resolve sibling {tool_name}: {failure}"),
                )
            });
        }
    }
    for directory in search_path() {
        let candidate = directory.join(&name);
        if executable(&candidate) {
            return fs::canonicalize(&candidate).map_err(|e| {
                error(
                    "tool_missing",
                    "tool",
                    format!("Cannot resolve {tool_name} on PATH: {e}"),
                )
            });
        }
    }
    let mut diagnostic = error(
        "tool_missing",
        "tool",
        format!("{tool_name} was not found beside qlirgo or in an absolute PATH directory."),
    );
    diagnostic.suggestion =
        Some(format!("Install the matching bundle or supply --{tool_name}=PATH.").into());
    Err(diagnostic)
}
