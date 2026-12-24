use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use enigo::{Direction::Click, Enigo, Key, Keyboard, Settings};
use std::{io::{Read, Write}, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, thread, time::Duration};

pub fn log(msg: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("pillbox.log") {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%F %T"));
    }
}

/// Píše řádky do chatu FiveM: T, text, Enter. "wait 5" = pauza v sekundách.
pub fn run_macro(lines: String, stop: Arc<AtomicBool>, busy: Arc<AtomicBool>) {
    if busy.swap(true, Ordering::SeqCst) { return; }
    stop.store(false, Ordering::SeqCst);
    thread::spawn(move || {
        let r = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut e = Enigo::new(&Settings::default())?;
            for l in lines.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if stop.load(Ordering::SeqCst) { break; }
                if let Some(s) = l.strip_prefix("wait ").and_then(|s| s.parse::<u64>().ok()) {
                    thread::sleep(Duration::from_secs(s.min(60)));
                    continue;
                }
                e.key(Key::Unicode('t'), Click)?;
                thread::sleep(Duration::from_millis(250));
                e.text(l)?;
                thread::sleep(Duration::from_millis(150));
                e.key(Key::Return, Click)?;
                thread::sleep(Duration::from_millis(2500));
            }
            Ok(())
        })();
        if let Err(err) = r { log(&format!("makro: {err}")); }
        busy.store(false, Ordering::SeqCst);
    });
}

/// loopback = zvuk z počítače (FiveM), jinak mikrofon. Přepis běží lokálně.
pub fn listen(loopback: bool, out: Arc<Mutex<Option<Result<String, String>>>>) {
    thread::spawn(move || {
        let r = transcribe(loopback).map_err(|e| e.to_string());
        if let Err(e) = &r { log(&format!("hlas: {e}")); }
        *out.lock().unwrap() = Some(r);
    });
}

fn transcribe(loopback: bool) -> Result<String, Box<dyn std::error::Error>> {
    let host = cpal::default_host();
    let dev = if loopback { host.default_output_device() } else { host.default_input_device() }
        .ok_or("žádné zvukové zařízení")?;
    let cfg = if loopback { dev.default_output_config()? } else { dev.default_input_config()? };
    let (rate, ch) = (cfg.sample_rate().0 as f32, cfg.channels() as usize);
    let buf = Arc::new(Mutex::new(Vec::<f32>::new()));
    let b = buf.clone();
    let stream = dev.build_input_stream(&cfg.into(), move |d: &[f32], _: &_| {
        b.lock().unwrap().extend(d.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32));
    }, |e| log(&e.to_string()), None)?;
    stream.play()?;
    thread::sleep(Duration::from_secs(7));
    drop(stream);
    let src = buf.lock().unwrap();
    if src.is_empty() { return Err("nic se nenahrálo".into()); }
    let n = (src.len() as f32 * 16000.0 / rate) as usize;
    let audio: Vec<f32> = (0..n).map(|i| src[((i as f32 * rate / 16000.0) as usize).min(src.len() - 1)]).collect();

    use whisper_rs::*;
    let ctx = WhisperContext::new_with_params("ggml-base.bin", WhisperContextParameters::default())?;
    let mut st = ctx.create_state()?;
    let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    p.set_language(Some("cs"));
    st.full(p, &audio)?;
    let mut text = String::new();
    for i in 0..st.full_n_segments()? { text += &st.full_get_segment_text(i)?; }
    Ok(text)
}

pub fn update(server: &str) -> Result<String, Box<dyn std::error::Error>> {
    let v = ureq::get(&format!("{server}/version.txt")).call()?.into_string()?;
    if v.trim() == env!("CARGO_PKG_VERSION") { return Ok("Máš aktuální verzi.".into()); }
    let mut bytes = Vec::new();
    ureq::get(&format!("{server}/pillbox.exe")).call()?.into_reader().read_to_end(&mut bytes)?;
    std::fs::write("pillbox.new", bytes)?;
    self_replace::self_replace("pillbox.new")?;
    std::fs::remove_file("pillbox.new")?;
    Ok(format!("Aktualizováno na {}. Restartuj aplikaci.", v.trim()))
}
