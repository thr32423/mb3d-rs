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
# macOS mb3d of the same release; without it the iPad renders them itself.
# THUMB_CACHE (optional): a folder that keeps each picture under the
# SHA-256 of its example and the renderer, so an unchanged example is not
# rendered again (the workflow keeps it between builds)
if [ -n "${MB3D_CLI:-}" ]; then
  mkdir -p "$here/Data/Thumbnails"
  cache=${THUMB_CACHE:-}
  [ -n "$cache" ] && mkdir -p "$cache"
  engine=$(shasum -a 256 "$MB3D_CLI" | cut -c1-16)
  ( cd "$here/Data"
    for f in M3Parameter/*.m3p; do
      name=$(basename "$f" .m3p)
      out="Thumbnails/$name.png"
      key="$(shasum -a 256 "$f" | cut -c1-32)-$engine.png"
      if [ -n "$cache" ] && [ -s "$cache/$key" ]; then
        cp "$cache/$key" "$out"; echo kept >> "$here/.thumbs"; continue
      fi
      "$MB3D_CLI" "$f" --cpu -W 240 -o "$out" >/dev/null 2>&1 || { echo "no thumbnail: $name"; rm -f "$out"; continue; }
      # an upright picture: 240 high instead
      if [ "$(sips -g pixelHeight "$out" | awk '/pixelHeight/ {print $2}')" -gt 240 ]; then
        "$MB3D_CLI" "$f" --cpu -H 240 -o "$out" >/dev/null 2>&1 || { echo "no thumbnail: $name"; rm -f "$out"; continue; }
      fi
      [ -n "$cache" ] && cp "$out" "$cache/$key"
      echo made >> "$here/.thumbs"
    done )
  echo "thumbnails: $(ls "$here/Data/Thumbnails" | wc -l | tr -d ' ') of $(ls "$here/Data/M3Parameter"/*.m3p | wc -l | tr -d ' ') ($(grep -c kept "$here/.thumbs" 2>/dev/null || true) from the cache, $(grep -c made "$here/.thumbs" 2>/dev/null || true) rendered)"
  rm -f "$here/.thumbs"
fi

# the room view (Arrr, a private package): with ios/Arrr there the project
# gets the package and the app its "See it in your room"; without it the
# app is built as the public source gives it
spec="$here/project.yml"
if [ -f "$here/Arrr/Package.swift" ]; then
  spec="$here/project.arrr.yml"
  perl -pe 's/^# arrr:packages.*$/packages:\n  Arrr:\n    path: Arrr/; s/^    # arrr:dependency.*$/    dependencies:\n      - package: Arrr/' "$here/project.yml" > "$spec"
  echo "with the Arrr package"
fi

cd "$here" && xcodegen --spec "$spec"
