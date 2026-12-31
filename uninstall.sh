#!/bin/sh
set -eu

INSTALL_DIR=${PITAYA_INSTALL_DIR:-"$HOME/.local/bin"}

info() {
	printf '%s\n' "$*"
}

fail() {
	printf 'error: %s\n' "$*" >&2
	exit 1
}

removed=0
for name in pitaya pitaya.exe; do
	path="${INSTALL_DIR}/${name}"
	if [ -e "$path" ] || [ -L "$path" ]; then
		rm -f "$path"
		info "Removed ${path}"
		removed=1
	fi
done

if [ "$removed" -eq 0 ]; then
	fail "pitaya is not installed in ${INSTALL_DIR}"
fi
