#!/bin/sh
# Embeds the build version into the generated service worker (sw.js).
# Note: builds from a dirty working tree are NOT reproducible — the version
# becomes "<git-sha>-<unix-timestamp>" (or "nogit-<unix-timestamp>" without git)
# instead of the plain short SHA, so the sw.js content differs between runs
# even for identical source. Clean checkouts (no staged/unstaged changes) are
# deterministic: they embed the short SHA of HEAD.
SW_FILE="$TRUNK_STAGING_DIR/sw.js"
trap 'rm -f "$SW_FILE.bak"' EXIT
GIT_SHA=$(git rev-parse --short HEAD 2>/dev/null || echo "")
if [ -n "$GIT_SHA" ] && git diff --quiet && git diff --cached --quiet; then
    VER="$GIT_SHA"
else
    VER="${GIT_SHA:-nogit}-$(date +%s)"
fi
sed -i.bak "s/__BUILD_VERSION__/$VER/g" "$SW_FILE"
