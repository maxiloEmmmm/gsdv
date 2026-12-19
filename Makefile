.PHONY: web-dev web-build build run run-tui pprof-run

fps ?= 4

web-dev:
	cd web && pnpm install --frozen-lockfile
	cd web && pnpm dev

web-build:
	cd web && pnpm install --frozen-lockfile
	cd web && pnpm build

# The embedded web UI, rebuilt only when its sources change.
WEB_SOURCES := $(shell find web/src -type f) web/index.html web/package.json web/pnpm-lock.yaml web/vite.config.js
web/dist/index.html: $(WEB_SOURCES)
	cd web && pnpm install --frozen-lockfile
	cd web && pnpm build

build: web-build
	GSDV_WEB_DEV=0 cargo build --release --locked --bin gsdv

run: web/dist/index.html
	GSDV_WEB_DEV=0 cargo run --release --locked --bin gsdv

# TUI only: the GUI (egui, wgpu) is not compiled.
run-tui: web/dist/index.html
	GSDV_WEB_DEV=0 cargo run --release --locked --no-default-features --bin gsdv -- tui --fps $(fps)

pprof-run: web-build
	RUSTFLAGS="-C force-frame-pointers=yes" cargo run --release --features pprof-run --bin gsdv
