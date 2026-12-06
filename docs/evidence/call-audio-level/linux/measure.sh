#!/bin/bash
# usage: measure.sh <tag> ; runs the series for the clone's current build
. ~/agc/env.sh
tag=$1
cd ~/Persephone-agc
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
pactl info >/dev/null 2>&1 || { systemctl --user start pipewire pipewire-pulse wireplumber 2>&1; sleep 3; }
pactl info | grep -i "server name"
run() { # name wavfile  [ENV=VAL ...]
  name=$1; wav=$2; shift 2
  echo "=== RUN $tag/$name wav=$wav env=$* start=$(date +%T)"
  mod=$(pactl load-module module-null-sink sink_name=agc_in)
  mod2=$(pactl load-module module-null-sink sink_name=agc_out)
  pactl set-default-source agc_in.monitor
  pactl set-default-sink agc_out
  pactl list short sources
  pactl info | grep -i "default"
  ( while true; do paplay --device=agc_in ~/agc/$wav; done ) &
  loop=$!
  sleep 2
  ( sleep 14; echo VOLSAMPLE; pactl get-source-volume agc_in.monitor; pactl list source-outputs | grep -iE "Volume:|application.name|Mute" ) > ~/agc/vol_${tag}_${name}.txt 2>&1 &
  s=$(date +%s)
  env "$@" cargo +1.99.1 test --locked -p persephone-call-worker -- --ignored --exact --nocapture native_volume_tests::agc_measure_received_level 2>&1 | grep -E "^AGC|test result|panicked|error|FAILED|running"
  echo "RUN_EXIT=${PIPESTATUS[0]} elapsed=$(( $(date +%s)-s ))s"
  kill $loop 2>/dev/null; pkill -f "paplay --device=agc_in" 2>/dev/null; wait $loop 2>/dev/null
  pactl unload-module $mod; pactl unload-module $mod2
}
run in30_rnn_on speech_30.wav A=1
run in40_rnn_on speech_40.wav A=1
run in40_rnn_off speech_40.wav AGC_NO_RNNOISE=1
if [ "$tag" = base ]; then
  run in30_rnn_on_agcoff speech_30.wav AGC_OFF=1
  run in40_rnn_on_agcoff speech_40.wav AGC_OFF=1
fi
echo ALL_DONE
