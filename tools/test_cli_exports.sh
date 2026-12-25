#!/bin/sh
# Check the actual command line in a disposable folder.
set -eu
exe=${1:-target/release/mb3d}
case "$exe" in /*) ;; *) exe="$PWD/$exe" ;; esac
work=$(mktemp -d)
# (the commands are traced into a file: when a check fails, its last lines
# say which one, also for a plain test that prints nothing)
trap 'code=$?; set +x; [ "$code" = 0 ] || tail -n 30 "$work/trace.log" >&3; find "$work" -depth -delete' EXIT
cd "$work"
exec 3>&2 2> "$work/trace.log"
set -x
export HOME="$work" XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache"
export MB3D_PORTABLE=0 MB3D_GPU=0 MB3D_RESUME_DIR="$work/resume"
expect_status() {
    expected=$1
    shift
    code=0
    "$exe" "$@" > stdout.log 2> stderr.log || code=$?
    if [ "$code" != "$expected" ]; then
        cat stderr.log >&2
        echo "Expected exit $expected, got $code from mb3d $*" >&2
        exit 1
    fi
}
png_type() {
    # IHDR sample depth and colour type (the first line with numbers: the
    # od of macOS ends with an empty one)
    test "$(od -An -j24 -N2 -tu1 "$1" | awk 'NF { print $1, $2; exit }')" = "$2"
}

printf 'width = 32\nheight = 24\nlights = none\n[formula]\nname = Integer Power\n' > one.m3s
expect_status 0 one.m3s --save-m3p two.m3p
printf 'trailing fields' >> two.m3p
cp two.m3p original
expect_status 2 batch one.m3s two.m3p --format m3p
expect_status 2 batch two.m3p --format m3p -o .
expect_status 2 batch two.m3p --format m3p -o missing/.. -s width=64
test ! -e missing
echo one.m3s > one.png
expect_status 2 batch --list one.png
test "$(cat one.png)" = one.m3s
test ! -e one.m3p
expect_status 0 batch two.m3p --format m3p -o new
expect_status 0 batch two.m3p --format m3p -o new/../another
cmp original new/two.m3p
cmp original another/two.m3p
ln two.m3p one.m3p
expect_status 2 batch one.m3s two.m3p --format m3p
expect_status 2 two.m3p -o one.m3p
cmp original two.m3p
ln -s missing.png link.png
expect_status 2 one.m3s -o missing.png --depth link.png
test ! -e missing.png

expect_status 0 two.m3p --save-m3p copy.m3p --save-text copy.txt --save-scene copy.m3s
cmp original copy.m3p
test ! -e mb3d.png
for name in two.m3p copy.txt copy.m3s; do
    expect_status 0 "$name" -t 2 -o "$name.png"
    cmp two.m3p.png "$name.png"
done
expect_status 2 two.m3p --save-text both --save-scene ./both
test ! -e both
# A scene or parameters saved over their own file are allowed.
cp one.m3s self.m3s
expect_status 0 self.m3s -s width=48 --save-scene self.m3s
grep -q '^width = 48' self.m3s
cp two.m3p self.m3p
expect_status 0 self.m3p --save-m3p self.m3p
cmp two.m3p self.m3p
expect_status 2 self.m3s -o self.m3s
# The parameters are read before the scene is written over their file.
cp two.m3p over.m3p
expect_status 0 over.m3p --save-scene over.m3p --save-m3p backup.m3p
cmp two.m3p backup.m3p
grep -q '^width = ' over.m3p
grep -q '^width = 48' self.m3s
# An unsupported version 45 layout can still be copied byte for byte.
printf '\055\000\000\000' > extended.m3p
cat original >> extended.m3p
expect_status 0 extended.m3p --save-m3p exact.m3p
cmp extended.m3p exact.m3p

for name in foo foo_depth foo_depth_2; do cp one.m3s "$name.m3s"; done
set -- batch foo.m3s foo_depth.m3s foo_depth_2.m3s --depth --skip-existing -t 2 -o images
expect_status 0 "$@" --dry-run
grep -Fq foo_depth_2_depth.png stdout.log
test ! -e images
expect_status 0 "$@"
for stem in foo foo_depth_2 foo_depth_2_2; do
    png_type "images/$stem.png" "8 2"
    png_type "images/${stem}_depth.png" "16 0"
done
echo keep > images/foo.png
rm images/foo_depth.png
expect_status 0 "$@"
test "$(cat images/foo.png)" = keep
png_type images/foo_depth.png "16 0"
echo keep > images/foo_depth.png
: > images/foo.png
expect_status 0 "$@"
test "$(cat images/foo_depth.png)" = keep
png_type images/foo.png "8 2"

set -- animate one.m3s foo.m3s --name clip --frames 2 --frame 1 --depth --skip-existing -t 2 -o out
expect_status 0 "$@"
mv "out/ZBuf clip000001.png" depth.png
echo keep > out/clip000001.png
expect_status 0 "$@"
test "$(cat out/clip000001.png)" = keep
cmp depth.png "out/ZBuf clip000001.png"

echo 'width = bad' > invalid.m3s
expect_status 2 -W bad
expect_status 2 one.m3s --height=bad
expect_status 2 one.m3s another.m3s
expect_status 2 render one.m3s another.m3s
expect_status 0 one.m3s -o plain.png
expect_status 0 render one.m3s -o named.png
cmp plain.png named.png
expect_status 2 one.m3s -o pic.png --depth pic.png
expect_status 3 invalid.m3s -W 32
test ! -e pic.png
echo "CLI export checks passed."
