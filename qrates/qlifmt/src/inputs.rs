//! Capture an explicit file list under one descriptor-anchored directory.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::support::report::Diagnostic;
use crate::support::snapshot::{
    Files, FrozenSources, InputDirectory, TOTAL_BYTES, portable_relative,
};
use crate::support::source::{SourceInput, SourcePath, source_parent};

fn invalid(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("input", "qlifmt", message)
}

pub(super) fn select_files(
    paths: &[PathBuf],
) -> Result<(InputDirectory, Vec<PathBuf>), Diagnostic> {
    if paths.len() > 4096 {
        return Err(Diagnostic::error(
            "limit",
            "qlifmt",
            "Explicit source lists support at most 4096 files.",
        ));
    }
    let mut absolute = Vec::with_capacity(paths.len());
    for path in paths {
        if SourcePath::inspect(path)?.is_directory() {
            return Err(invalid("Multiple inputs must all be ordinary .qli files."));
        }
        let parent = source_parent(path)?;
        absolute.push(
            parent.join(
                path.file_name()
                    .ok_or_else(|| invalid("Source file has no name."))?,
            ),
        );
    }
    let mut common = absolute[0].parent().expect("absolute file parent");
    for path in &absolute[1..] {
        while !path.starts_with(common) {
            common = common.parent().expect("absolute files share a root");
        }
    }
    let original_root = InputDirectory::open(common)?;
    let relative = absolute
        .iter()
        .map(|path| {
            path.strip_prefix(common)
                .expect("common source ancestor")
                .to_path_buf()
        })
        .collect();
    Ok((original_root, relative))
}

pub(super) fn capture_files(paths: &[PathBuf]) -> Result<SourceInput, Diagnostic> {
    let (original_root, relative_paths) = select_files(paths)?;
    let mut files = Files::new();
    let mut total = 0;
    let mut identities = BTreeSet::new();
    for relative in &relative_paths {
        let label = portable_relative(relative)?;
        if files.contains_key(&label) {
            return Err(invalid(format!("Repeated source file: {label:?}.")));
        }
        let mut directory = original_root.clone();
        for component in relative
            .parent()
            .expect("relative file parent")
            .components()
        {
            directory = directory.child(component.as_os_str())?;
        }
        let name = relative.file_name().expect("relative filename");
        let (bytes, identity) = directory.read_regular_with_identity(name)?;
        if !identities.insert(identity) {
            return Err(invalid(format!(
                "Source file selected through multiple paths: {label:?}."
            )));
        }
        total += bytes.len();
        if total > TOTAL_BYTES {
            return Err(Diagnostic::error(
                "limit",
                "qlifmt",
                "Explicit sources exceed the 16 MiB aggregate limit.",
            ));
        }
        files.insert(label, bytes);
    }
    original_root.verify()?;
    Ok(SourceInput {
        sources: FrozenSources::from_files(files)?,
        original_root,
        directory_input: false,
    })
}
