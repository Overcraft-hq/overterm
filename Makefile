APP := Overterm.app

# This Mac's own settings, untracked (see .gitignore): SIGN_IDENTITY.
-include local.mk

.PHONY: ghosttykit treesitter duckdb icon themes build test test-changed e2e app dmg run install signed-spike clean hooks \
	rust rust-run rust-app rust-test rust-lint rust-deny rust-licenses rust-bindings rust-seed rust-clean

## ghosttykit: build Frameworks/GhosttyKit.xcframework from the pinned Ghostty
ghosttykit:
	./Scripts/build-ghosttykit.sh

## treesitter: build Frameworks/TreeSitterKit.xcframework and the editor's
## highlight queries (Frameworks/TreeSitterQueries) from the pinned grammars
treesitter:
	./Scripts/build-treesitter.sh

## duckdb: fetch Frameworks/DuckDBKit.xcframework — DuckDB's own library,
## SHA-checked, for the database client's DuckDB kind (Scripts/fetch-duckdb.sh)
duckdb:
	./Scripts/fetch-duckdb.sh

## icon: regenerate Resources/AppIcon.icns from Resources/AppIcon.png
icon:
	./Scripts/make-icon.sh

## themes: refresh Resources/themes — the themes our pinned Ghostty doesn't ship
themes:
	./Scripts/fetch-themes.sh

## build: compile the release binary via SPM
build:
	swift build -c release

## test: build, then run the unit tests several processes at once (E2E
## scenarios are skipped; Scripts/unit-tests.sh). TEST_WORKERS=N runs N at
## once (default: one a core), TEST_FILTER only the tests whose names match
## the regex; SERIAL=1 runs them in one swift test, as before, TEST_ARGS
## added to it.
UNIT_TEST = $(if $(SERIAL),swift test --skip-build --skip OvertermE2ETests $(TEST_ARGS) $(if $(TEST_FILTER),--filter '$(TEST_FILTER)'),\
	./Scripts/unit-tests.sh $(or $(TEST_WORKERS),$$(sysctl -n hw.ncpu)) '$(TEST_FILTER)')
test:
	swift build --build-tests
	$(UNIT_TEST)

## test-changed: only the unit tests this branch's changes reach — against
## BASE (origin/main), what isn't committed yet too (Scripts/affected-tests.sh)
BASE ?= origin/main
test-changed:
	@filter="$$( { git diff --name-only --no-renames $(BASE)...HEAD; git diff --name-only --no-renames HEAD; \
		git ls-files --others --exclude-standard; } | sort -u | ./Scripts/affected-tests.sh )" || exit 1; \
	case "$$filter" in \
		"") echo "Scripts/affected-tests.sh printed nothing." >&2; exit 1 ;; \
		none) echo "No unit test is reached by the changes since $(BASE)." ;; \
		all) $(MAKE) test ;; \
		*) echo "Running: $$filter"; $(MAKE) test TEST_FILTER="$$filter" ;; \
	esac

## e2e: build the app with its scenarios (a release build with the E2E trait,
## which a shipped one lacks), then run every end-to-end scenario in it (opens
## windows briefly). CONFIG=debug: against a debug build's app, as the nightly
## in CI does.
e2e:
	$(MAKE) app TRAITS=E2E
	OVERTERM_E2E_TESTS=1 swift test --filter OvertermE2ETests

## app: assemble and ad-hoc sign $(APP) from the release build; CONFIG=debug
## from the debug build (never shipped: the nightly E2E's, Scripts/make-app.sh);
## TRAITS=E2E with the scenarios in a release build (make e2e's)
CONFIG ?= release
TRAITS ?=
# overterm:// links and Shortcuts' actions: only the bundle that is installed
# or shipped has them.
LINKS ?= $(if $(filter install dmg,$(MAKECMDGOALS)),1,)
app:
	CONFIG=$(CONFIG) TRAITS=$(TRAITS) LINKS=$(LINKS) ./Scripts/make-app.sh

## dmg: pack the built $(APP) as dist/Overterm-$(VERSION).dmg (VERSION as for make app)
dmg:
	./Scripts/make-dmg.sh

## run: build the .app and launch it
run: app
	open $(APP)

## install: build and copy $(APP) into /Applications (Launchpad, Spotlight);
## with SIGN_IDENTITY set (environment or local.mk), re-sign that copy with it
install: app
	rm -rf /Applications/$(APP)
	cp -R $(APP) /Applications/
ifneq ($(strip $(SIGN_IDENTITY)),)
	@# Ad hoc, every build is a new app to macOS and loses its privacy grants
	@# (the microphone); one identity keeps them. No timestamp: no network.
	@# The 3D reader keeps its entitlement (Scripts/make-app.sh).
	codesign --force --deep --preserve-metadata=entitlements --timestamp=none --sign "$(SIGN_IDENTITY)" /Applications/$(APP)
endif
	@# So Finder's Open With and the "New Overterm Tab Here" service see it now.
	/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f /Applications/$(APP)
	/System/Library/CoreServices/pbs -update
	@echo "==> installed /Applications/$(APP)"

## signed-spike: a copy of $(APP) signed as a release would be — hardened
## runtime, $SIGN_IDENTITY — in dist/signed-spike, for the checks of
## docs/design/activity/analysis.md 3.11 (D-4): audit tokens and
## task_name_for_pid, nettop and netstat under that signing. make install's
## re-sign has no hardened runtime and make app signs ad hoc, so neither
## tests it. No entitlements file: the release has none. No timestamp: no
## network.
ifeq ($(strip $(SIGN_IDENTITY)),)
signed-spike:
	@echo "signed-spike: set SIGN_IDENTITY (environment or local.mk) to a signing identity" >&2
	@exit 1
else
signed-spike: app
	rm -rf dist/signed-spike
	mkdir -p dist/signed-spike
	cp -R $(APP) dist/signed-spike/
	codesign --force --deep --options runtime --preserve-metadata=entitlements --timestamp=none --sign "$(SIGN_IDENTITY)" dist/signed-spike/$(APP)
	codesign --verify --deep --strict dist/signed-spike/$(APP)
	@echo "==> dist/signed-spike/$(APP): its splits and suspend scenarios check it (docs/testing.md, Activity)"
endif

## hooks: use the repository's git hooks (once per clone): pre-commit refuses an
## app change unless VERSION is past the last release, with a CHANGELOG entry
hooks:
	git config core.hooksPath .githooks

# Overterm in Rust (docs/rust.md). Through mise when it is there, for the
# pinned Rust, Zig and cargo-deny; else what is on PATH — rustup takes the
# pinned Rust from rust-toolchain.toml by itself.
WITH_TOOLS := $(if $(shell command -v mise 2>/dev/null),mise exec --,)

# The app, and the programs it reads files with, which lie beside it.
RUST_PROGRAMS := --package overterm-app --package overterm-model3d --package overterm-pages \
	--package overterm-pictures --bins

## rust: build the Rust app; CONFIG=debug (as for make app) the debug one
rust:
	$(WITH_TOOLS) cargo build $(RUST_PROGRAMS) $(if $(filter debug,$(CONFIG)),,--release)

## rust-run: build the debug Rust app and open its window; FILE=<a file> with it
rust-run:
	$(WITH_TOOLS) cargo build $(RUST_PROGRAMS)
	$(WITH_TOOLS) cargo run --package overterm-app $(if $(FILE),-- "$(FILE)")

## rust-app: "Overterm Preview.app" in this checkout, beside the shipped app and
## touching nothing of it (docs/rust.md, The Mac's bundle); CONFIG=debug the debug
## one; signed with SIGN_IDENTITY (environment or local.mk) if set, else ad hoc
rust-app: rust rust-licenses
	$(WITH_TOOLS) cargo build --package overterm-cli --bins $(if $(filter debug,$(CONFIG)),,--release)
	SIGN_IDENTITY="$(strip $(SIGN_IDENTITY))" $(WITH_TOOLS) cargo run --quiet --locked --package overterm-bundle -- \
		"$(or $(CARGO_TARGET_DIR),target)/$(if $(filter debug,$(CONFIG)),debug,release)" "$(or $(INTO),.)"

## rust-test: every Rust crate's tests
rust-test:
	$(WITH_TOOLS) cargo test --workspace

## rust-lint: what CI refuses: formatting (make rust-lint FIX=1 puts it
## right), clippy's warnings
rust-lint:
	$(WITH_TOOLS) cargo fmt --all $(if $(FIX),,--check)
	$(WITH_TOOLS) cargo clippy --workspace --all-targets --locked -- -D warnings

## rust-deny: the crates' licences and known vulnerabilities (deny.toml)
rust-deny:
	$(WITH_TOOLS) cargo deny --locked check

## rust-bindings: write core/crates/ghostty-vt-sys/src/bindings.rs again from
## the pinned Ghostty's headers, after moving the pin (docs/rust.md); needs
## libclang, which Xcode has
rust-bindings:
	$(WITH_TOOLS) cargo run --package ghostty-vt-sys --features generate --example bindings
	$(WITH_TOOLS) cargo fmt --package ghostty-vt-sys

## rust-licenses: what the app ships and under which licences, as its page
## shows them, to target/licenses (docs/rust.md); CHECK=1 only says what lacks a text
rust-licenses:
	$(WITH_TOOLS) cargo run --quiet --locked --package overterm-licenses $(if $(CHECK),-- --check)

## rust-seed FROM=<worktree>: begin this worktree's Rust builds from another's,
## a copy that shares its disk blocks where the file system can (APFS): seconds
## and tens of MB in place of a minute and a GB. Our own crates' builds are
## left out: Cargo would take the other worktree's for this one's (docs/rust.md).
rust-seed:
	@test -d "$(FROM)/target" || { echo "rust-seed: FROM=<a worktree with a target folder>" >&2; exit 1; }
	@test ! -e target || { echo "rust-seed: this worktree has a target folder already" >&2; exit 1; }
	rm -rf target.seed
	cp $(if $(filter Darwin,$(shell uname)),-cRp,--reflink=auto -Rp) "$(FROM)/target" target.seed
	$(WITH_TOOLS) cargo clean --workspace --target-dir target.seed
	mv target.seed target

## rust-clean: remove this checkout's Rust builds (make clean is the Swift app's)
rust-clean:
	$(WITH_TOOLS) cargo clean

## clean: remove build products and the assembled app (keeps GhosttyKit)
clean:
	swift package clean
	rm -rf .build $(APP) dist
