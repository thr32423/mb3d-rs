#!/bin/sh
# Runs the build and test steps of the CI workflow (.github/workflows/ci.yml)
# locally, so a push does not find out ten minutes later that, say, the build
# without the graphics card part is broken.
#
#   tools/check.sh                  run the checks
#   tools/check.sh --install-hook   also run them before every `git push`
#                                   that sends changes to the code
#
# The hook skips pushes that change only text (README, docs), runs just
# tools/test_download.sh for a push that changes only download.sh and its
# test (the test needs no built program), and can be bypassed once with
# `git push --no-verify`.
set -e
cd "$(dirname "$0")/.."

if [ "$1" = "--install-hook" ]; then
    hook=$(git rev-parse --git-path hooks)/pre-push
    cat > "$hook" <<'EOF'
#!/bin/sh
# installed by tools/check.sh --install-hook
zero=0000000000000000000000000000000000000000
code=no
download=no
while read -r lref lsha rref rsha; do
    [ "$lsha" = "$zero" ] && continue # a deleted branch or tag
    if [ "$rsha" = "$zero" ]; then
        range=$lsha # new on the remote: compare with what it has
        base=$(git merge-base "$lsha" "@{upstream}" 2>/dev/null) && range="$base..$lsha"
    else
        range="$rsha..$lsha"
    fi
    if git diff --name-only $range -- src examples tests build.rs Cargo.toml Cargo.lock .cargo .github tools ':!tools/test_download.sh' 2>/dev/null | grep -q .; then
        code=yes
    elif git diff --name-only $range -- download.sh tools/test_download.sh 2>/dev/null | grep -q .; then
        download=yes
    fi
done
if [ $code = no ]; then
    [ $download = no ] && exit 0
    echo "pre-push: only download.sh changed, running tools/test_download.sh (skip: git push --no-verify)"
    exec sh "$(git rev-parse --show-toplevel)/tools/test_download.sh"
fi
echo "pre-push: the code changed, running tools/check.sh (skip: git push --no-verify)"
exec "$(git rev-parse --show-toplevel)/tools/check.sh"
EOF
    chmod +x "$hook"
    echo "installed $hook"
    exit 0
fi

step() {
    echo "== $1"
    shift
    if ! "$@"; then
        echo "FAILED: $*" >&2
        exit 1
    fi
}
step "Build" cargo build --release
case "$(uname -s)" in
    Linux|Darwin)
        step "CLI exports" sh tools/test_cli_exports.sh
        step "Manual and completions" bash tools/test_cli_docs.sh
        step "Local installation" sh tools/test_download.sh
        ;;
esac
# (a separate target folder: the features differ, and the main one keeps
# its build; the same folder as the last step, which reuses this build)
step "Build the renderer alone (no desktop application)" env CARGO_TARGET_DIR=target/no-default-features cargo build --release --no-default-features --bin mb3d
step "Test" cargo test --release
step "Test without the optional parts" env CARGO_TARGET_DIR=target/no-default-features cargo test --release --no-default-features
echo "== all checks passed"
