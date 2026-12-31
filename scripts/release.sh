#!/bin/sh
set -eu

ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
VERSION=${VERSION:-}
if [ -z "$VERSION" ]; then
	VERSION=$(git -C "$ROOT" describe --tags --exact-match 2>/dev/null || true)
fi
VERSION=${VERSION#v}
if [ -z "$VERSION" ]; then
	echo "VERSION is required, for example VERSION=0.2.0" >&2
	exit 1
fi

OUT="$ROOT/dist/release"
mkdir -p "$OUT"

host_target() {
	rustc -vV | awk '/^host:/ { print $2 }'
}

archive_os() {
	case $1 in
		*-linux-*) printf 'linux' ;;
		*-apple-darwin) printf 'darwin' ;;
		*-windows-*) printf 'windows' ;;
		*) echo "unsupported target $1" >&2; exit 1 ;;
	esac
}

archive_arch() {
	case $1 in
		x86_64-*) printf 'amd64' ;;
		aarch64-*) printf 'arm64' ;;
		*) echo "unsupported target $1" >&2; exit 1 ;;
	esac
}

build_one() {
	target=$1
	os=$(archive_os "$target")
	arch=$(archive_arch "$target")
	stage="$OUT/stage-${os}-${arch}"
	mkdir -p "$stage"
	name=pitaya
	archive="pitaya_${VERSION}_${os}_${arch}"
	if [ "$os" = windows ]; then
		name=pitaya.exe
	fi
	echo "building ${os}/${arch} ($target)"
	rustup target add "$target" >/dev/null
	cargo build --manifest-path "$ROOT/Cargo.toml" --release --locked --target "$target"
	cp "$ROOT/target/$target/release/$name" "$stage/$name"
	cp "$ROOT/LICENSE" "$ROOT/README.md" "$stage/"
	if [ "$os" = windows ]; then
		if command -v zip >/dev/null 2>&1; then
			(cd "$stage" && zip -q "$OUT/${archive}.zip" "$name" LICENSE README.md)
		else
			(cd "$stage" && "$SYSTEMROOT/System32/tar.exe" -a -cf "$OUT/${archive}.zip" "$name" LICENSE README.md)
		fi
		if [ "$(head -c 2 "$OUT/${archive}.zip")" != PK ]; then
			echo "${archive}.zip is not a zip file" >&2
			exit 1
		fi
	else
		tar -C "$stage" -czf "$OUT/${archive}.tar.gz" .
	fi
	rm -rf "$stage"
}

if [ -n "${TARGET:-}" ]; then
	build_one "$TARGET"
elif [ "${ALL:-}" = 1 ]; then
	build_one x86_64-unknown-linux-gnu
	build_one aarch64-unknown-linux-gnu
	build_one x86_64-apple-darwin
	build_one aarch64-apple-darwin
	build_one x86_64-pc-windows-msvc
	build_one aarch64-pc-windows-msvc
else
	build_one "$(host_target)"
fi

if [ "${PACK_INSTALLERS:-}" = 1 ] || [ -z "${TARGET:-}" ]; then
	cp "$ROOT/install.sh" "$ROOT/install.ps1" "$ROOT/uninstall.sh" "$ROOT/uninstall.ps1" "$OUT/"
	(
		cd "$OUT"
		if command -v sha256sum >/dev/null 2>&1; then
			sha256sum pitaya_* install.sh install.ps1 uninstall.sh uninstall.ps1 > checksums.txt
		else
			shasum -a 256 pitaya_* install.sh install.ps1 uninstall.sh uninstall.ps1 > checksums.txt
		fi
	)
fi

echo "release files in $OUT"
ls -1 "$OUT"
