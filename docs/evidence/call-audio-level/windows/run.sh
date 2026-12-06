#!/bin/bash
# One Windows run of 5 and 6 December 2026, with the machine's paths
# replaced by variables. $1 = run tag, $2 = DUCK_OPTOUT (0 or 1),
# $3 = the tone's endpoint (console or comms). PROBE: the built
# duckprobe.exe. TESTBIN: the call worker's test binary, built with
# measuring-test.diff applied in CHECKOUT. OUT: the output folder.
$PROBE watch 32 ${3:-console} > $OUT/watch_$1.log 2>&1 &
sleep 5
cd "$CHECKOUT"
DUCK_OPTOUT=$2 $TESTBIN --ignored --exact native_volume_tests::duck_measure_real_stack --nocapture > $OUT/test_$1.log 2>&1 &
TP=$!
sleep 9
$PROBE sessions > $OUT/sessions_$1.log 2>&1
wait $TP
wait
