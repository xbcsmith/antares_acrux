# SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
# SPDX-License-Identifier: Apache-2.0
#
# Makefile for Acrux workspace

CARGO        ?= cargo
BLENDER      ?= /Applications/Blender.app/Contents/MacOS/Blender
LOD0_TRIS    ?= 2000
LOD1_TRIS    ?= 700
GEAR_LOD0_TRIS ?= 400
GEAR_LOD1_TRIS ?= 160
SCALE_ADJUST ?= 1.0
OFFSET       ?= 0,0,0
YAW_DEG      ?= 0
REF_HEIGHT_M ?= 1.80
GRIP_RATIO   ?= 0.18
PROJECT_NAME  = acrux
CAMPAIGN     ?= data/test_campaign
AREA         ?= outdoor_meadow

V = 0
Q = $(if $(filter 1,$V),,@)
M = $(shell printf "\033[34;1m$(PROJECT_NAME) >\033[0m")

# Default target
all: build

build: ; $(info $(M) building workspace...) @ ## Build all workspace crates
	$Q $(CARGO) build --workspace

build-release: ; $(info $(M) building workspace (release)...) @ ## Build all workspace crates in release mode
	$Q $(CARGO) build --workspace --release

build-linux: ; $(info $(M) building for x86_64-unknown-linux-gnu...) @ ## Cross-build for Linux x86_64
	$Q $(CARGO) build --workspace --target x86_64-unknown-linux-gnu

build-aarch64: ; $(info $(M) building for aarch64-unknown-linux-gnu...) @ ## Cross-build for Linux aarch64
	$Q $(CARGO) build --workspace --target aarch64-unknown-linux-gnu

build-windows: ; $(info $(M) building for x86_64-pc-windows-msvc...) @ ## Cross-build for Windows x86_64
	$Q $(CARGO) build --workspace --target x86_64-pc-windows-msvc

build-macos: ; $(info $(M) building for x86_64-apple-darwin...) @ ## Cross-build for macOS x86_64
	$Q $(CARGO) build --workspace --target x86_64-apple-darwin

run: ; $(info $(M) launching acrux-client ($(CAMPAIGN) / $(AREA))...) @ ## Run acrux-client for CAMPAIGN and AREA
	$Q $(CARGO) run -p acrux-client -- --campaign $(CAMPAIGN) --area $(AREA)

run-outdoor: ; $(info $(M) launching acrux-client (outdoor_meadow)...) @ ## Run acrux-client in the outdoor heightmap test area
	$Q $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area outdoor_meadow

run-dungeon: ; $(info $(M) launching acrux-client (dungeon_crypt)...) @ ## Run acrux-client in the WFC dungeon test area
	$Q $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area dungeon_crypt

run-sdk: ; $(info $(M) launching acrux-sdk...) @ ## Run the Acrux SDK campaign editor
	$Q $(CARGO) run -p acrux-sdk --features gui -- --campaign data/test_campaign

verify-headless: ; $(info $(M) running headless client verification...) @ ## Verify loading outdoor and dungeon test areas headlessly
	$Q $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area outdoor_meadow --headless-verify
	$Q $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area dungeon_crypt --headless-verify

validate: ; $(info $(M) validating campaign $(CAMPAIGN)...) @ ## Validate a campaign directory via acrux-cli
	$Q $(CARGO) run -p acrux-cli -- campaign validate $(CAMPAIGN)

gen-test-glbs: ; $(info $(M) generating test campaign .glb fixtures...) @ ## Regenerate .glb fixtures in data/test_campaign
	$Q $(CARGO) run -p acrux-cli -- campaign generate-test-glbs data/test_campaign

gen-test-audio: ; $(info $(M) generating test campaign .wav fixtures...) @ ## Regenerate .wav fixtures in data/test_campaign
	$Q $(CARGO) run -p acrux-cli -- campaign generate-test-audio data/test_campaign

bake-humanoid: ; $(info $(M) baking humanoid template $(INPUT) -> $(OUTPUT)...) @ ## Bake a humanoid .glb into an embedded .ahmt template (INPUT=... OUTPUT=...)
	$Q $(BLENDER) --background --python scripts/bake_humanoid_template.py -- \
		--input "$(INPUT)" --output "$(OUTPUT)" \
		--lod0-tris $(LOD0_TRIS) --lod1-tris $(LOD1_TRIS)

bake-gear: ; $(info $(M) baking gear template $(INPUT) [slot=$(SLOT)] -> $(OUTPUT)...) @ ## Scale-normalize and bake standalone weapon/gear .glb into campaign .glb or .ahmt (INPUT=... SLOT=... OUTPUT=...)
	$Q $(BLENDER) --background --python scripts/bake_gear_template.py -- \
		--input "$(INPUT)" --slot "$(SLOT)" --output "$(OUTPUT)" \
		--lod0-tris $(GEAR_LOD0_TRIS) --lod1-tris $(GEAR_LOD1_TRIS) \
		--scale-adjust $(SCALE_ADJUST) --offset "$(OFFSET)" --yaw-deg $(YAW_DEG) \
		--ref-height-m $(REF_HEIGHT_M) --grip-ratio $(GRIP_RATIO) \
		$(if $(REF_BODY),--reference-body "$(REF_BODY)",) \
		$(if $(PRESERVE_TEXTURES),--preserve-textures,) \
		$(if $(DEBUG_GLB),--export-debug-glb "$(DEBUG_GLB)",)

format: ; $(info $(M) formatting Rust code...) @ ## Format all Rust crates with cargo fmt
	$Q $(CARGO) fmt --all

format-check: ; $(info $(M) checking Rust formatting...) @ ## Check Rust formatting without modifying files
	$Q $(CARGO) fmt --all -- --check

check: ; $(info $(M) running cargo check...) @ ## Type-check all targets and features
	$Q $(CARGO) check --all-targets --all-features

lint: ; $(info $(M) running cargo clippy...) @ ## Lint all targets and features with warnings as errors
	$Q $(CARGO) clippy --all-targets --all-features -- -D warnings

test: ; $(info $(M) running nextest suite...) @ ## Run workspace unit and integration tests with nextest
	$Q $(CARGO) nextest run --all-features

doctest: ; $(info $(M) running workspace doctests...) @ ## Run all workspace documentation tests
	$Q $(CARGO) test --workspace --doc

audit: ; $(info $(M) running cargo audit...) @ ## Audit dependencies for security advisories
	$Q $(CARGO) audit --deny warnings

md-lint: ; $(info $(M) linting and formatting Markdown docs...) @ ## Lint and format Markdown files in docs/
	$Q find docs -name '*.md' -print0 | xargs -0 -I{} sh -c 'markdownlint --fix --config .markdownlint.json "{}" && prettier --write --parser markdown --prose-wrap always "{}"'

megalint: ; $(info $(M) running all quality gates...) @ ## Run fmt, check, clippy, nextest, doctest, validate, and headless verify
	$Q $(CARGO) fmt --all \
		&& $(CARGO) check --all-targets --all-features \
		&& $(CARGO) clippy --all-targets --all-features -- -D warnings \
		&& $(CARGO) nextest run --all-features \
		&& $(CARGO) test --workspace --doc \
		&& $(CARGO) run -p acrux-cli -- campaign validate data/test_campaign \
		&& $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area outdoor_meadow --headless-verify \
		&& $(CARGO) run -p acrux-client -- --campaign data/test_campaign --area dungeon_crypt --headless-verify

doc: ; $(info $(M) generating workspace documentation...) @ ## Build and open workspace rustdoc
	$Q $(CARGO) doc --workspace --no-deps --open

install-deps-fedora: ; $(info $(M) installing Fedora Linux build dependencies...) @ ## Install system libraries required to build on Fedora/RHEL
	sudo dnf install -y \
		alsa-lib-devel \
		libudev-devel \
		vulkan-loader-devel \
		libxkbcommon-devel \
		wayland-devel \
		libX11-devel \
		libXcursor-devel \
		libXrandr-devel \
		libXi-devel \
		fontconfig-devel \
		dbus-devel

clean: ; $(info $(M) cleaning build artifacts...) @ ## Remove Cargo build artifacts
	$Q $(CARGO) clean

help: ## Show available Make targets
	@grep -E '^[a-zA-Z0-9_-]+:.*?## .*$$' $(MAKEFILE_LIST) | \
		awk 'BEGIN {FS = ":.*?## "}; {printf "\033[36m%-18s\033[0m %s\n", $$1, $$2}'

.PHONY: all build build-release build-linux build-aarch64 build-windows build-macos install-deps-fedora \
	run run-outdoor run-dungeon run-sdk verify-headless validate gen-test-glbs gen-test-audio bake-humanoid bake-gear \
	format format-check check lint test doctest audit md-lint megalint doc clean help
