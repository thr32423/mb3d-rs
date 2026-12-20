#!/bin/sh
# Checks download.sh with local archives (MB3D_RS_URL) in a folder of its
# own: no network, no menus refreshed, nothing outside the folder touched.
#   sh tools/test_download.sh
set -eu
script=$(cd "$(dirname "$0")/.." && pwd)/download.sh
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
cd "$work"
HOME="$work/home"
XDG_DATA_HOME="$HOME/data"
XDG_CONFIG_HOME="$HOME/config"
XDG_CACHE_HOME="$HOME/cache"
MB3D_RS_URL="file://$work"
export HOME XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME MB3D_RS_URL
mkdir -p "$HOME" bin
for cmd in update-desktop-database kbuildsycoca6; do
  printf '#!/bin/sh\nexit 0\n' > "bin/$cmd"
  chmod +x "bin/$cmd"
done
export PATH="$work/bin:$PATH"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) asset=linux-x64 ;;
  Darwin-arm64) asset=macos-arm64 ;;
  Darwin-x86_64) asset=macos-x64 ;;
  *) echo "No archive on this platform"; exit 0 ;;
esac
archive=mb3d-rs-$asset.tar.gz
# (a name with brackets and spaces, and one the brackets would match as a
# pattern)
edited="M3Parameter/6 AM - [Torii] temple.m3p"
plain="M3Parameter/6 AM - T temple.m3p"
# the archive of a release: every file holds the text given
release() {
  pkg=mb3d-rs-v$1-test
  mkdir -p "$pkg/M3Parameter" "$pkg/man" "$pkg/completions"
  for path in mb3d Mandelbulb3D "$edited" "$plain" Mandelbulb3DMSeq.ini man/mb3d.1 completions/mb3d.bash completions/_mb3d completions/mb3d.fish mb3d-rs.png; do
    echo "$2" > "$pkg/$path"
  done
  tar czf "$archive" "$pkg"
  if command -v sha256sum > /dev/null; then
    sha256sum "$archive" > SHA256SUMS
  else
    shasum -a 256 "$archive" > SHA256SUMS
  fi
}
shared() {
  find "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$HOME/.local" \( -type f -o -type l \) 2> /dev/null | wc -l | tr -d " "
}
a="$HOME/install A"
b="$HOME/install B"

# a download that fails its check installs nothing
release 1.0.0 first
printf '%064d  %s\n' 0 "$archive" > SHA256SUMS
if sh "$script" "$a"; then exit 1; fi
test ! -e "$a"

# an update keeps the changed example and settings and the user's own
# file, brings back a deleted example and renews an untouched one
release 1.0.0 first
sh "$script" "$a"
echo custom > "$a/$edited"
echo my-settings > "$a/Mandelbulb3DMSeq.ini"
echo new > "$a/own.m3p"
sh "$script" "$a"
test "$(cat "$a/$edited")" = custom
release 1.0.1 second
rm "$a/Mandelbulb3D"
sh "$script" "$a"
test "$(cat "$a/$edited")" = custom
test "$(cat "$a/Mandelbulb3DMSeq.ini")" = my-settings
test "$(cat "$a/own.m3p")" = new
test "$(cat "$a/$plain")" = second
test "$(cat "$a/Mandelbulb3D")" = second
rm "$a/$plain"
sh "$script" "$a"
test "$(cat "$a/$plain")" = second

# a folder of an older download.sh (no list of checksums): what differs
# from the new release stays
rm "$a/.mb3d-rs-shipped"
release 1.0.2 third
sh "$script" "$a"
test "$(cat "$a/$plain")" = second
test "$(cat "$a/$edited")" = custom
test "$(cat "$a/mb3d")" = third
test -z "$(find "$HOME" -name '*.mb3d-keep')"

# a second folder takes the commands and the menu entry over: removing
# the first leaves them, removing the second removes all of them
sh "$script" "$b"
before=$(shared)
sh "$script" --uninstall "$a"
test "$(shared)" = "$before"
test "$(readlink "$HOME/.local/bin/mb3d")" = "$b/mb3d"
test -f "$XDG_DATA_HOME/man/man1/mb3d.1"
if [ "$(uname -s)" = Linux ]; then
  grep -Fq "$b/Mandelbulb3D" "$XDG_DATA_HOME/applications/mb3d-rs.desktop"
fi
# (a folder inside the other one is an installation of its own)
sh "$script" "$b/inner"
before=$(shared)
sh "$script" --uninstall "$b"
test "$(shared)" = "$before"
test "$(readlink "$HOME/.local/bin/mb3d")" = "$b/inner/mb3d"
sh "$script" "$b"
sh "$script" --uninstall "$b/"
test "$(shared)" = 0
test -f "$b/mb3d"
test "$(cat "$a/$edited")" = custom
echo "Installer checks passed."
