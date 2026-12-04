#define _POSIX_C_SOURCE 200809L
#include "filesys.h"

#include <ctype.h>
#include <stdlib.h>
#include <string.h>

static int tokenize(char *line, char **argv, int limit) {
    int argc = 0; char *p = line;
    while (*p) {
        while (isspace((unsigned char)*p)) ++p;
        if (!*p) break;
        if (argc == limit) return limit + 1;
        argv[argc++] = p;
        char quote = 0;
        if (*p == '\'' || *p == '"') quote = *p++;
        argv[argc - 1] = p;
        char *out = p;
        while (*p && (quote ? *p != quote : !isspace((unsigned char)*p))) {
            if (*p == '\\' && p[1]) ++p;
            *out++ = *p++;
        }
        if (quote && *p == quote) ++p;
        else if (*p) ++p;
        *out = 0;
    }
    return argc;
}

static void dispatch(int argc, char **argv) {
    if (!argc) return;
    if (!strcmp(argv[0], "info")) command_info();
    else if (!strcmp(argv[0], "cd")) command_cd(argc, argv);
    else if (!strcmp(argv[0], "ls")) command_ls(argc, argv);
    else if (!strcmp(argv[0], "open")) command_open(argc, argv);
    else if (!strcmp(argv[0], "close")) command_close(argc, argv);
    else if (!strcmp(argv[0], "lsof")) command_lsof();
    else if (!strcmp(argv[0], "lseek")) command_lseek(argc, argv);
    else if (!strcmp(argv[0], "write")) command_write(argc, argv);
    else if (!strcmp(argv[0], "mv")) command_mv(argc, argv);
    else if (!strcmp(argv[0], "mkdir")) command_mkdir(argc, argv);
    else if (!strcmp(argv[0], "creat")) command_creat(argc, argv);
    else if (!strcmp(argv[0], "read")) command_read(argc, argv);
    else if (!strcmp(argv[0], "rm")) command_rm(argc, argv);
    else if (!strcmp(argv[0], "rmdir")) command_rmdir(argc, argv);
    else if (!strcmp(argv[0], "help")) puts("info cd ls mkdir creat open close lsof lseek read write mv rm rmdir exit");
    else printf("%s: unknown command\n", argv[0]);
}

int main(int argc, char **argv) {
    char line[4096]; char *tokens[128];
    if (argc != 2) { fprintf(stderr, "usage: %s IMAGE\n", argv[0]); return 2; }
    if (!mount_image(argv[1])) return 1;
    while (1) {
        printf("[%s]/[%s]/> ", fs.image_name, fs.cwd); fflush(stdout);
        if (!fgets(line, sizeof(line), stdin)) break;
        int n = tokenize(line, tokens, 128);
        if (n > 128) { puts("too many command arguments"); continue; }
        if (n && (!strcmp(tokens[0], "exit") || !strcmp(tokens[0], "quit"))) break;
        dispatch(n, tokens);
    }
    unmount_image();
    return 0;
}
