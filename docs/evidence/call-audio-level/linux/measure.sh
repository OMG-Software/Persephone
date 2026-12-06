#!/bin/bash
# usage: measure.sh <tag> ; runs the series for the clone's current build
# Corrected on 6 December 2026, after the runs of call-audio-level.md: it
# stops only its own playback, puts the default source and sink back, and
# exits with the status of the first run that failed. What it measures is
# unchanged.
. ~/agc/env.sh || exit 3
tag=$1
cd ~/Persephone-agc || exit 3
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
pactl info >/dev/null 2>&1 || { systemctl --user start pipewire pipewire-pulse wireplumber 2>&1; sleep 3; }
pactl info | grep -i "server name"
old_source=$(pactl get-default-source) && old_sink=$(pactl get-default-sink) || { echo NO_DEFAULTS; exit 3; }
loop= mod= mod2= changed=0 status=0
# Plays a file again and again; on TERM it stops its own paplay only.
play_loop() {
  trap 'kill "$p" 2>/dev/null; wait "$p" 2>/dev/null; exit 0' TERM
  while true; do paplay --device=agc_in "$1" & p=$!; wait "$p"; done
}
# The old default can be a fallback node that comes back only after the
# test sinks are gone, so try for up to 3 s.
restore() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do pactl "$1" "$2" 2>/dev/null && return 0; sleep 0.3; done
  echo "RESTORE_FAILED: pactl $1 $2"; return 1
}
# Undoes what a run changed: its playback, its sinks and the defaults.
cleanup() {
  local rc=0 m
  if [ -n "$loop" ]; then kill "$loop" 2>/dev/null; wait "$loop" 2>/dev/null; loop=; fi
  for m in $mod $mod2; do pactl unload-module "$m" || rc=3; done
  mod= mod2=
  if [ "$changed" = 1 ]; then
    restore set-default-source "$old_source" || rc=3
    restore set-default-sink "$old_sink" || rc=3
    changed=0
  fi
  return "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
# Keeps the status of the first run that failed.
note() { [ "$status" -ne 0 ] || status=$1; }
run() { # name wavfile  [ENV=VAL ...]
  name=$1; wav=$2; shift 2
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
  ( sleep 14; echo VOLSAMPLE; pactl get-source-volume agc_in.monitor; pactl list source-outputs | grep -iE "Volume:|application.name|Mute" ) > ~/agc/vol_${tag}_${name}.txt 2>&1 &
  s=$(date +%s)
  env "$@" cargo +1.99.1 test --locked -p persephone-call-worker -- --ignored --exact --nocapture native_volume_tests::agc_measure_received_level 2>&1 | grep -E "^AGC|test result|panicked|error|FAILED|running"
  local rc=${PIPESTATUS[0]}
  echo "RUN_EXIT=$rc elapsed=$(( $(date +%s)-s ))s"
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
