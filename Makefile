CC ?= gcc
CFLAGS ?= -std=c99 -Wall -Wextra -Wpedantic -O2
CPPFLAGS += -Iinclude
SRC := $(wildcard src/*.c)
OBJ := $(patsubst src/%.c,build/%.o,$(SRC))
BIN := bin/filesys

.PHONY: all clean run
all: $(BIN)

$(BIN): $(OBJ) | bin
	$(CC) $(CFLAGS) $(OBJ) -o $@

build/%.o: src/%.c include/filesys.h | build
	$(CC) $(CPPFLAGS) $(CFLAGS) -c $< -o $@

build bin:
	mkdir -p $@

run: $(BIN)
	$(BIN) $(IMAGE)

clean:
	rm -rf build bin
