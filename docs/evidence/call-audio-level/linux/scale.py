import wave,array,math,sys
d=sys.argv[1]
w=wave.open(d+"/speech_raw.wav");a=array.array('h',w.readframes(w.getnframes()));w.close()
x=[v/32768 for v in a];F=960
def act(x):
    e=[sum(v*v for v in x[i:i+F])/F for i in range(0,len(x)-F+1,F)]
    sel=[v for v in e if 10*math.log10(v+1e-20)>-60]
    return 10*math.log10(sum(sel)/len(sel)),len(sel)
for t in (-30,-40):
    g=1.0
    for _ in range(20):
        r,n=act([v*g for v in x]);g*=10**((t-r)/20)
    y=[v*g for v in x];r,n=act(y);pk=max(abs(v) for v in y)
    print(t,"rms %.2f"%r,"active frames",n,"peak %.2f dBFS"%(20*math.log10(pk)),"dur %.1fs"%(len(y)/48000))
    o=wave.open(f"{d}/speech_{-t}.wav","wb");o.setnchannels(1);o.setsampwidth(2);o.setframerate(48000)
    o.writeframes(array.array('h',[int(round(v*32768)) for v in y]).tobytes());o.close()
