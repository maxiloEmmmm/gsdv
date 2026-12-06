.PHONY: web-dev web-build build run run-tui pprof-run

fps ?= 4

web-dev:
	cd web && pnpm install --frozen-lockfile
	cd web && pnpm dev

web-build:
	cd web && pnpm install --frozen-lockfile
	cd web && pnpm build

build: web-build
	GSDV_WEB_DEV=0 cargo build --release --locked --bin gsdv

run:
	GSDV_WEB_DEV=1 cargo run --release --locked --bin gsdv

run-tui:
	GSDV_WEB_DEV=1 cargo run --release --locked --manifest-path crates/gsdv-tui/Cargo.toml --bin gsdv-tui -- tui --fps $(fps)

pprof-run: web-build
	RUSTFLAGS="-C force-frame-pointers=yes" cargo run --release --features pprof-run --bin gsdv
