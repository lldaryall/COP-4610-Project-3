//! Part 5: `write` and `mv`.

use crate::dir::{self, FoundEntry};
use crate::fat32::{Fat32, FsResult, END_OF_CHAIN, END_OF_CHAIN_MIN};
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Writes a quoted string at the file's position, extending the file
/// when the write goes past its current end.
pub fn write(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 2, "write FILENAME \"STRING\"")?;
    let name = &args[0].text;
    if !args[1].quoted {
        return Err("STRING must be enclosed in quotation marks".to_string());
    }
    let data = args[1].text.as_bytes();

    let found = shell.lookup_file(name)?;
    let file = shell
        .open_files
        .get_mut(found.offset)
        .ok_or_else(|| format!("'{}' is not open", name))?;
    if !file.mode.can_write() {
        return Err(format!("'{}' is not open for writing", name));
    }
    let mut entry = found.entry;
    if file.position > entry.size {
        return Err("cannot write beyond end of file".to_string());
    }
    let len = u32::try_from(data.len()).map_err(|_| "text too long".to_string())?;
    let end = file
        .position
        .checked_add(len)
        .ok_or_else(|| "write would exceed the 4 GiB FAT32 file size limit".to_string())?;
    if len == 0 {
        return Ok(());
    }

    let fs = &mut shell.fs;
    let first_cluster = extend_file(fs, entry.entry_cluster(), entry.size.max(end))?;
    let bpc = fs.boot.cluster_size();
    let (mut pos, mut consumed) = (file.position, 0usize);
    while consumed < data.len() {
        let cluster = cluster_for_position(fs, first_cluster, pos / bpc)?;
        let within = pos % bpc;
        let n = ((bpc - within) as usize).min(data.len() - consumed);
        fs.write_bytes(fs.cluster_offset(cluster) + within as u64, &data[consumed..consumed + n])?;
        pos += n as u32;
        consumed += n;
    }

    file.position = end;
    entry.size = entry.size.max(end);
    entry.set_entry_cluster(first_cluster);
    entry.touch();
    dir::save_entry(fs, found.offset, &entry)
}

/// Returns the cluster holding the `index`-th cluster-sized piece of a file.
fn cluster_for_position(fs: &Fat32, first_cluster: u32, index: u32) -> FsResult<u32> {
    let mut cluster = first_cluster;
    if cluster == 0 {
        return Err("invalid cluster chain".to_string());
    }
    for _ in 0..index {
        let next = fs.fat_get(cluster)?;
        if next >= END_OF_CHAIN_MIN || next < 2 {
            return Err("invalid cluster chain".to_string());
        }
        cluster = next;
    }
    Ok(cluster)
}

/// Grows a file's cluster chain until it can hold `new_size` bytes and
/// returns the (possibly new) first cluster. If the disk fills up part way,
/// the clusters added by this call are released again.
fn extend_file(fs: &mut Fat32, first_cluster: u32, new_size: u32) -> FsResult<u32> {
    let bpc = fs.boot.cluster_size() as u64;
    let count = ((new_size as u64 + bpc - 1) / bpc) as u32;

    let mut have = 0;
    let mut last = first_cluster;
    if first_cluster != 0 {
        have = 1;
        loop {
            let next = fs.fat_get(last)?;
            if next >= END_OF_CHAIN_MIN {
                break;
            }
            if next < 2 {
                return Err("invalid cluster chain".to_string());
            }
            last = next;
            have += 1;
        }
    }

    let original_last = last;
    let mut first = first_cluster;
    let mut first_added = 0;
    while have < count {
        let step = fs.allocate_free_cluster().and_then(|cluster| {
            if first == 0 {
                first = cluster;
            } else {
                fs.fat_set(last, cluster)?;
            }
            Ok(cluster)
        });
        match step {
            Ok(cluster) => {
                if first_added == 0 {
                    first_added = cluster;
                }
                last = cluster;
                have += 1;
            }
            Err(msg) => {
                // Undo this call's allocations so the image is unchanged.
                if first_added != 0 {
                    if first_cluster != 0 {
                        fs.fat_set(original_last, END_OF_CHAIN)?;
                    }
                    fs.free_cluster_chain(first_added)?;
                }
                return Err(msg);
            }
        }
    }
    Ok(first)
}

/// Moves SOURCE into the directory DEST, or renames SOURCE to DEST when
/// DEST does not exist. SOURCE must be closed.
pub fn mv(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 2, "mv SOURCE DEST")?;
    let (source, dest) = (&args[0].text, &args[1].text);
    let (src_parent, src_parent_path, leaf) = parent_for(shell, source)?;
    if leaf == "." || leaf == ".." {
        return Err(format!("cannot move '{}'", leaf));
    }
    let src = dir::find_entry(&shell.fs, src_parent, &leaf)?
        .ok_or_else(|| format!("'{}' does not exist", source))?;
    if shell.open_files.is_open(src.offset) {
        return Err(format!("'{}' is open; close it before moving", source));
    }
    if src.is_dir() && shell.open_files.any_in_dir(src.first_cluster()) {
        return Err(format!("'{}' contains open files; close them first", source));
    }

    match shell.resolve_directory(dest) {
        Ok((dst, dst_path)) => {
            let src_path = join_path(&src_parent_path, &src.name);
            if src.is_dir() && (dst_path == src_path || dst_path.starts_with(&(src_path + "/"))) {
                return Err("cannot move a directory into itself".to_string());
            }
            move_into_dir(shell, &src, dst)
        }
        Err(_) => {
            // DEST is not a directory: either it is a file, or a new name.
            if dir::find_entry(&shell.fs, shell.current_cluster, dest)?.is_some() {
                return Err(format!("'{}' already exists and is a file", dest));
            }
            if dest.contains('/') || src_parent != shell.current_cluster {
                return Err(format!("destination '{}' must be a directory", dest));
            }
            let new_name = dir::make_short_name(dest)?;
            dir::rename_entry(&shell.fs, &src, &new_name)
        }
    }
}

/// Splits a path into its parent directory (cluster and path) and last part.
fn parent_for(shell: &Shell, path: &str) -> FsResult<(u32, String, String)> {
    match path.rfind('/') {
        None => Ok((shell.current_cluster, shell.cwd.clone(), path.to_string())),
        Some(slash) => {
            let leaf = &path[slash + 1..];
            if leaf.is_empty() {
                return Err(format!("'{}' does not name a file or directory", path));
            }
            let parent = if slash == 0 { "/" } else { &path[..slash] };
            let (cluster, canonical) = shell.resolve_directory(parent)?;
            Ok((cluster, canonical, leaf.to_string()))
        }
    }
}

/// Moves the entry `src` into the directory starting at `dst`.
fn move_into_dir(shell: &mut Shell, src: &FoundEntry, dst: u32) -> FsResult<()> {
    if dir::find_entry(&shell.fs, dst, &src.name)?.is_some() {
        return Err("destination already contains that name".to_string());
    }
    // Add the new entry before removing the old one, so a failure part-way
    // can never lose the file.
    dir::add_entry(&mut shell.fs, dst, &src.entry)?;
    dir::remove_entry(&shell.fs, src)?;

    if src.is_dir() {
        // A moved directory's ".." must point at its new parent.
        if let Some(dotdot) = dir::find_entry(&shell.fs, src.first_cluster(), "..")? {
            let mut entry = dotdot.entry;
            entry.set_entry_cluster(if dst == shell.fs.boot.root_cluster { 0 } else { dst });
            dir::save_entry(&shell.fs, dotdot.offset, &entry)?;
        }
    }
    Ok(())
}

/// Joins a directory path and a name: ("/", "A") -> "/A", ("/A", "B") -> "/A/B".
fn join_path(dir_path: &str, name: &str) -> String {
    if dir_path == "/" {
        format!("/{}", name)
    } else {
        format!("{}/{}", dir_path, name)
    }
}
