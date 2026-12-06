#!/bin/bash
# Reference level of each input as a mono capture of agc_in.monitor sees it (no libwebrtc).
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
pactl info >/dev/null 2>&1 || { systemctl --user start pipewire pipewire-pulse wireplumber; sleep 3; }
for wav in speech_30.wav speech_40.wav; do
  mod=$(pactl load-module module-null-sink sink_name=agc_in)
  pactl set-default-source agc_in.monitor
  ( while true; do paplay --device=agc_in ~/agc/$wav; done ) & loop=$!
  sleep 2
  timeout 12 parec --device=agc_in.monitor --channels=1 --format=s16le --rate=48000 > ~/agc/cap_$wav.raw
  kill $loop; pkill -f "paplay --device=agc_in"; wait $loop 2>/dev/null
  pactl unload-module $mod
  python3 - ~/agc/cap_$wav.raw $wav <<'PY'
import sys,array,math
a=array.array('h');a.frombytes(open(sys.argv[1],'rb').read());a=a[48000*1:]
x=[v/32768 for v in a];F=960
e=[sum(v*v for v in x[i:i+F])/F for i in range(0,len(x)-F+1,F)]
mean=10*math.log10(sum(e)/len(e)); act=[v for v in e if 10*math.log10(v+1e-20)>-60]
print("CALIB",sys.argv[2],"mono capture: time-mean %.1f dBFS, active-RMS %.1f dBFS, peak %.1f dBFS, %d s"%(mean,10*math.log10(sum(act)/len(act)),20*math.log10(max(abs(v) for v in x)),len(x)//48000))
PY
done
echo CALIB_DONE
