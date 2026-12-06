#!/bin/bash
# usage: build.sh base|patched
. ~/agc/env.sh
cd ~/Persephone-agc
git checkout -q -- .
if [ "$1" = patched ]; then git apply ~/agc/work-1205.patch || { echo APPLY_FAILED; exit 3; }; fi
cat ~/agc/agc_test.rs >> crates/call-worker/src/native_volume_tests.rs
if [ "$1" = patched ]; then sed -i 's#//ADAPTIVE// ##' crates/call-worker/src/native_volume_tests.rs; fi
grep -n "ADAPTIVE\|set_adaptive_level" crates/call-worker/src/native_volume_tests.rs | head
git status --short
date +%T; start=$(date +%s)
cargo +1.99.1 test --locked -p persephone-call-worker --no-run 2>&1 | tail -40
rc=${PIPESTATUS[0]}
echo "BUILD_EXIT=$rc elapsed=$(( $(date +%s)-start ))s"
