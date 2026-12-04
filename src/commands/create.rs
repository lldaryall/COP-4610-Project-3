//! Part 3: `mkdir` and `creat`.

use crate::dir::{self, DirEntry, ATTR_ARCHIVE, ATTR_DIRECTORY, ENTRY_SIZE};
use crate::fat32::FsResult;
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Creates an empty directory (with "." and "..") in the cwd.
pub fn mkdir(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "mkdir DIRNAME")?;
    let name = new_name_in_cwd(shell, &args[0].text)?;
    let parent = shell.current_cluster;

    let cluster = shell.fs.allocate_free_cluster()?;
    let result = write_dot_entries(shell, cluster, parent).and_then(|_| {
        let entry = DirEntry::new(name, ATTR_DIRECTORY, cluster, 0);
        dir::add_entry(&mut shell.fs, parent, &entry)
    });
    if let Err(msg) = result {
        // Give the cluster back so a failed mkdir leaves no trace.
        let _ = shell.fs.free_cluster_chain(cluster);
        return Err(msg);
    }
    Ok(())
}

/// Creates an empty (0-byte) file in the cwd.
pub fn creat(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "creat FILENAME")?;
    let name = new_name_in_cwd(shell, &args[0].text)?;
    let entry = DirEntry::new(name, ATTR_ARCHIVE, 0, 0);
    let parent = shell.current_cluster;
    dir::add_entry(&mut shell.fs, parent, &entry)?;
    Ok(())
}

/// Validates `name` and makes sure nothing in the cwd already uses it.
fn new_name_in_cwd(shell: &Shell, name: &str) -> FsResult<[u8; 11]> {
    let short_name = dir::make_short_name(name)?;
    if dir::find_entry(&shell.fs, shell.current_cluster, name)?.is_some() {
        return Err(format!("'{}' already exists", name));
    }
    Ok(short_name)
}

/// Writes the "." and ".." entries into a new directory's cluster.
fn write_dot_entries(shell: &Shell, cluster: u32, parent: u32) -> FsResult<()> {
    // A ".." entry that refers to the root directory stores cluster 0.
    let parent_ref = if parent == shell.fs.boot.root_cluster { 0 } else { parent };
    let dot = DirEntry::new(dir::format_short_name("."), ATTR_DIRECTORY, cluster, 0);
    let dotdot = DirEntry::new(dir::format_short_name(".."), ATTR_DIRECTORY, parent_ref, 0);
    let base = shell.fs.cluster_offset(cluster);
    dir::save_entry(&shell.fs, base, &dot)?;
    dir::save_entry(&shell.fs, base + ENTRY_SIZE as u64, &dotdot)
}
