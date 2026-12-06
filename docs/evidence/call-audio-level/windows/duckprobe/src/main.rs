use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const F1: f64 = 997.0;
const F2: f64 = 1499.0;
const AMP: f32 = 0.1;
const VOL: f32 = 0.1;
const WIN_SECS: f64 = 0.25;

type Book = Arc<Mutex<Vec<(Instant, f64, f64)>>>;

fn hr<T>(what: &str, r: windows::core::Result<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            println!("  !! {what} failed: HRESULT 0x{:08X} ({})", e.code().0 as u32, e.message());
            None
        }
    }
}

struct Com;
impl Com {
    fn new() -> Com {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn enumerator() -> IMMDeviceEnumerator {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).unwrap() }
}

fn dev_id(d: &IMMDevice) -> String {
    unsafe {
        match d.GetId() {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            }
            Err(_) => "?".into(),
        }
    }
}

fn pwstr_string(r: windows::core::Result<windows::core::PWSTR>) -> String {
    match r {
        Ok(p) => unsafe {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        },
        Err(e) => format!("<err 0x{:08X}>", e.code().0 as u32),
    }
}

fn print_ids(tag: &str, c: &IAudioSessionControl) {
    match c.cast::<IAudioSessionControl2>() {
        Ok(c2) => unsafe {
            println!(
                "  [{tag}] SessionIdentifier={}\n  [{tag}] SessionInstanceIdentifier={}\n  [{tag}] pid={:?}",
                pwstr_string(c2.GetSessionIdentifier()),
                pwstr_string(c2.GetSessionInstanceIdentifier()),
                c2.GetProcessId()
            );
        },
        Err(e) => println!("  !! [{tag}] cast to Control2 failed 0x{:08X}", e.code().0 as u32),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Opt {
    None,
    Manager,
    Stream,
    CommCategory,
}

fn manager_control(dev: &IMMDevice) -> Option<IAudioSessionControl> {
    let m: IAudioSessionManager2 = hr("Activate(IAudioSessionManager2)", unsafe { dev.Activate(CLSCTX_ALL, None) })?;
    hr("GetAudioSessionControl(None,0)", unsafe { m.GetAudioSessionControl(None, 0) })
}

struct Worker {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}
impl Worker {
    fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn role_name(r: ERole) -> &'static str {
    if r == eCommunications { "eCommunications" } else { "eConsole" }
}

fn start_render(role: ERole, freq: f64, opt: Opt, label: &'static str) -> Worker {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let (tx, rx) = mpsc::channel::<()>();
    let join = thread::spawn(move || {
        let _com = Com::new();
        let en = enumerator();
        let dev = match hr("GetDefaultAudioEndpoint(render)", unsafe { en.GetDefaultAudioEndpoint(eRender, role) }) {
            Some(d) => d,
            None => { let _ = tx.send(()); return; }
        };
        println!("  [{label}] render on {} endpoint {}", role_name(role), dev_id(&dev));
        if opt == Opt::Manager {
            if let Some(c) = manager_control(&dev) {
                print_ids(&format!("{label} manager-ctl (before stream)"), &c);
                if let Ok(c2) = c.cast::<IAudioSessionControl2>() {
                    hr("SetDuckingPreference(TRUE) via manager", unsafe { c2.SetDuckingPreference(true) });
                }
            }
        }
        let client: IAudioClient = match hr("Activate(IAudioClient)", unsafe { dev.Activate(CLSCTX_ALL, None) }) {
            Some(c) => c,
            None => { let _ = tx.send(()); return; }
        };
        if opt == Opt::CommCategory {
            if let Ok(c2) = client.cast::<IAudioClient2>() {
                let props = AudioClientProperties {
                    cbSize: std::mem::size_of::<AudioClientProperties>() as u32,
                    bIsOffload: false.into(),
                    eCategory: AudioCategory_Communications,
                    Options: AUDCLNT_STREAMOPTIONS_NONE,
                };
                hr("SetClientProperties(Communications)", unsafe { c2.SetClientProperties(&props) });
            }
        }
        let rate = 48000u32;
        let fmt = WAVEFORMATEX {
            wFormatTag: 3, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 4,
            nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if hr("render Initialize", unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &fmt, None) }).is_none() {
            let _ = tx.send(()); return;
        }
        let ev: HANDLE = hr("CreateEventW", unsafe { CreateEventW(None, false, false, PCWSTR::null()) }).unwrap();
        hr("render SetEventHandle", unsafe { client.SetEventHandle(ev) });
        if let Some(v) = hr("render ISimpleAudioVolume", unsafe { client.GetService::<ISimpleAudioVolume>() }) {
            hr("SetMasterVolume", unsafe { v.SetMasterVolume(VOL, std::ptr::null()) });
        }
        let stream_ctl = hr("render GetService(IAudioSessionControl)", unsafe { client.GetService::<IAudioSessionControl>() });
        if opt != Opt::None {
            if let Some(c) = &stream_ctl {
                print_ids(&format!("{label} stream-ctl"), c);
            }
            if let Some(c) = manager_control(&dev) {
                print_ids(&format!("{label} manager-ctl (after stream init)"), &c);
            }
        }
        if opt == Opt::Stream {
            if let Some(c) = &stream_ctl {
                if let Ok(c2) = c.cast::<IAudioSessionControl2>() {
                    hr("SetDuckingPreference(TRUE) via stream ctl (after Initialize, before Start)", unsafe { c2.SetDuckingPreference(true) });
                }
            }
        }
        let size = unsafe { client.GetBufferSize() }.unwrap_or(0);
        let rc: IAudioRenderClient = match hr("GetService(IAudioRenderClient)", unsafe { client.GetService() }) {
            Some(r) => r, None => { let _ = tx.send(()); return; }
        };
        let mut n: u64 = 0;
        let mut fill = |frames: u32| {
            if frames == 0 { return; }
            if let Some(p) = hr("GetBuffer", unsafe { rc.GetBuffer(frames) }) {
                let s = unsafe { std::slice::from_raw_parts_mut(p as *mut f32, frames as usize) };
                for x in s.iter_mut() {
                    *x = AMP * (2.0 * PI * freq * (n as f64) / rate as f64).sin() as f32;
                    n += 1;
                }
                hr("ReleaseBuffer", unsafe { rc.ReleaseBuffer(frames, 0) });
            }
        };
        fill(size);
        hr("render Start", unsafe { client.Start() });
        let _ = tx.send(());
        while !stop2.load(Ordering::SeqCst) {
            unsafe { WaitForSingleObject(ev, 200) };
            let pad = unsafe { client.GetCurrentPadding() }.unwrap_or(size);
            fill(size.saturating_sub(pad));
        }
        let _ = unsafe { client.Stop() };
    });
    let _ = rx.recv();
    Worker { stop, join: Some(join) }
}

fn start_capture(role: ERole) -> Worker {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let (tx, rx) = mpsc::channel::<()>();
    let join = thread::spawn(move || {
        let _com = Com::new();
        let en = enumerator();
        let dev = match hr("GetDefaultAudioEndpoint(capture)", unsafe { en.GetDefaultAudioEndpoint(eCapture, role) }) {
            Some(d) => d, None => { let _ = tx.send(()); return; }
        };
        println!("  capture on {} endpoint {}", role_name(role), dev_id(&dev));
        let client: IAudioClient = match hr("Activate capture", unsafe { dev.Activate(CLSCTX_ALL, None) }) {
            Some(c) => c, None => { let _ = tx.send(()); return; }
        };
        let fmt = match hr("capture GetMixFormat", unsafe { client.GetMixFormat() }) {
            Some(f) => f, None => { let _ = tx.send(()); return; }
        };
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST;
        let ok = hr("capture Initialize", unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, fmt, None) });
        unsafe { CoTaskMemFree(Some(fmt as *const _)) };
        if ok.is_none() { let _ = tx.send(()); return; }
        let ev = hr("CreateEventW", unsafe { CreateEventW(None, false, false, PCWSTR::null()) }).unwrap();
        hr("capture SetEventHandle", unsafe { client.SetEventHandle(ev) });
        let cc: IAudioCaptureClient = match hr("GetService(IAudioCaptureClient)", unsafe { client.GetService() }) {
            Some(r) => r, None => { let _ = tx.send(()); return; }
        };
        if hr("capture Start", unsafe { client.Start() }).is_some() {
            println!("  capture stream started");
        }
        let _ = tx.send(());
        while !stop2.load(Ordering::SeqCst) {
            unsafe { WaitForSingleObject(ev, 100) };
            loop {
                let n = unsafe { cc.GetNextPacketSize() }.unwrap_or(0);
                if n == 0 { break; }
                let mut data = std::ptr::null_mut();
                let (mut frames, mut fl) = (0u32, 0u32);
                if unsafe { cc.GetBuffer(&mut data, &mut frames, &mut fl, None, None) }.is_err() { break; }
                // data is deliberately never read.
                let _ = unsafe { cc.ReleaseBuffer(frames) };
            }
        }
        let _ = unsafe { client.Stop() };
    });
    let _ = rx.recv();
    Worker { stop, join: Some(join) }
}

fn goertzel(x: &[f32], rate: f64, f: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im) = (0.0f64, 0.0f64);
    let mut wsum = 0.0f64;
    for (i, &s) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / (n as f64 - 1.0)).cos();
        let a = 2.0 * PI * f * i as f64 / rate;
        re += w * s as f64 * a.cos();
        im -= w * s as f64 * a.sin();
        wsum += w;
    }
    let amp = 2.0 * (re * re + im * im).sqrt() / wsum;
    20.0 * amp.max(1e-10).log10()
}

fn start_loopback(role: ERole, emit: Box<dyn Fn(f64, f64) + Send>) -> Worker {
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let (tx, rx) = mpsc::channel::<()>();
    let join = thread::spawn(move || {
        let _com = Com::new();
        let en = enumerator();
        let dev = match hr("GetDefaultAudioEndpoint(render, loopback)", unsafe { en.GetDefaultAudioEndpoint(eRender, role) }) {
            Some(d) => d, None => { let _ = tx.send(()); return; }
        };
        println!("  loopback on {} endpoint {}", role_name(role), dev_id(&dev));
        let client: IAudioClient = match hr("Activate loopback", unsafe { dev.Activate(CLSCTX_ALL, None) }) {
            Some(c) => c, None => { let _ = tx.send(()); return; }
        };
        let fmt = match hr("loopback GetMixFormat", unsafe { client.GetMixFormat() }) {
            Some(f) => f, None => { let _ = tx.send(()); return; }
        };
        let (ch, rate, bits, tag) = unsafe {
            let f = *fmt;
            (f.nChannels as usize, f.nSamplesPerSec, f.wBitsPerSample, f.wFormatTag)
        };
        println!("  loopback mix format: ch={ch} rate={rate} bits={bits} tag=0x{tag:X}");
        let ok = hr("loopback Initialize", unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 10_000_000, 0, fmt, None)
        });
        unsafe { CoTaskMemFree(Some(fmt as *const _)) };
        if ok.is_none() { let _ = tx.send(()); return; }
        let cc: IAudioCaptureClient = match hr("loopback GetService", unsafe { client.GetService() }) {
            Some(r) => r, None => { let _ = tx.send(()); return; }
        };
        hr("loopback Start", unsafe { client.Start() });
        let _ = tx.send(());
        let win = (rate as f64 * WIN_SECS) as usize;
        let mut buf: Vec<f32> = Vec::with_capacity(win);
        while !stop2.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(10));
            loop {
                let n = unsafe { cc.GetNextPacketSize() }.unwrap_or(0);
                if n == 0 { break; }
                let mut data = std::ptr::null_mut();
                let (mut frames, mut fl) = (0u32, 0u32);
                if unsafe { cc.GetBuffer(&mut data, &mut frames, &mut fl, None, None) }.is_err() { break; }
                let silent = fl & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                for i in 0..frames as usize {
                    let v = if silent || data.is_null() {
                        0.0
                    } else if bits == 32 {
                        unsafe { *(data as *const f32).add(i * ch) }
                    } else {
                        unsafe { *(data as *const i16).add(i * ch) as f32 / 32768.0 }
                    };
                    buf.push(v);
                    if buf.len() == win {
                        let a = goertzel(&buf, rate as f64, F1);
                        let b = goertzel(&buf, rate as f64, F2);
                        emit(a, b);
                        buf.clear();
                    }
                }
                let _ = unsafe { cc.ReleaseBuffer(frames) };
            }
        }
        let _ = unsafe { client.Stop() };
    });
    let _ = rx.recv();
    Worker { stop, join: Some(join) }
}

/// Starts a separate measurer process that does the loopback capture and prints "W f1 f2" lines.
fn spawn_measurer(role: &str, book: Book) -> std::process::Child {
    use std::io::{BufRead, BufReader};
    let mut ch = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--measure", role])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let out = ch.stdout.take().unwrap();
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("W ") {
                let mut it = rest.split_whitespace().map(|x| x.parse::<f64>().unwrap_or(f64::NAN));
                if let (Some(a), Some(b)) = (it.next(), it.next()) {
                    book.lock().unwrap().push((Instant::now(), a, b));
                }
            } else {
                println!("{line}");
            }
        }
    });
    ch
}


fn epoch_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
}

fn list_sessions(flow: EDataFlow, role: ERole, label: &str) {
    let en = enumerator();
    let Some(dev) = hr("GetDefaultAudioEndpoint", unsafe { en.GetDefaultAudioEndpoint(flow, role) }) else { return };
    println!("SESSIONS {label} endpoint {}", dev_id(&dev));
    let Some(m): Option<IAudioSessionManager2> = hr("Activate mgr", unsafe { dev.Activate(CLSCTX_ALL, None) }) else { return };
    let Some(e) = hr("GetSessionEnumerator", unsafe { m.GetSessionEnumerator() }) else { return };
    let n = unsafe { e.GetCount() }.unwrap_or(0);
    for i in 0..n {
        let Ok(c) = (unsafe { e.GetSession(i) }) else { continue };
        let state = unsafe { c.GetState() }.map(|s| s.0).unwrap_or(-1);
        let name = pwstr_string(unsafe { c.GetDisplayName() });
        let (pid, sys) = match c.cast::<IAudioSessionControl2>() {
            Ok(c2) => (unsafe { c2.GetProcessId() }.unwrap_or(0), unsafe { c2.IsSystemSoundsSession() }.is_ok() && unsafe { c2.IsSystemSoundsSession() } == windows::core::HRESULT(0)),
            Err(_) => (0, false),
        };
        let (vol, mute) = match c.cast::<ISimpleAudioVolume>() {
            Ok(v) => (unsafe { v.GetMasterVolume() }.unwrap_or(-1.0), unsafe { v.GetMute() }.map(|b| b.as_bool()).unwrap_or(false)),
            Err(_) => (-1.0, false),
        };
        println!("  pid={pid} state={state}(0=inactive,1=active,2=expired) name={name:?} vol={vol:.3} mute={mute} system_sounds={sys}");
    }
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
}

/// Windows whose end falls in [to - secs, to].
fn measure(book: &Book, to: Instant, secs: f64) -> (f64, f64, usize) {
    let from = to - Duration::from_secs_f64(secs);
    let g = book.lock().unwrap();
    let sel: Vec<_> = g.iter().filter(|(t, _, _)| *t >= from && *t <= to).collect();
    (mean(&sel.iter().map(|x| x.1).collect::<Vec<_>>()), mean(&sel.iter().map(|x| x.2).collect::<Vec<_>>()), sel.len())
}

fn phase(name: &str, secs: f64, measure_secs: f64, book: &Book, book_f1: Option<&Book>) {
    thread::sleep(Duration::from_secs_f64(secs));
    let end = Instant::now();
    let (a, b, n) = measure(book, end, measure_secs);
    let (a, n1) = match book_f1 {
        Some(b1) => { let (x, _, n) = measure(b1, end, measure_secs); (x, n) }
        None => (a, n),
    };
    println!("RESULT {name}: f1(997)={a:.1} dBFS  f2(1499)={b:.1} dBFS  (windows f1={n1}, f2={n})");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--measure") {
        let _com = Com::new();
        let role = if args.get(2).map(String::as_str) == Some("comms") { eCommunications } else { eConsole };
        let w = start_loopback(role, Box::new(|a, b| println!("W {a:.3} {b:.3}")));
        thread::sleep(Duration::from_secs(40));
        w.stop();
        return;
    }
    if args.get(1).map(String::as_str) == Some("--child0") {
        thread::sleep(Duration::from_secs(40));
        return;
    }
    if args.get(1).map(String::as_str) == Some("--child") {
        let _com = Com::new();
        let role = if args.get(2).map(String::as_str) == Some("comms") { eCommunications } else { eConsole };
        let w = start_render(role, F2, Opt::None, "child");
        thread::sleep(Duration::from_secs(40));
        w.stop();
        return;
    }
    if args.get(1).map(String::as_str) == Some("sessions") {
        let _com = Com::new();
        println!("T {}", epoch_ms());
        list_sessions(eRender, eConsole, "render-console");
        list_sessions(eRender, eCommunications, "render-comms");
        list_sessions(eCapture, eConsole, "capture-console");
        list_sessions(eCapture, eCommunications, "capture-comms");
        return;
    }
    if args.get(1).map(String::as_str) == Some("watch") {
        use std::io::{BufRead, BufReader};
        let secs: u64 = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(30);
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(&exe).args(["--child", args.get(3).map(String::as_str).unwrap_or("console")]).stdout(std::process::Stdio::inherit()).spawn().unwrap();
        thread::sleep(Duration::from_millis(500));
        let mut ch = std::process::Command::new(&exe).args(["--measure", args.get(3).map(String::as_str).unwrap_or("console")]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let out = ch.stdout.take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(secs);
        println!("WATCH start epoch_ms={}", epoch_ms());
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(rest) = line.strip_prefix("W ") {
                    let mut it = rest.split_whitespace();
                    let _ = it.next();
                    println!("F2 {} {}", epoch_ms(), it.next().unwrap_or("?"));
                } else {
                    println!("{line}");
                }
            }
        });
        while Instant::now() < deadline { thread::sleep(Duration::from_millis(100)); }
        let _ = ch.kill(); let _ = ch.wait();
        let _ = child.kill(); let _ = child.wait();
        println!("WATCH end epoch_ms={}", epoch_ms());
        return;
    }
    let scenario = args.get(1).cloned().unwrap_or_else(|| "abc".into());
    let cap_role = match args.get(2).map(String::as_str) {
        Some("console") => eConsole,
        _ => eCommunications,
    };
    let _com = Com::new();
    let book: Book = Arc::new(Mutex::new(Vec::new()));
    let mut lb = spawn_measurer("console", book.clone());
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(if std::env::var("NOCHILD").is_ok() { "--child0" } else { "--child" })
        .stdout(std::process::Stdio::inherit())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(1000));
    println!("scenario={scenario} capture-role={}", role_name(cap_role));

    match scenario.as_str() {
        "abc" => {
            let r = start_render(eConsole, F1, Opt::None, "parent");
            phase("A both tones, no capture", 2.5, 1.5, &book, None);
            let c = start_capture(cap_role);
            phase("B capture on", 2.5, 1.5, &book, None);
            c.stop();
            phase("C capture released", 2.5, 1.5, &book, None);
            r.stop();
        }
        "d" => {
            // release a first stream, then opt out through the manager, then a new stream
            let r0 = start_render(eConsole, F1, Opt::None, "parent-first");
            thread::sleep(Duration::from_millis(300));
            r0.stop();
            let r = start_render(eConsole, F1, Opt::Manager, "parent-D");
            phase("D0 new stream after manager opt-out, no capture", 1.8, 1.0, &book, None);
            let c = start_capture(cap_role);
            phase("D1 capture on", 2.5, 1.5, &book, None);
            c.stop();
            r.stop();
        }
        "e" => {
            let r = start_render(eConsole, F1, Opt::Stream, "parent-E");
            phase("E0 stream-ctl opt-out, no capture", 1.8, 1.0, &book, None);
            let c = start_capture(cap_role);
            phase("E1 capture on", 2.5, 1.5, &book, None);
            c.stop();
            r.stop();
        }
        "f" => {
            let book_c: Book = Arc::new(Mutex::new(Vec::new()));
            let mut lbc = spawn_measurer("comms", book_c.clone());
            let r = start_render(eCommunications, F1, Opt::None, "parent-F");
            phase("F0 render on comms device, no capture", 1.8, 1.0, &book, Some(&book_c));
            let c = start_capture(cap_role);
            phase("F1 capture on", 2.5, 1.5, &book, Some(&book_c));
            c.stop();
            r.stop();
            let _ = lbc.kill();
            let _ = lbc.wait();
        }
        "g" | "g2" | "g3" => {
            // Extra: an in-process loopback capture client instead of the microphone.
            let opt = match scenario.as_str() { "g2" => Opt::Stream, "g3" => Opt::Manager, _ => Opt::None };
            let r = start_render(eConsole, F1, opt, "parent-G");
            phase("G0 render only", 1.8, 1.0, &book, None);
            let l = start_loopback(eConsole, Box::new(|_, _| {}));
            phase("G1 in-process loopback capture on", 2.5, 1.5, &book, None);
            l.stop();
            phase("G2 in-process loopback stopped", 2.5, 1.5, &book, None);
            r.stop();
        }
        "h" | "h2" => {
            // Extra: in-process loopback capture started BEFORE the render stream (the accidental first design).
            let l = start_loopback(eConsole, Box::new(|_, _| {}));
            let r = start_render(eConsole, F1, if scenario == "h2" { Opt::Stream } else { Opt::None }, "parent-H");
            phase("H0 loopback first, then render", 2.5, 1.5, &book, None);
            r.stop();
            l.stop();
        }
        "p" | "p2" => {
            // Positive control: parent render stream categorised as Communications (p2: also opt out via stream ctl).
            let r = start_render(eConsole, F1, Opt::CommCategory, "parent-P");
            phase("P0 parent stream category=Communications", 2.5, 1.5, &book, None);
            r.stop();
        }
        other => println!("unknown scenario {other}"),
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = lb.kill();
    let _ = lb.wait();
}
