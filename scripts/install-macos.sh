#!/bin/sh
# Installs build/Sokki.app into ~/Library/Input Methods and registers it with the system.
# Run scripts/build-macos.sh first. Enabling sokki is left to System Settings.
#
# 1. Builds system.dict with `sokki dict build` when sokki cannot convert with the one there,
#    as when it is missing or of an older format.
# 2. Replaces the installed app.
# 3. Stops a running Sokki, so the system starts the new one on the next key.
# 4. Registers the app and checks that its five input modes are registered.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if ! cargo run --release --locked -q -p sokki-cli -- convert か >/dev/null 2>&1; then
	cargo run --release --locked -p sokki-cli -- dict build
fi

app=build/Sokki.app
if [ ! -d "$app" ]; then
	echo "install-macos.sh: $app is missing; run scripts/build-macos.sh first" >&2
	exit 1
fi

methods="$HOME/Library/Input Methods"
dest="$methods/Sokki.app"
mkdir -p "$methods"
rm -rf "$dest.new"
cp -R "$app" "$dest.new"
rm -rf "$dest"
mv "$dest.new" "$dest"

pkill -f "$dest/Contents/MacOS/Sokki" || true

swift scripts/macos-tis.swift register "$dest"
swift scripts/macos-tis.swift check "$dest"
