#!/usr/bin/env bash
# Run with bash tools/test_cli_docs.sh [path/to/mb3d] after building.
set -eo pipefail
generator="$(cd "$(dirname "$0")" && pwd)/cli_docs.py"
exe=${1:-target/release/mb3d}
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
mkdir "$work/help"
"$exe" --version > "$work/help/version.txt"
"$exe" --help > "$work/help/main.txt"
commands=$(python3 "$generator" --commands)
for cmd in $commands; do
    "$exe" "$cmd" --help > "$work/help/$cmd.txt"
done
python3 "$generator" "$work/help" "$work"
cd "$work"
if command -v fish >/dev/null; then fish -n completions/mb3d.fish; fi
if command -v zsh >/dev/null; then zsh -n completions/_mb3d; fi
source completions/mb3d.bash
COMP_WORDS=(mb3d '')
COMP_CWORD=1
_mb3d
for cmd in $commands; do
    printf '%s\n' "${COMPREPLY[@]}" | grep -Fx "$cmd" >/dev/null
    grep -F "'$cmd:" completions/_mb3d >/dev/null
    grep -F " -a $cmd " completions/mb3d.fish >/dev/null
done
mkdir M3Parameter
sample='M3Parameter/6 AM - Torii temple.m3p'
touch "$sample"
COMP_WORDS=(mb3d M3Parameter/6)
_mb3d
[[ ${#COMPREPLY[@]} == 1 && ${COMPREPLY[0]} == "$sample" ]]
COMP_WORDS=(mb3d splat --sh)
COMP_CWORD=2
_mb3d
printf '%s\n' "${COMPREPLY[@]}" | grep -Fx -- --sh >/dev/null
echo "Completion checks passed."
