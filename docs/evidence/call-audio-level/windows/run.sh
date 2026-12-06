#!/bin/bash
# One Windows run of 5 and 6 December 2026, with the machine's paths
# replaced by variables. $1 = run tag, $2 = DUCK_OPTOUT (0 or 1),
# $3 = the tone's endpoint (console or comms). PROBE: the built
# duckprobe.exe. TESTBIN: the call worker's test binary, built with
# measuring-test.diff applied in CHECKOUT (absolute, or relative to
# CHECKOUT). OUT: the output folder.
# Corrected on 6 December 2026, after the review of commit 00183ca: it
# quotes the paths, writes every log to OUT also when OUT is relative, and
# exits nonzero when the watcher, the test or the session list fails. What
# it measures and when are unchanged.
: "${PROBE:?}" "${TESTBIN:?}" "${CHECKOUT:?}" "${OUT:?}"
OUT=$(cd "$OUT" && pwd) || exit 3
"$PROBE" watch 32 "${3:-console}" > "$OUT/watch_$1.log" 2>&1 &
WP=$!
sleep 5
(cd "$CHECKOUT" && DUCK_OPTOUT=$2 "$TESTBIN" --ignored --exact native_volume_tests::duck_measure_real_stack --nocapture) > "$OUT/test_$1.log" 2>&1 &
TP=$!
sleep 9
"$PROBE" sessions > "$OUT/sessions_$1.log" 2>&1
sp=$?
wait "$TP"; tp=$?
wait "$WP"; wp=$?
echo "RUN_STATUS $1 watch=$wp test=$tp sessions=$sp"
[ "$wp" -eq 0 ] && [ "$tp" -eq 0 ] && [ "$sp" -eq 0 ]
