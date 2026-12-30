# Public targets are what a contributor needs day to day; internal targets are
# the individual steps `check` calls, callable on their own for a quick loop.

.PHONY: build build-release check fmt help help-all install lint test

.DEFAULT_GOAL := help

BINARY := ai-session-persister
ifeq ($(OS),Windows_NT)
BINARY := $(BINARY).exe
endif

help:
	@echo "Usage: make [target]"
	@echo ""
	@echo "  check   - Full verification"
	@echo "  install - release build, copied to $$HOME/.local/bin"
	@echo ""
	@echo "Run 'make help-all' for the full list, including internal targets."

help-all:
	@echo "Public targets:"
	@echo "  check   - Full verification"
	@echo "  install - release build, copied to $$HOME/.local/bin"
	@echo ""
	@echo "Internal targets (the steps of check, the build targets):"
	@echo "  build         - cargo build"
	@echo "  build-release - cargo build --release, the artifact install copies"
	@echo "  fmt           - fail if formatting differs (cargo fmt --check)"
	@echo "  lint          - clippy with warnings as errors"
	@echo "  test          - cargo test"

check: fmt lint test
	@echo "ALL CHECKS PASSED"

fmt:
	cargo fmt --check

lint:
	cargo clippy --all-targets -- -D warnings

test:
	cargo test

build:
	cargo build

build-release:
	cargo build --release

# The binary is renamed into place, so a hook that starts during the install
# never finds half a file.
install: build-release
	@mkdir -p "$$HOME/.local/bin"
	@cp "target/release/$(BINARY)" "$$HOME/.local/bin/$(BINARY).tmp"
	@mv -f "$$HOME/.local/bin/$(BINARY).tmp" "$$HOME/.local/bin/$(BINARY)"
	@echo "Installed: $$HOME/.local/bin/$(BINARY)"
	@case ":$$PATH:" in \
	  *":$$HOME/.local/bin:"*) ;; \
	  *) echo "Note: $$HOME/.local/bin is not in your PATH. Hooks find the binary by name, so add it." ;; \
	esac
