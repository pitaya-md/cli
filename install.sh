#!/bin/sh
set -eu

REPO=${PITAYA_CLI_REPO:-pitaya-md/cli}
INSTALL_DIR=${PITAYA_INSTALL_DIR:-"$HOME/.local/bin"}
VERSION=${PITAYA_VERSION:-}

info() {
	printf '%s\n' "$*"
}

fail() {
	printf 'error: %s\n' "$*" >&2
	exit 1
}

need() {
	command -v "$1" >/dev/null 2>&1 || fail "need $1"
}

download() {
	url=$1
	dest=$2
	if command -v curl >/dev/null 2>&1; then
		curl -fsSL "$url" -o "$dest"
	elif command -v wget >/dev/null 2>&1; then
		wget -qO "$dest" "$url"
	else
		fail "need curl or wget"
	fi
}

detect_os() {
	case $(uname -s) in
		Linux*) printf 'linux' ;;
		Darwin*) printf 'darwin' ;;
		MINGW*|MSYS*|CYGWIN*) printf 'windows' ;;
		*) fail "unsupported system: $(uname -s)" ;;
	esac
}

detect_arch() {
	case $(uname -m) in
		x86_64|amd64) printf 'amd64' ;;
		arm64|aarch64) printf 'arm64' ;;
		*) fail "unsupported architecture: $(uname -m)" ;;
	esac
}

latest_version() {
	if [ -n "${PITAYA_DOWNLOAD_BASE:-}" ]; then
		fail "set PITAYA_VERSION when PITAYA_DOWNLOAD_BASE is set"
	fi
	need curl
	location=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest")
	tag=${location##*/}
	if [ "$tag" = releases ]; then
		tag=$(curl -fsSL "https://api.github.com/repos/${REPO}/releases?per_page=1" | awk -F'"' '$2=="tag_name" {print $4; exit}')
	fi
	[ -n "$tag" ] || fail "could not resolve the latest release of ${REPO}"
	printf '%s' "$tag"
}

sha256_file() {
	if command -v sha256sum >/dev/null 2>&1; then
		sha256sum "$1" | awk '{print $1}'
	elif command -v shasum >/dev/null 2>&1; then
		shasum -a 256 "$1" | awk '{print $1}'
	else
		fail "need sha256sum or shasum"
	fi
}

OS=$(detect_os)
ARCH=$(detect_arch)
if [ -z "$VERSION" ]; then
	VERSION=$(latest_version)
fi
VERSION_NUMBER=${VERSION#v}
TAG="v${VERSION_NUMBER}"

if [ "$OS" = windows ]; then
	ARCHIVE="pitaya_${VERSION_NUMBER}_${OS}_${ARCH}.zip"
	BINARY=pitaya.exe
else
	ARCHIVE="pitaya_${VERSION_NUMBER}_${OS}_${ARCH}.tar.gz"
	BINARY=pitaya
fi

if [ -n "${PITAYA_DOWNLOAD_BASE:-}" ]; then
	BASE=${PITAYA_DOWNLOAD_BASE%/}
else
	BASE="https://github.com/${REPO}/releases/download/${TAG}"
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

info "Installing pitaya ${TAG} for ${OS}/${ARCH}"
download "${BASE}/${ARCHIVE}" "${TMP}/${ARCHIVE}"
download "${BASE}/checksums.txt" "${TMP}/checksums.txt"

EXPECTED=$(awk -v name="$ARCHIVE" '$2==name {print $1}' "${TMP}/checksums.txt")
[ -n "$EXPECTED" ] || fail "checksums.txt has no entry for ${ARCHIVE}"
ACTUAL=$(sha256_file "${TMP}/${ARCHIVE}")
[ "$EXPECTED" = "$ACTUAL" ] || fail "checksum mismatch for ${ARCHIVE}"

if [ "$OS" = windows ]; then
	need unzip
	unzip -q "${TMP}/${ARCHIVE}" -d "${TMP}/unpacked"
else
	mkdir -p "${TMP}/unpacked"
	tar -xzf "${TMP}/${ARCHIVE}" -C "${TMP}/unpacked"
fi

[ -f "${TMP}/unpacked/${BINARY}" ] || fail "archive does not contain ${BINARY}"
mkdir -p "$INSTALL_DIR"
cp "${TMP}/unpacked/${BINARY}" "${INSTALL_DIR}/${BINARY}"
chmod 755 "${INSTALL_DIR}/${BINARY}"

info "Installed ${INSTALL_DIR}/${BINARY}"
case ":$PATH:" in
	*":${INSTALL_DIR}:"*) ;;
	*) info "Add ${INSTALL_DIR} to PATH, then run: pitaya version" ;;
esac
