BIN_DIR := bin
TARGET  := $(BIN_DIR)/filesys
SOURCES := $(wildcard src/*.rs src/commands/*.rs) Cargo.toml

.PHONY: all clean run

all: $(TARGET)

# Cargo does the real build; the result is copied into bin/ as required.
$(TARGET): $(SOURCES)
	cargo build --release
	mkdir -p $(BIN_DIR)
	cp target/release/filesys $(TARGET)

clean:
	cargo clean
	rm -rf $(BIN_DIR)

run: $(TARGET)
	$(TARGET) $(IMAGE)
