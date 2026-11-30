#!/bin/bash
# Builds the iPad app on a Mac: the engine for the device and the Simulator,
# the data folders, the Xcode project. Needs Xcode, Rust and XcodeGen
# (brew install xcodegen).
#
#   ios/build.sh DATA        DATA: a folder with M3Formulas, EM_JIT_M3Formulas,
#                            M3Maps and M3Parameter (an mb3d-rs release)
#   then: open ios/MB3D.xcodeproj (or xcodebuild, see the workflow)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
data=${1:?usage: ios/build.sh DATA-FOLDER}

rustup target add aarch64-apple-ios aarch64-apple-ios-sim
for t in aarch64-apple-ios aarch64-apple-ios-sim; do
  CARGO_TARGET_DIR="$here/engine/target" cargo build --release --manifest-path "$here/engine/Cargo.toml" --target $t
done

rm -rf "$here/Data"
mkdir -p "$here/Data"
for d in M3Formulas EM_JIT_M3Formulas M3Maps M3Parameter; do
  cp -R "$data/$d" "$here/Data/$d"
done

# the examples' gallery pictures (the size of Thumbnails.side, 240 on the
# longer side), made here so the iPad shows them at once: MB3D_CLI is a
# macOS mb3d of the same release; without it the iPad renders them itself
if [ -n "${MB3D_CLI:-}" ]; then
  mkdir -p "$here/Data/Thumbnails"
  ( cd "$here/Data"
    for f in M3Parameter/*.m3p; do
      name=$(basename "$f" .m3p)
      out="Thumbnails/$name.png"
      "$MB3D_CLI" "$f" --cpu -W 240 -o "$out" >/dev/null 2>&1 || { echo "no thumbnail: $name"; rm -f "$out"; continue; }
      # an upright picture: 240 high instead
      if [ "$(sips -g pixelHeight "$out" | awk '/pixelHeight/ {print $2}')" -gt 240 ]; then
        "$MB3D_CLI" "$f" --cpu -H 240 -o "$out" >/dev/null 2>&1 || { echo "no thumbnail: $name"; rm -f "$out"; }
      fi
    done )
  echo "thumbnails: $(ls "$here/Data/Thumbnails" | wc -l | tr -d ' ') of $(ls "$here/Data/M3Parameter"/*.m3p | wc -l | tr -d ' ')"
fi

cd "$here" && xcodegen
