#!/bin/bash
# usage: measure.sh <tag> ; runs the series for the clone's current build
# Corrected on 6 December 2026, after the runs of call-audio-level.md: it
# stops only its own playback, puts the default source and sink back, and
# exits with the status of the first run that failed. What it measures is
# unchanged.
# Corrected again on 6 December 2026, after the review of commit 00183ca:
# it stops a run when paplay fails, stops the run's volume sampler before
# the next run, and fails a run in which no window measured speech.
# Corrected a third time on 6 December 2026, after the review of commit
# 2ef8f15: it stops the test as soon as paplay fails, and stops a test that
# runs longer than 300 s.
. ~/agc/env.sh || exit 3
tag=$1
cd ~/Persephone-agc || exit 3
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
pactl info >/dev/null 2>&1 || { systemctl --user start pipewire pipewire-pulse wireplumber 2>&1; sleep 3; }
pactl info | grep -i "server name"
old_source=$(pactl get-default-source) && old_sink=$(pactl get-default-sink) || { echo NO_DEFAULTS; exit 3; }
loop= sampler= step= mod= mod2= changed=0 status=0
tmp=$(mktemp) || exit 3
# Plays a file again and again. It stops with status 1 when paplay fails,
# and on TERM it stops its own paplay only and exits 0.
play_loop() {
  trap 'kill "$p" 2>/dev/null; wait "$p" 2>/dev/null; exit 0' TERM
  while true; do paplay --device=agc_in "$1" & p=$!; wait "$p" || exit 1; done
}
# Stops the loop; fails when the loop had already stopped on a paplay failure.
stop_loop() {
  local rc
  [ -n "$loop" ] || return 0
  kill "$loop" 2>/dev/null; wait "$loop"; rc=$?; loop=
  [ "$rc" -eq 0 ] || { echo "PLAYBACK_FAILED status=$rc"; return 1; }
}
# Waits for a step that runs under timeout. If the loop stops first,
# paplay failed: the step is stopped (timeout passes the signal to its
# whole process group) and the status is 3.
wait_step() {
  local rc stopped=0
  while kill -0 "$1" 2>/dev/null; do
    if [ "$stopped" = 0 ] && ! kill -0 "$loop" 2>/dev/null; then kill "$1" 2>/dev/null; stopped=1; fi
    sleep 0.2
  done
  wait "$1"; rc=$?
  [ "$stopped" = 0 ] || rc=3
  return "$rc"
}
# The old default can be a fallback node that comes back only after the
# test sinks are gone, so try for up to 3 s.
restore() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do pactl "$1" "$2" 2>/dev/null && return 0; sleep 0.3; done
  echo "RESTORE_FAILED: pactl $1 $2"; return 1
}
# Undoes what a run changed: its test, its playback, its volume sampler,
# its sinks and the defaults.
cleanup() {
  local rc=0 m
  if [ -n "$step" ]; then kill "$step" 2>/dev/null; wait "$step" 2>/dev/null; step=; fi
  stop_loop || rc=3
  if [ -n "$sampler" ]; then kill "$sampler" 2>/dev/null; wait "$sampler" 2>/dev/null; sampler=; fi
  for m in $mod $mod2; do pactl unload-module "$m" || rc=3; done
  mod= mod2=
  if [ "$changed" = 1 ]; then
    restore set-default-source "$old_source" || rc=3
    restore set-default-sink "$old_sink" || rc=3
    changed=0
  fi
  return "$rc"
}
trap 'cleanup; rm -f "$tmp"' EXIT
trap 'exit 130' INT TERM
# Keeps the status of the first run that failed.
note() { [ "$status" -ne 0 ] || status=$1; }
run() { # name wavfile  [ENV=VAL ...]
  local name=$1 wav=$2 out rc s
  shift 2
  echo "=== RUN $tag/$name wav=$wav env=$* start=$(date +%T)"
  mod=$(pactl load-module module-null-sink sink_name=agc_in) &&
    mod2=$(pactl load-module module-null-sink sink_name=agc_out) &&
    changed=1 &&
    pactl set-default-source agc_in.monitor &&
    pactl set-default-sink agc_out || { echo SETUP_FAILED; cleanup; return 3; }
  pactl list short sources
  pactl info | grep -i "default"
  play_loop ~/agc/"$wav" &
  loop=$!
  sleep 2
  # A loop that has stopped already could not play the file.
  kill -0 "$loop" 2>/dev/null || { cleanup; return 3; }
  ( sleep 14; echo VOLSAMPLE; pactl get-source-volume agc_in.monitor; pactl list source-outputs | grep -iE "Volume:|application.name|Mute" ) > ~/agc/vol_${tag}_${name}.txt 2>&1 &
  sampler=$!
  s=$(date +%s)
  # A playback failure stops the test (status 3), and cleanup then fails
  # with PLAYBACK_FAILED.
  timeout 300 env "$@" cargo +1.99.1 test --locked -p persephone-call-worker -- --ignored --exact --nocapture native_volume_tests::agc_measure_received_level > "$tmp" 2>&1 &
  step=$!
  wait_step "$step"; rc=$?; step=
  out=$(grep -E "^AGC|test result|panicked|error|FAILED|running" "$tmp")
  printf '%s\n' "$out"
  echo "RUN_EXIT=$rc elapsed=$(( $(date +%s)-s ))s"
  # The test passes also when no window had sound (for example, when ICE did
  # not connect), so a run counts only when the receiver and the sender
  # source both measured speech in at least one window.
  grep -qE '^AGC valid windows: receiver [1-9][0-9]* source [1-9]' <<<"$out" || { echo NO_VALID_WINDOWS; [ "$rc" -ne 0 ] || rc=4; }
  cleanup || { [ "$rc" -ne 0 ] || rc=3; }
  return "$rc"
}
run in30_rnn_on speech_30.wav A=1 || note $?
run in40_rnn_on speech_40.wav A=1 || note $?
run in40_rnn_off speech_40.wav AGC_NO_RNNOISE=1 || note $?
if [ "$tag" = base ]; then
  run in30_rnn_on_agcoff speech_30.wav AGC_OFF=1 || note $?
  run in40_rnn_on_agcoff speech_40.wav AGC_OFF=1 || note $?
fi
echo "ALL_DONE status=$status"
exit "$status"
