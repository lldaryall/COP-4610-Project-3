#ifndef FILESYS_H
#define FILESYS_H

#include <stdint.h>
#include <stdio.h>

#define MAX_OPEN_FILES 10
#define FAT32_MASK 0x0fffffffU

typedef struct __attribute__((packed)) {
    uint8_t name[11];
    uint8_t attr;
    uint8_t nt_reserved;
    uint8_t create_time_tenth;
    uint16_t create_time;
    uint16_t create_date;
    uint16_t access_date;
    uint16_t cluster_high;
    uint16_t write_time;
    uint16_t write_date;
    uint16_t cluster_low;
    uint32_t size;
} DirEntry;

typedef struct {
    FILE *image;
    uint16_t bytes_per_sector;
    uint8_t sectors_per_cluster;
    uint16_t reserved_sectors;
    uint8_t fat_count;
    uint32_t sectors_per_fat;
    uint32_t root_cluster;
    uint32_t current_cluster;
    uint32_t total_sectors;
    uint64_t image_size;
    char cwd[1024];
    char image_name[256];
} FileSystem;

typedef struct {
    int used;
    uint32_t entry_offset;
    uint32_t first_cluster;
    uint32_t size;
    uint32_t position;
    char mode[4];
    char name[256];
    char path[1024];
} OpenFile;

extern FileSystem fs;
extern OpenFile open_files[MAX_OPEN_FILES];

int mount_image(const char *path);
void unmount_image(void);
uint64_t cluster_offset(uint32_t cluster);
uint32_t fat_get(uint32_t cluster);
int fat_set(uint32_t cluster, uint32_t value);
uint32_t allocate_free_cluster(void);
int free_cluster_chain(uint32_t first_cluster);
uint32_t entry_cluster(const DirEntry *entry);
void set_entry_cluster(DirEntry *entry, uint32_t cluster);
int find_entry(uint32_t directory_cluster, const char *name,
               DirEntry *entry, uint32_t *entry_offset);
int resolve_directory(const char *path, uint32_t *cluster, char *canonical,
                      size_t canonical_size);

void command_cd(int argc, char **argv);
void command_lseek(int argc, char **argv);
void command_lsof(void);
void command_write(int argc, char **argv);
void command_mv(int argc, char **argv);
void command_open(int argc, char **argv);
void command_close(int argc, char **argv);
void command_info(void);
void command_ls(int argc, char **argv);
void command_mkdir(int argc, char **argv);
void command_creat(int argc, char **argv);
void command_read(int argc, char **argv);
void command_rm(int argc, char **argv);
void command_rmdir(int argc, char **argv);

#endif
