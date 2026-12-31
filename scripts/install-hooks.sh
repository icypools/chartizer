#!/bin/sh
# Installs the repository's git hooks (scripts/hooks): the lines a commit message needs, the definition-of-done checks on
# commit and push, the review and the checks of the apps (scripts/validate-local.sh) before main. Run once after cloning.
cd "$(dirname "$0")/.." || exit 1
git config core.hooksPath scripts/hooks
chmod +x scripts/hooks/*
echo "Hooks installed: $(ls scripts/hooks | tr '\n' ' ')"
