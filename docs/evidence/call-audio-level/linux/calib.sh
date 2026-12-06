#!/bin/bash
# Reference level of each input as a mono capture of agc_in.monitor sees it (no libwebrtc).
# Corrected on 6 December 2026, after the runs of call-audio-level.md: it
# stops only its own playback, puts the default source back, and prints
# CALIB_DONE and exits 0 only when every step worked. What it measures is
# unchanged.
# Corrected again on 6 December 2026, after the review of commit 00183ca:
# it stops when paplay fails and rejects a capture made while it failed.
# Corrected a third time on 6 December 2026, after the review of commit
# 2ef8f15: it stops the capture as soon as paplay fails.
# Corrected a fourth time on 6 December 2026, after the review of commit
# 3fccbaf: it fails a capture that did not end by its timeout.
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
pactl info >/dev/null 2>&1 || { systemctl --user start pipewire pipewire-pulse wireplumber; sleep 3; }
old_source=$(pactl get-default-source) || { echo NO_DEFAULTS; exit 3; }
loop= step= mod= changed=0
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
# test sink is gone, so try for up to 3 s.
restore() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do pactl "$1" "$2" 2>/dev/null && return 0; sleep 0.3; done
  echo "RESTORE_FAILED: pactl $1 $2"; return 1
}
# Undoes what a step changed: its capture, its playback, its sink and the
# default.
cleanup() {
  local rc=0
  if [ -n "$step" ]; then kill "$step" 2>/dev/null; wait "$step" 2>/dev/null; step=; fi
  stop_loop || rc=3
  if [ -n "$mod" ]; then pactl unload-module "$mod" || rc=3; mod=; fi
  if [ "$changed" = 1 ]; then restore set-default-source "$old_source" || rc=3; changed=0; fi
  return "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
for wav in speech_30.wav speech_40.wav; do
  raw=~/agc/cap_$wav.raw
  mod=$(pactl load-module module-null-sink sink_name=agc_in) || { echo SETUP_FAILED; exit 3; }
  changed=1
  pactl set-default-source agc_in.monitor || { echo SETUP_FAILED; exit 3; }
  play_loop ~/agc/"$wav" & loop=$!
  sleep 2
  # A loop that has stopped already could not play the file.
  kill -0 "$loop" 2>/dev/null || exit 3
  # A capture that works ends only by the timeout, so its status is 124;
  # any other status is a failed capture. The size is checked too: at
  # least 10 s of 16-bit mono at 48 kHz. A playback failure stops the
  # capture, and cleanup then fails with PLAYBACK_FAILED.
  timeout 12 parec --device=agc_in.monitor --channels=1 --format=s16le --rate=48000 > "$raw" &
  step=$!
  wait_step "$step"; rc=$?; step=
  cleanup || exit 3
  [ "$rc" -eq 124 ] || { echo "CAPTURE_FAILED $wav status=$rc"; exit 3; }
  size=$(stat -c %s "$raw") && [ "$size" -ge 960000 ] || { echo "CAPTURE_SHORT $wav ${size:-0} bytes"; exit 3; }
  python3 - "$raw" "$wav" <<'PY' || { echo "CALC_FAILED $wav"; exit 3; }
import sys,array,math
a=array.array('h');a.frombytes(open(sys.argv[1],'rb').read());a=a[48000*1:]
x=[v/32768 for v in a];F=960
e=[sum(v*v for v in x[i:i+F])/F for i in range(0,len(x)-F+1,F)]
mean=10*math.log10(sum(e)/len(e)); act=[v for v in e if 10*math.log10(v+1e-20)>-60]
print("CALIB",sys.argv[2],"mono capture: time-mean %.1f dBFS, active-RMS %.1f dBFS, peak %.1f dBFS, %d s"%(mean,10*math.log10(sum(act)/len(act)),20*math.log10(max(abs(v) for v in x)),len(x)//48000))
PY
done
echo CALIB_DONE
