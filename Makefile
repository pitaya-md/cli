.PHONY: build test install release lint-scripts lint-actions

build:
	cargo build --release

test:
	cargo test

install:
	cargo install --path . --locked

release:
	VERSION=$(VERSION) sh scripts/release.sh

lint-scripts:
	shellcheck install.sh uninstall.sh scripts/release.sh

lint-actions:
	actionlint
