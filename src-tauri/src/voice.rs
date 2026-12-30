//! Voz para texto. O microfone é lido só enquanto a pessoa fala com o Claude, o áudio fica
//! na memória e a transcrição é feita pelo Whisper instalado neste computador.
use crate::{agent, ask, island, system};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    mem::size_of,
    net::{TcpListener, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, AtomicU8, Ordering}, mpsc::sync_channel, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::Win32::{
    Foundation::HANDLE,
    Media::Audio::{
        waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
        CALLBACK_NULL, HWAVEIN, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
    },
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
};

const RATE: u32 = 16_000;
/// Amostras por bloco: 50 ms.
const BLOCK: usize = 800;
/// Falas até aqui, 12 s, cabem com folga em meia janela do Whisper.
const SHORT: usize = RATE as usize * 12;
const NO_WINDOW: u32 = 0x0800_0000;
/// A tela reconhece esta frase e oferece ligar.
const MUTED: &str = "O microfone está mudo no Windows. Toque nele de novo para ligar.";
const LISTEN: u8 = 0;
const FINISH: u8 = 1;
const CANCEL: u8 = 2;
/// O Whisper continua carregado por um tempo, para a próxima fala ser rápida.
const REST: Duration = Duration::from_secs(180);

/// Escrito à mão pela pessoa em voice.json; nenhuma tela do app muda qual programa roda.
#[derive(Clone, Deserialize)]
struct Setup {
    server: PathBuf,
    model: PathBuf,
    /// Um modelo menor só para ouvir o nome, se a pessoa quiser.
    #[serde(default)]
    name_model: Option<PathBuf>,
    #[serde(default = "portuguese")]
    language: String,
}

fn portuguese() -> String { "pt".into() }

struct Server { child: Child, port: u16, used: Instant }

#[derive(Default)]
pub struct Voice {
    listening: Mutex<Option<Arc<AtomicU8>>>,
    server: Mutex<Option<Server>>,
    /// O que ouve o nome enquanto a pessoa quer silêncio.
    scout: Mutex<Option<Server>>,
}

fn setup(app: &AppHandle) -> Option<Setup> {
    let path = app.path().app_config_dir().ok()?.join("voice.json");
    let s: Setup = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    let known = s.language.len() <= 4 && s.language.chars().all(|c| c.is_ascii_lowercase());
    (known && s.server.is_file() && s.model.is_file()).then_some(s)
}

#[tauri::command]
pub async fn voice_ready(app: AppHandle) -> bool {
    setup(&app).is_some()
}

/// Encerra o processo junto com o app, mesmo que ele feche de repente.
fn tie(child: &Child) {
    static JOB: Mutex<Option<usize>> = Mutex::new(None);
    unsafe {
        let mut job = JOB.lock().unwrap();
        if job.is_none() {
            let Ok(new) = CreateJobObjectW(None, None) else { return };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(new, JobObjectExtendedLimitInformation, &info as *const _ as _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
            *job = Some(new.0 as usize);
        }
        let _ = AssignProcessToJobObject(HANDLE(job.unwrap() as _), HANDLE(child.as_raw_handle()));
    }
}

/// Liga o Whisper assim que a pessoa começa a falar, para ele carregar enquanto isso.
fn wake(slot: &Mutex<Option<Server>>, s: &Setup, model: &Path) -> Result<u16, String> {
    let mut server = slot.lock().unwrap();
    if let Some(on) = server.as_mut() {
        if matches!(on.child.try_wait(), Ok(None)) {
            on.used = Instant::now();
            return Ok(on.port);
        }
    }
    let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let child = Command::new(&s.server)
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-l", &s.language, "-m"])
        .arg(model)
        .current_dir(s.server.parent().unwrap())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| format!("O Whisper não abriu: {e}"))?;
    tie(&child);
    *server = Some(Server { child, port, used: Instant::now() });
    Ok(port)
}

/// Libera a memória da placa de vídeo depois de um tempo sem uso.
pub fn rest(app: &AppHandle) {
    let voice = app.state::<Voice>();
    if voice.listening.lock().unwrap().is_some() { return }
    let mut server = voice.server.lock().unwrap();
    if server.as_ref().is_some_and(|s| s.used.elapsed() > REST) { stop(&mut server) }
}

fn stop(server: &mut Option<Server>) {
    if let Some(mut old) = server.take() {
        let _ = old.child.kill();
        let _ = old.child.wait();
    }
}

fn loudness(block: &[i16]) -> f32 {
    (block.iter().map(|&s| (s as f32 / 32768.0).powi(2)).sum::<f32>() / block.len().max(1) as f32).sqrt()
}

/// Decide quando a fala começou e quando terminou, a partir do volume de cada bloco.
#[derive(Default)]
struct Ear { floor: f32, blocks: u32, loud: u32, quiet: u32 }

#[derive(Debug, PartialEq)]
enum Heard { More, Done, Nothing }

impl Ear {
    fn hear(&mut self, level: f32) -> Heard {
        self.blocks += 1;
        // O ruído do ambiente é o nível mais baixo visto há pouco; sobe devagar se ele mudar.
        self.floor = if self.blocks == 1 { level } else if level < self.floor { level } else { self.floor * 1.01 + 0.00001 };
        if level > (self.floor * 3.0).clamp(0.008, 0.06) { self.loud += 1; self.quiet = 0 } else { self.quiet += 1 }
        let spoke = self.loud >= 4;
        if spoke && self.quiet >= 28 || self.blocks >= 1200 { if spoke { Heard::Done } else { Heard::Nothing } }
        else if !spoke && self.blocks >= 160 { Heard::Nothing }
        else { Heard::More }
    }
}

/// Lê o microfone em blocos de 50 ms até `each` devolver falso. Entre um bloco e outro, ele recebe um vazio.
fn microphone(mut each: impl FnMut(&[i16]) -> bool) -> Result<(), String> {
    let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let size = size_of::<WAVEHDR>() as u32;
    let mut buffers = vec![vec![0i16; BLOCK]; 8];
    let mut heads: Vec<WAVEHDR> = buffers.iter_mut().map(|b| WAVEHDR { lpData: windows::core::PSTR(b.as_mut_ptr() as _), dwBufferLength: (BLOCK * 2) as u32, ..Default::default() }).collect();
    let mut device = HWAVEIN::default();
    unsafe {
        if waveInOpen(Some(&mut device), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) != 0 {
            return Err("Não consegui usar o microfone. Confira se ele está ligado e permitido no Windows.".into());
        }
        for head in &mut heads {
            waveInPrepareHeader(device, head, size);
            waveInAddBuffer(device, head, size);
        }
        waveInStart(device);
        let (mut next, mut last, mut result) = (0, Instant::now(), Ok(()));
        while each(&[]) {
            let flags = std::ptr::read_volatile(std::ptr::addr_of!(heads[next].dwFlags));
            if flags & WHDR_DONE == 0 {
                if last.elapsed() > Duration::from_secs(3) { result = Err("O microfone parou de responder.".into()); break }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            last = Instant::now();
            if !each(std::slice::from_raw_parts(heads[next].lpData.0 as *const i16, heads[next].dwBytesRecorded as usize / 2)) { break }
            waveInAddBuffer(device, &mut heads[next], size);
            next = (next + 1) % heads.len();
        }
        waveInReset(device);
        for head in &mut heads { waveInUnprepareHeader(device, head, size); }
        waveInClose(device);
        result
    }
}

fn record(order: &AtomicU8, mut level: impl FnMut(f32)) -> Result<Option<Vec<i16>>, String> {
    let (mut sound, mut ear, mut result) = (Vec::new(), Ear::default(), Ok(None));
    microphone(|block| {
        match order.load(Ordering::Relaxed) {
            CANCEL => return false,
            FINISH => { result = if ear.loud >= 2 { Ok(Some(std::mem::take(&mut sound))) } else { Err("Não ouvi nada.".into()) }; return false }
            _ => {}
        }
        if block.is_empty() { return true }
        sound.extend_from_slice(block);
        let now = loudness(block);
        level(now);
        match ear.hear(now) {
            Heard::Done => result = Ok(Some(std::mem::take(&mut sound))),
            Heard::Nothing => result = Err("Não ouvi nada.".into()),
            Heard::More => return true,
        }
        false
    })?;
    result
}

/// Separa pedaços curtos de fala, para procurar o nome neles. Sem fala, nada chega ao Whisper.
#[derive(Default)]
struct Scout { floor: f32, clip: Vec<i16>, loud: u32, quiet: u32 }

impl Scout {
    /// O que vem antes da fala, para não perder a primeira letra.
    const BEFORE: usize = BLOCK * 6;
    const LONGEST: usize = BLOCK * 50;
    /// Num som contínuo, como música, o fim de um pedaço volta no próximo: o nome pode cair na divisa.
    const AGAIN: usize = BLOCK * 20;

    fn hear(&mut self, block: &[i16]) -> Option<Vec<i16>> {
        let level = loudness(block);
        self.floor = if self.floor == 0.0 || level < self.floor { level } else { self.floor * 1.01 + 0.00001 };
        self.clip.extend_from_slice(block);
        if level > (self.floor * 2.0).clamp(0.006, 0.06) { self.loud += 1; self.quiet = 0 } else { self.quiet += 1 }
        if self.loud > 0 && self.quiet < 8 && self.clip.len() < Self::LONGEST { return None }
        let keep = if self.quiet < 8 && self.loud > 0 { Self::AGAIN } else { Self::BEFORE };
        let found = (self.loud >= 3).then(|| self.clip.clone());
        if self.quiet >= 8 || found.is_some() { self.loud = 0 }
        let extra = self.clip.len().saturating_sub(keep);
        self.clip.drain(..extra);
        found
    }
}

/// O Whisper que ouve o nome já pode ouvir? Se ainda não estiver aberto, abre.
pub fn scouting(app: &AppHandle) -> bool {
    let Some(s) = setup(app) else { return false };
    let model = s.name_model.as_ref().filter(|m| m.is_file()).unwrap_or(&s.model);
    wake(&app.state::<Voice>().scout, &s, model).is_ok_and(|port| TcpStream::connect(("127.0.0.1", port)).is_ok())
}

/// Libera a memória do Whisper que ouve o nome.
pub fn dismiss(app: &AppHandle) { stop(&mut app.state::<Voice>().scout.lock().unwrap()) }

/// Ouve, só neste computador, até `named` reconhecer uma fala ou `keep` devolver falso. Diz se foi chamado.
pub fn called(app: &AppHandle, hint: &str, keep: impl Fn() -> bool, named: impl Fn(&str) -> bool + Send + Sync) -> bool {
    let found = AtomicBool::new(false);
    let Some(port) = app.state::<Voice>().scout.lock().unwrap().as_ref().map(|s| s.port) else { return false };
    while keep() && !found.load(Ordering::Relaxed) {
        let (send, clips) = sync_channel::<Vec<i16>>(2);
        let done = thread::scope(|scope| {
            scope.spawn(|| for clip in clips {
                if transcribe(port, &clip, hint).is_ok_and(|t| named(&t)) { found.store(true, Ordering::Relaxed) }
            });
            let mut scout = Scout::default();
            let done = microphone(|block| {
                if !block.is_empty() { if let Some(clip) = scout.hear(block) { let _ = send.try_send(clip); } }
                keep() && !found.load(Ordering::Relaxed)
            });
            drop(send);
            done
        });
        // Um microfone trocado ou desligado: tenta de novo com o que houver.
        if done.is_err() { thread::sleep(Duration::from_secs(2)) }
    }
    found.load(Ordering::Relaxed)
}

fn wav(sound: &[i16]) -> Vec<u8> {
    let bytes = (sound.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF"); out.extend((36 + bytes).to_le_bytes()); out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); out.extend(1u16.to_le_bytes()); out.extend(1u16.to_le_bytes());
    out.extend(RATE.to_le_bytes()); out.extend((RATE * 2).to_le_bytes()); out.extend(2u16.to_le_bytes()); out.extend(16u16.to_le_bytes());
    out.extend(b"data"); out.extend(bytes.to_le_bytes());
    out.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// O Whisper marca ruídos entre colchetes ou parênteses; isso não é fala.
fn clean(text: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0);
    for c in text.chars() {
        match c { '[' | '(' => depth += 1, ']' | ')' => depth = (depth - 1).max(0), _ if depth == 0 => out.push(c), _ => {} }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn transcribe(port: u16, sound: &[i16], words: &str) -> Result<String, String> {
    let started = Instant::now();
    // A porta só abre quando o modelo termina de carregar.
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        if started.elapsed() > Duration::from_secs(30) { return Err("O Whisper demorou demais para abrir.".into()) }
        thread::sleep(Duration::from_millis(80));
    }
    const EDGE: &str = "mywindows-7f3a9c";
    let mut body = Vec::new();
    let mut fields = vec![("response_format", "json"), ("temperature", "0"), ("prompt", words)];
    // O Whisper sempre analisa 30 s. Numa fala curta, metade basta e leva metade do tempo.
    if sound.len() < SHORT { fields.push(("audio_ctx", "768")) }
    for (name, value) in fields {
        body.extend(format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
    }
    body.extend(format!("--{EDGE}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fala.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
    body.extend(wav(sound));
    body.extend(format!("\r\n--{EDGE}--\r\n").bytes());
    let reply = ureq::post(&format!("http://127.0.0.1:{port}/inference"))
        .timeout(Duration::from_secs(60))
        .set("Content-Type", &format!("multipart/form-data; boundary={EDGE}"))
        .send_bytes(&body)
        .map_err(|_| "O Whisper não conseguiu transcrever.".to_string())?;
    let mut text = String::new();
    reply.into_reader().take(200_000).read_to_string(&mut text).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "O Whisper respondeu algo inesperado.".to_string())?;
    let text = clean(v["text"].as_str().unwrap_or_default());
    if text.is_empty() { Err("Não entendi. Tente de novo.".into()) } else { Ok(text) }
}

/// Ouve até a pessoa parar de falar e devolve o texto para a janela que pediu.
#[tauri::command]
pub async fn voice_start(window: WebviewWindow, unmute: bool) -> Result<(), String> {
    let label = ask::check(&window)?;
    let app = window.app_handle().clone();
    let s = setup(&app).ok_or("A voz ainda não foi configurada neste computador.")?;
    // Quem deixou mudo pode ter feito de propósito: só religa quando a pessoa pede de novo.
    if system::muted() && !(unmute && system::unmute(&app)) { return Err(MUTED.into()) }
    let order = Arc::new(AtomicU8::new(LISTEN));
    {
        let voice = app.state::<Voice>();
        let mut listening = voice.listening.lock().unwrap();
        if listening.is_some() { return Err("O microfone já está em uso.".into()) }
        *listening = Some(order.clone());
    }
    thread::spawn(move || {
        let tell = |v: Value| { let _ = app.emit_to(&label, "voice", v); };
        let server = { let (app, s) = (app.clone(), s.clone()); thread::spawn(move || wake(&app.state::<Voice>().server, &s, &s.model)) };
        island::mood(&app, &label, "listening");
        let result = record(&order, |level| {
            let v = json!({ "level": (level * 9.0).sqrt().min(1.0) });
            if label == island::AGENT { island::faces(&app, "voice", v.clone()); }
            tell(v);
        }).and_then(|sound| {
            let port = server.join().map_err(|_| "O Whisper não abriu.".to_string())??;
            let Some(sound) = sound else { return Ok(None) };
            tell(json!({ "wait": true }));
            island::mood(&app, &label, "thinking");
            let text = transcribe(port, &sound, &if label == island::AGENT { agent::words(&app) } else { "Conversa com o Claude.".into() })?;
            Ok((order.load(Ordering::Relaxed) != CANCEL).then_some(text))
        });
        let voice = app.state::<Voice>();
        *voice.listening.lock().unwrap() = None;
        if let Some(s) = voice.server.lock().unwrap().as_mut() { s.used = Instant::now() }
        island::mood(&app, &label, "idle");
        tell(match result { Ok(text) => json!({ "text": text }), Err(e) => json!({ "error": e }) });
    });
    Ok(())
}

/// Termina de ouvir. Com `cancel`, joga fora o que foi dito.
#[tauri::command]
pub async fn voice_stop(window: WebviewWindow, cancel: bool) -> Result<(), String> {
    ask::check(&window)?;
    if let Some(order) = &*window.state::<Voice>().listening.lock().unwrap() {
        order.store(if cancel { CANCEL } else { FINISH }, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(levels: impl IntoIterator<Item = f32>) -> (u32, Heard) {
        let mut ear = Ear::default();
        for level in levels {
            let heard = ear.hear(level);
            if heard != Heard::More { return (ear.blocks, heard) }
        }
        (ear.blocks, Heard::More)
    }

    #[test]
    fn stops_after_speech_and_gives_up_on_silence() {
        let speech = |n| std::iter::repeat_n(0.1, n);
        let hush = |n| std::iter::repeat_n(0.002, n);
        assert_eq!(run(hush(20).chain(speech(30)).chain(hush(60))), (78, Heard::Done));
        // Uma pausa curta no meio da frase não encerra.
        assert_eq!(run(hush(10).chain(speech(20)).chain(hush(15)).chain(speech(20)).chain(hush(10))).1, Heard::More);
        assert_eq!(run(hush(400)), (160, Heard::Nothing));
        assert_eq!(run(std::iter::repeat_n(0.02, 400)).1, Heard::Nothing, "ruído constante não é fala");
    }

    #[test]
    fn scouts_short_speech_and_music() {
        let block = |level: f32| vec![(level * 32768.0) as i16; BLOCK];
        let run = |levels: Vec<f32>| { let mut s = Scout::default(); levels.into_iter().filter_map(|l| s.hear(&block(l))).map(|c| c.len() / BLOCK).collect::<Vec<_>>() };
        let part = |level: f32, n: usize| vec![level; n];
        assert_eq!(run([part(0.002, 40), part(0.1, 10), part(0.002, 40)].concat()), [24], "a fala com um pouco antes e depois");
        assert!(run(part(0.002, 400)).is_empty(), "silêncio não chega ao Whisper");
        assert!(run([part(0.002, 40), part(0.1, 1), part(0.002, 40)].concat()).is_empty(), "um estalo não é fala");
        assert_eq!(run([part(0.002, 40), part(0.1, 80)].concat()), [50, 50], "som contínuo vai em pedaços");
    }

    #[test]
    fn cleans_and_packs() {
        assert_eq!(clean(" [Música]  Oi (risos) Claude,\n tudo bem? "), "Oi Claude, tudo bem?");
        assert_eq!(clean("[BLANK_AUDIO]"), "");
        let w = wav(&[1, -1]);
        assert_eq!((w.len(), &w[..4], &w[44..]), (48, &b"RIFF"[..], &[1, 0, 255, 255][..]));
    }

    /// O mesmo caminho do silêncio, com um áudio no lugar do microfone. Usa as variáveis do teste abaixo.
    #[test]
    #[ignore]
    fn real_names() {
        let var = |n: &str| std::env::var(n).unwrap();
        let s = Setup { server: var("MYWINDOWS_WHISPER").into(), model: var("MYWINDOWS_MODEL").into(), name_model: None, language: "pt".into() };
        let slot = Mutex::new(None);
        let port = wake(&slot, &s, &s.model).unwrap();
        let raw = fs::read(var("MYWINDOWS_WAV")).unwrap();
        let at = raw.windows(4).position(|w| w == b"data").unwrap() + 8;
        let sound: Vec<i16> = raw[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let mut scout = Scout::default();
        for (n, block) in sound.chunks_exact(BLOCK).enumerate() {
            let Some(clip) = scout.hear(block) else { continue };
            let t = Instant::now();
            let text = transcribe(port, &clip, crate::call::HINT).unwrap_or_default();
            println!("{:5.1}s {:3.1}s {} {text:?} {:?}", n as f32 / 20.0, clip.len() as f32 / RATE as f32, if crate::call::summons(&text) { "CHAMOU" } else { "      " }, t.elapsed());
        }
        stop(&mut slot.lock().unwrap());
    }

    /// Precisa do Whisper e de um áudio: MYWINDOWS_WHISPER, MYWINDOWS_MODEL e MYWINDOWS_WAV.
    #[test]
    #[ignore]
    fn real_whisper() {
        let var = |n: &str| std::env::var(n).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut child = Command::new(var("MYWINDOWS_WHISPER")).args(["--host", "127.0.0.1", "--port", &port.to_string(), "-l", "pt", "-m", &var("MYWINDOWS_MODEL")])
            .stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn().unwrap();
        tie(&child);
        let raw = fs::read(var("MYWINDOWS_WAV")).unwrap();
        let at = raw.windows(4).position(|w| w == b"data").unwrap() + 8;
        let sound: Vec<i16> = raw[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let t = Instant::now();
        let first = transcribe(port, &sound, "Conversa com o Claude.");
        let cold = t.elapsed();
        let t = Instant::now();
        let second = transcribe(port, &sound, "Conversa com o Claude.");
        println!("{first:?} em {cold:?}; {second:?} em {:?}", t.elapsed());
        let _ = child.kill();
        assert!(second.unwrap().contains("Claude"));
    }
}
