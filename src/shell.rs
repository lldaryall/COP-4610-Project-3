//! The interactive shell: holds the mounted image, the working-directory
//! state and the open-file table, and dispatches each command line.

use crate::commands;
use crate::dir::{self, FoundEntry};
use crate::fat32::{Fat32, FsResult};
use crate::lexer::{self, Token};
use crate::open_files::OpenFileTable;
use std::io::{self, BufRead, Write};

pub struct Shell {
    pub fs: Fat32,
    image_name: String,
    /// First cluster of the current working directory.
    pub current_cluster: u32,
    /// Path of the current working directory, e.g. "/" or "/A/B".
    pub cwd: String,
    pub open_files: OpenFileTable,
}

impl Shell {
    pub fn new(fs: Fat32, image_name: String) -> Shell {
        let root = fs.boot.root_cluster;
        Shell {
            fs,
            image_name,
            current_cluster: root,
            cwd: String::from("/"),
            open_files: OpenFileTable::default(),
        }
    }

    /// Reads and executes commands until `exit` or end of input.
    pub fn run(&mut self) {
        let stdin = io::stdin();
        let mut line = String::new();
        loop {
            print!("{}", self.prompt());
            let _ = io::stdout().flush();

            line.clear();
            match stdin.lock().read_line(&mut line) {
                Ok(0) => {
                    println!();
                    return;
                }
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: cannot read input: {}", e);
                    return;
                }
            }

            match lexer::tokenize(&line) {
                Ok(tokens) if tokens.is_empty() => continue,
                Ok(tokens) => {
                    if !self.execute(&tokens) {
                        return;
                    }
                }
                Err(msg) => println!("Error: {}", msg),
            }
        }
    }

    /// Runs one command. Returns false when the shell should exit.
    fn execute(&mut self, tokens: &[Token]) -> bool {
        let command = tokens[0].text.as_str();
        let args = &tokens[1..];
        let result = match command {
            "exit" => return !commands::info::exit(args),
            "info" => commands::info::info(self, args),
            "cd" => commands::navigate::cd(self, args),
            "ls" => commands::navigate::ls(self, args),
            "mkdir" => commands::create::mkdir(self, args),
            "creat" => commands::create::creat(self, args),
            "open" => commands::read::open(self, args),
            "close" => commands::read::close(self, args),
            "lsof" => commands::read::lsof(self, args),
            "lseek" => commands::read::lseek(self, args),
            "read" => commands::read::read(self, args),
            "write" => commands::update::write(self, args),
            "mv" => commands::update::mv(self, args),
            "rm" => commands::delete::rm(self, args),
            "rmdir" => commands::delete::rmdir(self, args),
            _ => Err(format!("unknown command '{}'", command)),
        };
        if let Err(msg) = result {
            println!("Error: {}", msg);
        }
        true
    }

    /// Prompt of the form `IMAGE/PATH/>`, e.g. `fat32.img/>` or `fat32.img/A/B/>`.
    fn prompt(&self) -> String {
        if self.cwd == "/" {
            format!("{}/>", self.image_name)
        } else {
            format!("{}{}/>", self.image_name, self.cwd)
        }
    }

    /// Looks `name` up in the cwd, failing if it does not exist.
    pub fn lookup(&self, name: &str) -> FsResult<FoundEntry> {
        dir::find_entry(&self.fs, self.current_cluster, name)?
            .ok_or_else(|| format!("'{}' does not exist", name))
    }

    /// Looks `name` up in the cwd and requires it to be a regular file.
    pub fn lookup_file(&self, name: &str) -> FsResult<FoundEntry> {
        let entry = self.lookup(name)?;
        if entry.is_dir() {
            return Err(format!("'{}' is a directory", name));
        }
        Ok(entry)
    }

    /// Resolves a directory path relative to the cwd.
    pub fn resolve_directory(&self, path: &str) -> FsResult<(u32, String)> {
        dir::resolve_directory(&self.fs, self.current_cluster, &self.cwd, path)
    }
}

/// Fails unless exactly `count` arguments were given.
pub fn expect_args(args: &[Token], count: usize, usage: &str) -> FsResult<()> {
    if args.len() != count {
        return Err(format!("wrong number of arguments (usage: {})", usage));
    }
    Ok(())
}
