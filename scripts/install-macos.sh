#!/bin/sh
# Installs build/Sokki.app into /Library/Input Methods and registers it with the system.
# Run scripts/build-macos.sh first. Copying into /Library asks for an administrator password.
# Enabling sokki is left to System Settings.
#
# 1. Builds system.dict with `sokki dict build` when `sokki dict check` fails, as when it is
#    missing or of an older format.
# 2. Replaces the installed app, and removes a copy from ~/Library/Input Methods, so that one
#    Sokki is installed.
# 3. Unregisters build/Sokki.app from LaunchServices, so one app holds the bundle id.
# 4. Stops a running Sokki, so the system starts the new one on the next key.
# 5. Registers the app and checks that its five input modes are registered.
# 6. Starts Sokki. On macOS 27, imklaunchagent failed to start an InputMethodKit app on demand
#    (LaunchInputMethod() status=-50), but a running one connects when selected.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if ! cargo run --release --locked -q -p sokki-cli -- dict check >/dev/null 2>&1; then
	cargo run --release --locked -p sokki-cli -- dict build
fi

app=build/Sokki.app
if [ ! -d "$app" ]; then
	echo "install-macos.sh: $app is missing; run scripts/build-macos.sh first" >&2
	exit 1
fi

dest="/Library/Input Methods/Sokki.app"
sudo rm -rf "$dest.new"
sudo cp -R "$app" "$dest.new"
sudo rm -rf "$dest"
sudo mv "$dest.new" "$dest"
rm -rf "$HOME/Library/Input Methods/Sokki.app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
	-u "$root/$app" || true

pkill -f "$dest/Contents/MacOS/Sokki" || true

swift scripts/macos-tis.swift register "$dest"
swift scripts/macos-tis.swift check "$dest"
open -g "$dest"
echo "Sokki is running. After the first install, log out and back in, then add Sokki in"
echo "System Settings > Keyboard > Input Sources."
