//! Part 6: `rm` and `rmdir`.

use crate::dir::{self, FoundEntry};
use crate::fat32::FsResult;
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Deletes a closed file from the cwd and frees its clusters.
pub fn rm(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "rm FILENAME")?;
    let name = &args[0].text;
    let target = shell.lookup_file(name)?;
    if shell.open_files.is_open(target.offset) {
        return Err(format!("'{}' is open; close it first", name));
    }
    delete_entry(shell, &target)
}

/// Deletes an empty directory from the cwd and frees its clusters.
pub fn rmdir(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "rmdir DIRNAME")?;
    let name = &args[0].text;
    if name == "." || name == ".." {
        return Err(format!("cannot remove '{}'", name));
    }
    let target = shell.lookup(name)?;
    if !target.is_dir() {
        return Err(format!("'{}' is not a directory", name));
    }
    if shell.open_files.any_in_dir(target.first_cluster()) {
        return Err(format!("a file in '{}' is open", name));
    }
    if !is_empty_dir(shell, target.first_cluster())? {
        return Err(format!("'{}' is not empty", name));
    }
    delete_entry(shell, &target)
}

fn is_empty_dir(shell: &Shell, cluster: u32) -> FsResult<bool> {
    Ok(dir::read_dir(&shell.fs, cluster)?.iter().all(FoundEntry::is_dot))
}

/// Removes the entry before freeing its data, so a failure can only leak clusters.
fn delete_entry(shell: &mut Shell, target: &FoundEntry) -> FsResult<()> {
    dir::remove_entry(&shell.fs, target)?;
    shell.fs.free_cluster_chain(target.first_cluster())
}
