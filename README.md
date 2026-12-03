# FAT32 file system utility

Group 1's COP4610 project implements a small command shell over a FAT32 disk
image. The image is opened read/write, so commands that change directory entries,
FAT chains, or file contents modify that image directly. Keep a backup when
experimenting.

## Group members

- Darya Pylypenko (`dp24s`)
- Cole Dunlop (`cjd21d`)
- Ermithe Tilusca (`et24f`)

## Division of labor

### Part 1: Mounting the image

- Ermithe: packed directory entry and boot-sector parsing, mount validation,
  missing-image error, directory lookup helper.
- Darya: command loop and prompt, `info`, `exit`, and cleanup.

### Part 2: Navigation

- Ermithe: `cd` and working-directory state.
- Cole: `ls`, including dot entries and skipping long-name entries.
- Shared: directory-entry lookup and FAT cluster traversal.

### Part 3: Create

- Darya: `mkdir`, `creat`, `allocate_free_cluster`, and directory-entry creation.
- Cole: review and tests; reuses the allocator in deletion.

### Part 4: Read

- Darya: `open`, `close`, and the ten-entry open-file table.
- Ermithe: `lsof` and `lseek`.
- Cole: `read`.

### Part 5: Update

- Ermithe: `write` and `mv`.
- Darya: pairs on write cluster extension using the shared allocator; tests
  `mv` requirements (source file closed and destination is a directory).

### Part 6: Delete

- Cole: `rm`, `rmdir`, and `free_cluster_chain`.
- Ermithe: reviews deletion and verifies cluster reclamation and image integrity.

### Documentation and structure

- Darya: Makefile and `src/` / `include/` project structure.
- Ermithe: this README, file listing, and build/run instructions.
- Cole: code cleanup, comments, line length under 100 columns, no stray prints,
  and final division-of-labor update.
- All: test against the supplied image; mount with loopback and inspect changes
  with a hex editor.

## Project files

```text
filesys/
├── include/
│   └── filesys.h
├── src/
│   ├── commands.c
│   ├── fat32.c
│   └── main.c
├── Makefile
└── README.md
```

## Build and run

Requires a C99 compiler and `make` (for example, GCC and GNU Make on Linux).

```sh
make
./bin/filesys /path/to/fat32.img
```

The Makefile's optional run target accepts the image through `IMAGE`:

```sh
make run IMAGE=/path/to/fat32.img
```

The shell prompt shows the current directory. Commands currently provided are
`info`, `cd`, `ls`, `mkdir`, `creat`, `open`, `close`, `lsof`, `lseek`, `read`,
`write`, `mv`, `rm`, `rmdir`, `help`, and `exit`.

### Command forms

```text
info
cd [DIRECTORY]
ls [DIRECTORY]
mkdir NAME
creat NAME
open FILE             # prints the descriptor (0 through 9)
close FD
lsof
lseek FD OFFSET SET|CUR|END
read FD BYTE_COUNT
write FD TEXT...
mv SOURCE DESTINATION_DIRECTORY
rm FILE
rmdir DIRECTORY
exit
```

Names use FAT 8.3 format. `write` overwrites from the descriptor's current
position and extends the file when needed; seeking beyond end-of-file is not
supported. `mv` accepts a destination directory, requires regular files to be
closed, and rejects a same-name entry in the destination.

## Validation notes

The included sample image is a 64 MiB FAT32 image with 512-byte sectors, one
sector per cluster, two FAT copies, and root cluster 2. Check image size and
FAT32 metadata with `info`. Before and after write operations, inspect a copy of
the image in a hex editor or mount it read-only on a system that supports FAT32
loopback mounts. Never mount the same writable image simultaneously in this
utility and another program.
