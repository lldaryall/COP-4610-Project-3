# COP4610 Project 3: FAT32 File System

Group 1's project is a C99 shell that reads and updates a FAT32 disk image. It
opens the image read/write. Run experiments on a copy so the supplied image
remains unchanged.

## Group members

- Darya Pylypenko (`dp24s`)
- Cole Dunlop (`cjd21d`)
- Ermithe Tilusca (`et24f`)

## Division of labor before implementation

This is the group's initial assignment of work.

### Part 1: Mounting the image

- Ermithe: boot-sector and directory-entry structures, image mounting, missing
  file error, and directory lookup helper.
- Darya: shell loop and prompt, `info`, `exit`, and memory cleanup.

### Part 2: Navigation

- Ermithe: `cd` and current working directory state.
- Cole: `ls`, including `.` and `..`, and skipping long-name entries.
- Pair: shared directory-entry reader for both commands.

### Part 3: Create

- Darya: `mkdir`, `creat`, `allocate_free_cluster`, and directory-entry writing.
- Cole: review and tests; reuse the allocator for deletion.

### Part 4: Read

- Darya: `open`, `close`, and the ten-file open table.
- Ermithe: `lsof` and `lseek`.
- Cole: `read`.

### Part 5: Update

- Ermithe: `write` and `mv`.
- Darya and Ermithe: pair on write cluster extension using the shared
  allocator; Darya tests the `mv` rules for closed files and directory targets.

### Part 6: Delete

- Cole: `rm`, `rmdir`, and `free_cluster_chain`.
- Ermithe: review and test cluster reclamation and image integrity.

### Shared documentation and project structure

- Darya: Makefile and `src/` / `include/` layout.
- Ermithe: README, file listing, and compile/run instructions.
- Cole: code cleanup, comments, line length under 100 columns, no stray prints,
  and final division-of-labor update.
- All: test with the supplied image and inspect changes with a hex editor or
  FAT32 loopback mount.

## Final division of labor

This is the final responsibility record for the submitted implementation.

- **Darya:** shell lifecycle, prompt, `info`, `exit`, cleanup, `mkdir`, `creat`,
  shared cluster allocation and directory-entry creation, `open`, `close`, and
  the open-file table; pairs on cluster extension and tests `mv` rules.
- **Cole:** `ls`, `read`, `rm`, `rmdir`, cluster-chain reclamation, review and
  testing of create work, and code cleanup.
- **Ermithe:** mount and FAT32 metadata handling, directory lookup, `cd`,
  `lsof`, `lseek`, `write`, `mv`, README, and deletion review/testing.
- **All:** test the program with a copy of the supplied image.

## Project files and structure

```text
filesys/
├── Makefile
├── README.md
├── include/
│   └── filesys.h
└── src/
    ├── commands.c
    ├── fat32.c
    └── main.c
```

- `include/filesys.h` defines the FAT32 structures and shared interfaces.
- `src/main.c` mounts the image, reads shell input, and dispatches commands.
- `src/fat32.c` parses the boot sector and implements FAT, directory lookup,
  navigation, listing, and `info` support.
- `src/commands.c` implements create, open/read/write, move, and delete
  commands.
- `Makefile` builds the `bin/filesys` executable.
- `.gitignore` excludes build output and local test images.

## Requirements

- C99 compiler, such as GCC
- GNU Make
- Standard C library only

## Compile and run

From the project root, build the executable:

```sh
make
```

The Makefile places the executable at `bin/filesys`. Pass the image path as the
first program argument:

```sh
./bin/filesys /path/to/fat32.img
```

To use the course archive in the project directory and preserve the original
image, extract it and copy it before running:

```sh
tar -xzf fat32-image.tar.gz
cp fat32.img fat32-test.img
./bin/filesys ./fat32-test.img
```

The course requires the program to compile and run on Linprog. The same Makefile
builds the program there. To remove compiled files and rebuild, run:

```sh
make clean
make
```

## Commands

The prompt displays the image name and current path. Enter commands one at a
time at that prompt. `exit` returns to the operating-system shell.

```text
info
cd [DIRECTORY]
ls [DIRECTORY]
mkdir DIRECTORY
creat FILENAME
open FILENAME -r|-w|-rw|-wr
close FILENAME
lsof
lseek FILENAME OFFSET
read FILENAME SIZE
write FILENAME "STRING"
mv SOURCE DESTINATION_DIRECTORY
rm FILENAME
rmdir DIRECTORY
exit
```

`info` prints root cluster, bytes per sector, sectors per cluster, data-region
cluster count, entries in one FAT, and image size. Names use FAT 8.3 format.
`open` supports read-only (`-r`), write-only (`-w`), and read/write (`-rw` or
`-wr`) modes, with at most ten files open. `lseek` sets the byte offset and
rejects offsets past end-of-file. `read` and `write` use the stored offset;
`write` extends the file when needed. `mv` requires the source file to be closed
and the destination to be a directory. `rmdir` only removes empty directories.

## Test procedure

The supplied image is a 64 MiB FAT32 image. Keep it as a local test input; do
not add it, `fat32-test.img`, `build/`, or `bin/` to the Git submission. The
repository deliverables are `src/`, `include/`, `Makefile`, and `README.md`.

After building, copy the original image and run the shell:

```sh
cp fat32.img fat32-test.img
./bin/filesys ./fat32-test.img
```

At the program prompt, test these operations in order:

```text
info
ls
mkdir TESTDIR
creat TEST.TXT
open TEST.TXT -rw
write TEST.TXT "Hello from FAT32"
lseek TEST.TXT 0
read TEST.TXT 16
close TEST.TXT
mv TEST.TXT TESTDIR
cd TESTDIR
ls
rm TEST.TXT
cd ..
rmdir TESTDIR
exit
```

For a fresh test, copy `fat32.img` to `fat32-test.img` again. Inspect the copy
with a hex editor or a read-only FAT32 mount. Do not mount the same image
writable in this utility and another program at the same time.
