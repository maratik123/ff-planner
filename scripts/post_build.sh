#!/bin/sh
SW_FILE="$TRUNK_STAGING_DIR/sw.js"
trap 'rm -f "$SW_FILE.bak"' EXIT
GIT_SHA=$(git rev-parse --short HEAD 2>/dev/null || echo "")
if [ -n "$GIT_SHA" ] && git diff --quiet && git diff --cached --quiet; then
    VER="$GIT_SHA"
else
    VER="${GIT_SHA:-nogit}-$(date +%s)"
fi
sed -i.bak "s/__BUILD_VERSION__/$VER/g" "$SW_FILE"
