#!/bin/sh
# Builds build/Sokki.app, the macOS input method, signed ad hoc.
#
# 1. The Rust core as a universal (arm64 + x86_64) static library, build/rust/libsokki_ffi.a.
# 2. Swift bindings from that library, into the gitignored files under macos/Sources.
# 3. The Swift package, universal, in release mode.
# 4. The app bundle: the executable, Info.plist, the mode names, and the mode icons. It is
#    signed with SOKKI_SIGN_IDENTITY when set, else ad hoc.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

targets="aarch64-apple-darwin x86_64-apple-darwin"
for target in $targets; do
	cargo build --release --locked -p sokki-ffi --lib --target "$target"
done
mkdir -p build/rust
lipo -create -output build/rust/libsokki_ffi.a \
	target/aarch64-apple-darwin/release/libsokki_ffi.a \
	target/x86_64-apple-darwin/release/libsokki_ffi.a

rm -rf build/uniffi
cargo run --locked -q -p sokki-ffi --features bindgen --bin uniffi-bindgen -- generate \
	--library target/aarch64-apple-darwin/release/libsokki_ffi.a \
	--language swift --out-dir build/uniffi
cp build/uniffi/SokkiFFI.h macos/Sources/SokkiFFI/SokkiFFI.h
mkdir -p macos/Sources/SokkiKit/Generated
cp build/uniffi/SokkiKit.swift macos/Sources/SokkiKit/Generated/SokkiKit.swift

swift build -c release --package-path macos --arch arm64 --arch x86_64
bin=$(swift build -c release --package-path macos --arch arm64 --arch x86_64 --show-bin-path)

app=build/Sokki.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin/Sokki" "$app/Contents/MacOS/Sokki"
cp macos/Info.plist "$app/Contents/Info.plist"
cp -R macos/Resources/. "$app/Contents/Resources/"
swift scripts/macos-icons.swift "$app/Contents/Resources"
# Ad hoc unless SOKKI_SIGN_IDENTITY names a certificate, such as "Apple Development".
codesign --force --sign "${SOKKI_SIGN_IDENTITY:--}" "$app"
echo "built $root/$app"
