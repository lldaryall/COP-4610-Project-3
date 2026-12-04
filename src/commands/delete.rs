//! Part 6: `rm` and `rmdir`.

use crate::dir;
use crate::fat32::FsResult;
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Deletes a closed file from the cwd and frees its clusters.
pub fn rm(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "rm FILENAME")?;
    let name = &args[0].text;
    let found = shell.lookup_file(name)?;
    if shell.open_files.is_open(found.offset) {
        return Err(format!("'{}' is open; close it before removing", name));
    }
    // Remove the entry first: if freeing fails afterwards, the worst case
    // is leaked clusters rather than an entry pointing at free space.
    dir::remove_entry(&shell.fs, &found)?;
    shell.fs.free_cluster_chain(found.first_cluster())
}

/// Deletes an empty directory from the cwd and frees its clusters.
pub fn rmdir(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "rmdir DIRNAME")?;
    let name = &args[0].text;
    if name == "." || name == ".." {
        return Err(format!("cannot remove '{}'", name));
    }
    let found = shell.lookup(name)?;
    if !found.is_dir() {
        return Err(format!("'{}' is not a directory", name));
    }
    if shell.open_files.any_in_dir(found.first_cluster()) {
        return Err(format!("a file inside '{}' is open", name));
    }
    let children = dir::read_dir(&shell.fs, found.first_cluster())?;
    if children.iter().any(|child| !child.is_dot()) {
        return Err(format!("'{}' is not empty", name));
    }
    dir::remove_entry(&shell.fs, &found)?;
    shell.fs.free_cluster_chain(found.first_cluster())
}
