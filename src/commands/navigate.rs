//! Part 2: `cd` and `ls`.

use crate::dir;
use crate::fat32::FsResult;
use crate::lexer::Token;
use crate::shell::{expect_args, Shell};

/// Changes the current working directory. Accepts a directory name, "."
/// or ".."; going up from the root stays at the root.
pub fn cd(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 1, "cd DIRNAME")?;
    let (cluster, path) = shell.resolve_directory(&args[0].text)?;
    shell.current_cluster = cluster;
    shell.cwd = path;
    Ok(())
}

/// Lists every entry (including "." and "..") in the current directory.
pub fn ls(shell: &mut Shell, args: &[Token]) -> FsResult<()> {
    expect_args(args, 0, "ls")?;
    for entry in dir::read_dir(&shell.fs, shell.current_cluster)? {
        println!("{}", entry.name);
    }
    Ok(())
}
