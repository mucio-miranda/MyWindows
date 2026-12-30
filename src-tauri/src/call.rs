//! Modo voz: a chamada de voz do próprio app do Claude, aberta numa sessão que é o Sherex.
//! Voz, transcrição e microfone são todos do app; daqui só saem os cliques em "Falar com o Claude" e "Encerrar chamada".
//! Durante a chamada a janela do app fica transparente. Escondida de verdade, ela congela e o botão de encerrar não aparece.
use crate::{agent, apps, ask, dock, island, system, voice};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::{Duration, Instant, SystemTime}, fs};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::{
    core::{w, Result, BOOL},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, WPARAM},
        System::{Threading::{AttachThreadInput, GetCurrentThreadId}, Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED}, Variant::VARIANT},
        UI::Accessibility::{AutomationElementMode_None, CUIAutomation, UIA_GroupControlTypeId, UIA_NamePropertyId, UIA_TextControlTypeId, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationValuePattern, TreeScope_Descendants, TreeScope_Subtree, UIA_ButtonControlTypeId, UIA_EditControlTypeId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_InvokePatternId, UIA_ValuePatternId, UIA_CONTROLTYPE_ID},
        UI::WindowsAndMessaging::*,
    },
};

/// Pasta da sessão, com as instruções e as ferramentas dele.
const ROOM: &str = "sherex-voz";
const APP: &str = "Claude_pzs8sxrjxfjjc!Claude";
const TALK: [&str; 2] = ["falar com o claude", "talk to claude"];
const SEND: [&str; 2] = ["enviar", "send"];
const END: [&str; 2] = ["encerrar chamada", "end call"];
const DEAFEN: [&str; 2] = ["desativar microfone", "mute microphone"];
const HEAR: [&str; 2] = ["ativar microfone", "unmute microphone"];
/// Uma conversa mais velha que isto começa de novo.
const FRESH: Duration = Duration::from_secs(12 * 3600);
const STYLE: &str = "Você está numa chamada de voz: uma voz lê em voz alta o que você escreve. Som, volume e música: nenhuma palavra, nem antes nem depois. Outra ação feita: até seis palavras. Pergunta: uma frase curta, duas só se for preciso, \
sem listas, links, código ou formatação. Termine na informação, sem frase de fechamento nem oferta de ajuda. Aqui você não edita arquivos nem roda comandos.";
/// A voz só conhece o Sherex pelo que já está escrito na sessão. Sem esta apresentação, ela responde sozinha que não consegue.
const HELLO: &str = "Responda somente com este texto, sem mudar nada: Oi! Aqui é o Sherex, o agente deste computador, pronto para a chamada. \
Todo pedido sobre o computador é comigo: volume, tocar no Spotify as músicas curtidas da pessoa e qualquer banda, música, álbum ou playlist, abrir apps, sites no navegador, projetos e sessões do Claude Code, entregar pesquisas e trabalhos para uma sessão e guardar lembranças. \
A voz só precisa me passar o pedido como foi dito. Se o nome de uma banda ou projeto parecer estranho, me passe mesmo assim, que eu descubro. Xerox, Xerex, Sherek ou Paulo na transcrição sou eu. \
A conversa é sempre em português do Brasil. Letra de música, em qualquer língua, e conversa ao fundo não são pedidos: a voz não responde nem comenta. \
Nesta chamada a conversa é direta: nada de anunciar o que vai fazer ou narrar a espera. Só o resultado, em poucas palavras. \
Toda fala acaba na informação. São proibidas as frases de fechamento e de oferta, como \"se precisar de qualquer coisa, é só falar\", \"estou por aqui\", \"quer que eu faça mais alguma coisa?\" e \"posso ajudar em algo mais?\". \
Quando a pessoa só me chama pelo nome, a resposta inteira é \"Oi.\". Quando ela agradece ou comenta algo sem pedir nada, a voz não responde. \
Em volume, pausa, troca de faixa e tocar música, a voz só me passa o pedido e fica em silêncio total, antes e depois, sem \"pode deixar\" nem \"pronto\", para não falar por cima da música. O volume da voz também é comigo. A voz nunca comenta estas combinações.";

/// Ajuda o Whisper a escrever os nomes que o chamam.
pub const HINT: &str = "Sherex, Cláudio, Claude.";

static BUSY: AtomicBool = AtomicBool::new(false);
/// No silêncio, a chamada é desligada de verdade e o nome é ouvido só neste computador.
static RESTING: AtomicBool = AtomicBool::new(false);
/// Vazio, `dialing`, `on` ou `quiet`, quando a pessoa pediu silêncio.
static STATE: Mutex<&str> = Mutex::new("");

pub fn state() -> &'static str { *STATE.lock().unwrap() }
fn live() -> bool { ["on", "quiet"].contains(&state()) }

fn mark(app: &AppHandle, now: &'static str) {
    if std::mem::replace(&mut *STATE.lock().unwrap(), now) != now { island::faces(app, "call", json!(now)); tell(app) }
}

/// Um pedido de permissão do app, como está na tela.
#[derive(Clone, Debug, PartialEq)]
struct Card { text: Vec<String>, options: Vec<String> }

/// O que a conversa ao lado do mascote mostra durante a chamada.
struct Shown { lines: Vec<(u32, bool, String)>, card: Option<(u32, Card)>, count: u32 }
static SHOWN: Mutex<Shown> = Mutex::new(Shown { lines: Vec::new(), card: None, count: 0 });
/// A pessoa pediu para ver a janela do app durante a chamada.
static BARE: AtomicBool = AtomicBool::new(false);

/// Com som tocando, o microfone da chamada fica desligado, e só o nome, ouvido neste computador, o liga.
static DEAF: AtomicBool = AtomicBool::new(false);
/// A pessoa pediu para ele ouvir o que está tocando.
static LISTEN: AtomicBool = AtomicBool::new(false);
/// A última fala da pessoa e a última pergunta dele, que dispensa o nome para ser respondida.
static HEARD: Mutex<Option<Instant>> = Mutex::new(None);
static ASKED: AtomicBool = AtomicBool::new(false);

/// "Escuta o vídeo" e "para de escutar o vídeo". O resto não muda nada.
fn listens(text: &str) -> Option<bool> {
    let w = words(text);
    let all = format!(" {} ", w[w.len().saturating_sub(12)..].join(" "));
    let has = |list: &[&str]| list.iter().any(|p| all.contains(p));
    if !has(&[" escuta ", " escutar ", " escute ", " ouve ", " ouvir ", " ouca ", " assiste ", " assistir ", " presta atencao "]) || !has(&[" video ", " musica ", " som ", " letra "]) { return None }
    Some(!has(&[" para de ", " pare de ", " parar de ", " nao ", " sem "]))
}

/// Aperta o botão de microfone do app. Falso se ele já estava no outro estado.
fn mic(on: bool) -> bool {
    let done = active().is_some_and(|(h, _)| named(&buttons(h), if on { &HEAR } else { &DEAFEN }).is_some_and(press));
    if done || on { DEAF.store(!on, Ordering::Relaxed) }
    done
}

/// Enquanto algo toca, a chamada não ouve: senão, o vídeo ou a música viram pedidos.
fn guard(app: AppHandle) {
    static ONE: AtomicBool = AtomicBool::new(false);
    if ONE.swap(true, Ordering::Relaxed) { return }
    thread::spawn(move || {
        let (mut open, mut low) = (Instant::now() + Duration::from_secs(8), None::<system::Duck>);
        let mut since = Instant::now();
        LISTEN.store(false, Ordering::Relaxed);
        // O app pode ter guardado o microfone desligado de uma chamada que caiu.
        if DEAF.load(Ordering::Relaxed) { mic(true); }
        while live() {
            thread::sleep(Duration::from_millis(300));
            if state() != "on" || BUSY.load(Ordering::Relaxed) { continue }
            if system::players().is_empty() { LISTEN.store(false, Ordering::Relaxed); low = None; continue }
            if LISTEN.load(Ordering::Relaxed) { low = None; continue }
            // Quem foi chamado espera o pedido, e o pedido acaba numa pausa.
            let heard = HEARD.lock().unwrap().filter(|h| *h > since);
            if heard.map_or(Instant::now() < open, |h| h.elapsed() < Duration::from_millis(2500) && since.elapsed() < Duration::from_secs(25)) { continue }
            low = None;
            // Sem o ouvinte do nome não haveria como chamar de volta: melhor ouvir tudo.
            if !voice::scouting(&app) || !mic(false) { continue }
            ASKED.store(false, Ordering::Relaxed);
            island::faces(&app, "call", json!("quiet"));
            tell(&app);
            let (looked, on) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(true));
            let named = voice::called(&app, HINT, || {
                if looked.get().elapsed() > Duration::from_secs(1) { on.set(!system::players().is_empty()); looked.set(Instant::now()) }
                on.get() && state() == "on" && !ASKED.load(Ordering::Relaxed)
            }, summons);
            if named || ASKED.load(Ordering::Relaxed) { low = Some(system::duck()) }
            if live() && !mic(true) { thread::sleep(Duration::from_millis(400)); mic(true); }
            since = Instant::now();
            open = since + Duration::from_secs(8);
            if live() { island::faces(&app, "call", json!(state())) }
            tell(&app);
        }
        drop(low);
        voice::dismiss(&app);
        ONE.store(false, Ordering::Relaxed);
    });
}

fn shot() -> Value {
    let s = SHOWN.lock().unwrap();
    json!({ "state": state(), "deaf": DEAF.load(Ordering::Relaxed), "lines": s.lines.iter().map(|(_, mine, text)| json!({ "mine": mine, "text": text })).collect::<Vec<_>>(),
        "card": s.card.as_ref().map(|(id, c)| json!({ "id": id, "text": c.text, "options": c.options })) })
}

fn tell(app: &AppHandle) { let _ = app.emit_to(island::AGENT, "live", shot()); }

/// Uma fala nova, ou a mesma, que cresceu.
fn note(app: &AppHandle, number: u32, mine: bool, text: &str) {
    {
        let mut s = SHOWN.lock().unwrap();
        match s.lines.iter_mut().find(|l| l.0 == number && l.1 == mine) {
            Some(l) if l.2 == text => return,
            Some(l) => l.2 = text.into(),
            None => s.lines.push((number, mine, text.into())),
        }
        let extra = s.lines.len().saturating_sub(60);
        s.lines.drain(..extra);
    }
    tell(app)
}

/// O pedido de permissão na tela, só se der para entender por inteiro: a pergunta, um botão que permite e um que nega.
fn card(all: &[(UIA_CONTROLTYPE_ID, String)]) -> Option<Card> {
    const YES: [&str; 4] = ["permitir", "sempre permitir", "allow", "always allow"];
    const NO: [&str; 6] = ["negar", "recusar", "não permitir", "deny", "don't allow", "don’t allow"];
    let from = all.iter().rposition(|(k, n)| *k == UIA_TextControlTypeId && ["Permitir que o Claude", "Allow Claude"].iter().any(|p| n.trim_start().starts_with(p)))?;
    let is = |n: &str, list: &[&str]| list.iter().any(|p| n.trim().to_lowercase().starts_with(p));
    let choice = |(k, n): &(UIA_CONTROLTYPE_ID, String)| *k == UIA_ButtonControlTypeId && (is(n, &YES) || is(n, &NO));
    let to = from + all[from..].iter().rposition(choice)?;
    let options: Vec<String> = all[from..=to].iter().filter(|e| choice(e)).map(|(_, n)| n.clone()).collect();
    let twice = options.iter().enumerate().any(|(i, o)| options[..i].contains(o));
    if twice || !options.iter().any(|o| is(o, &YES)) || !options.iter().any(|o| is(o, &NO)) { return None }
    // A pergunta vem em pedaços, até o "?".
    let texts: Vec<&str> = all[from..to].iter().filter(|(k, n)| *k == UIA_TextControlTypeId && !options.contains(n)).map(|(_, n)| n.trim()).filter(|n| !n.is_empty()).collect();
    let end = texts.iter().take(8).position(|t| t.ends_with('?')).map_or(1, |n| n + 1);
    let mut text = vec![texts[..end].join(" ").replace(" ?", "?")];
    text.extend(texts[end..].iter().map(|t| t.to_string()));
    Some(Card { text, options })
}

/// Um pedido novo abre a conversa, sem tirar o foco de onde a pessoa está.
fn post(app: &AppHandle, now: Option<Card>) {
    let fresh = {
        let mut s = SHOWN.lock().unwrap();
        if s.card.as_ref().map(|c| &c.1) == now.as_ref() { return }
        s.count += 1;
        let id = s.count;
        s.card = now.map(|c| (id, c));
        s.card.is_some()
    };
    if fresh { island::present(app) }
    tell(app)
}

/// Mostra a janela do app durante a chamada. Falso se não há chamada.
pub fn reveal() -> bool {
    if state() != "on" { return false }
    let Some((h, _)) = active() else { return false };
    BARE.store(true, Ordering::Relaxed);
    veil(h, false);
    focus(h);
    true
}

fn agent_only(window: &WebviewWindow) -> std::result::Result<(), String> { if window.label() == island::AGENT { Ok(()) } else { Err("indisponível nesta janela".into()) } }

#[tauri::command]
pub async fn call_now(window: WebviewWindow) -> std::result::Result<Value, String> { agent_only(&window)?; Ok(shot()) }

#[tauri::command]
pub async fn call_show(window: WebviewWindow) -> std::result::Result<(), String> {
    agent_only(&window)?;
    if reveal() { Ok(()) } else { Err("Não achei a janela da chamada.".into()) }
}

/// A resposta da pessoa a um pedido. Só vale se a tela do app ainda mostrar exatamente o mesmo pedido.
#[tauri::command]
pub async fn call_answer(window: WebviewWindow, id: u32, option: String) -> std::result::Result<(), String> {
    agent_only(&window)?;
    let seen = SHOWN.lock().unwrap().card.clone().filter(|c| c.0 == id && c.1.options.contains(&option)).ok_or("Esse pedido já passou.")?.1;
    let (h, _) = active().ok_or("A chamada já terminou.")?;
    if card(&look(h)).as_ref() != Some(&seen) { return Err("O pedido mudou. Confira de novo antes de responder.".into()) }
    let all: Vec<_> = buttons(h).into_iter().filter(|(n, _)| *n == option.to_lowercase()).collect();
    match all.as_slice() {
        [(_, one)] if press(one) => { post(window.app_handle(), None); Ok(()) }
        _ => { reveal(); Err("Não consegui responder daqui. Abri a janela do Claude.".into()) }
    }
}

/// O campo de mensagem do app.
fn field(h: isize) -> Option<IUIAutomationValuePattern> {
    all_of(h, UIA_EditControlTypeId).into_iter().find(|e| unsafe { e.CurrentName() }.is_ok_and(|n| n == "Prompt")).and_then(|e| unsafe { e.GetCurrentPatternAs(UIA_ValuePatternId) }.ok())
}

/// Manda um texto na mesma conversa da voz.
#[tauri::command]
pub async fn call_say(window: WebviewWindow, text: String) -> std::result::Result<(), String> {
    agent_only(&window)?;
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.len() > 20_000 { return Err("Mensagem vazia ou longa demais.".into()) }
    if state() == "quiet" { return Err("Ele está em silêncio. Chame pelo nome para continuar.".into()) }
    let (h, _) = active().ok_or("A chamada ainda não começou.")?;
    let now = || field(h).and_then(|f| unsafe { f.CurrentValue() }.ok()).map(|v| v.to_string().split_whitespace().collect::<Vec<_>>().join(" "));
    let set = |t: &str| field(h).is_some_and(|f| unsafe { f.SetValue(&windows::core::BSTR::from(t)) }.is_ok());
    if now().ok_or("Não achei o campo de texto do Claude.")? != "" { return Err("Há um rascunho no campo do Claude. Envie ou apague antes.".into()) }
    // O app leva um instante para aceitar o texto.
    let sent = set(&text) && wait(4, || (now()? == text).then_some(())).is_some()
        && wait(3, || named(&buttons(h), &SEND).filter(|b| unsafe { b.CurrentIsEnabled() }.is_ok_and(|on| on.as_bool())).filter(|b| press(b)).map(|_| ())).is_some()
        && wait(4, || (now()? != text).then_some(())).is_some();
    if sent { return Ok(()) }
    if now().is_some_and(|t| t == text) { set(""); }
    Err("O Claude não aceitou a mensagem. Tente de novo.".into())
}

fn all_of(hwnd: isize, kind: UIA_CONTROLTYPE_ID) -> Vec<IUIAutomationElement> {
    let find = || -> Result<_> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            let only = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?;
            let all = ui.ElementFromHandle(HWND(hwnd as _))?.FindAll(TreeScope_Descendants, &only)?;
            Ok((0..all.Length()?).filter_map(|i| all.GetElement(i).ok()).collect())
        }
    };
    find().unwrap_or_default()
}

/// Os botões da janela do Claude, com o nome em minúsculas.
fn buttons(hwnd: isize) -> Vec<(String, IUIAutomationElement)> {
    all_of(hwnd, UIA_ButtonControlTypeId).into_iter().filter_map(|e| Some((unsafe { e.CurrentName() }.ok()?.to_string().to_lowercase(), e))).collect()
}

/// O endereço da página aberta no app, que termina com o id da sessão.
fn page(hwnd: isize) -> Option<String> {
    all_of(hwnd, UIA_DocumentControlTypeId).into_iter().find_map(|e| unsafe {
        let url = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?.CurrentValue().ok()?.to_string();
        url.starts_with("https://").then_some(url)
    })
}

fn named<'a>(all: &'a [(String, IUIAutomationElement)], names: &[&str]) -> Option<&'a IUIAutomationElement> {
    all.iter().find(|(n, _)| names.contains(&n.as_str())).map(|(_, e)| e)
}

fn press(e: &IUIAutomationElement) -> bool {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke()) }.is_ok()
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    if GetWindowTextLengthW(hwnd) > 0 && GetWindow(hwnd, GW_OWNER).map_or(true, |o| o.is_invalid()) { (*(out.0 as *mut Vec<isize>)).push(hwnd.0 as isize) }
    true.into()
}

/// As janelas do app do Claude, inclusive as escondidas e as transparentes.
fn every() -> Vec<isize> {
    let mut all: Vec<isize> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|h| {
        let (mut pid, mut class) = (0, [0u16; 64]);
        let n = unsafe { GetWindowThreadProcessId(HWND(*h as _), Some(&mut pid)); GetClassNameW(HWND(*h as _), &mut class) } as usize;
        String::from_utf16_lossy(&class[..n]).starts_with("Chrome_WidgetWin") && dock::exe(pid).is_some_and(|p| p.to_lowercase().ends_with("\\claude.exe"))
    });
    all
}

fn shown(h: isize) -> bool { unsafe { IsWindowVisible(HWND(h as _)) }.as_bool() }

fn windows() -> Vec<isize> { every().into_iter().filter(|h| shown(*h)).collect() }

/// Fora da barra, sem receber cliques e transparente.
const VEIL: u32 = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0;

fn veiled(h: isize) -> bool { unsafe { GetWindowLongPtrW(HWND(h as _), GWL_EXSTYLE) as u32 & VEIL == VEIL } }

fn veil(h: isize, on: bool) {
    if veiled(h) == on { return }
    unsafe {
        let hwnd = HWND(h as _);
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if on {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style | VEIL) as isize);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        } else {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style & !VEIL) as isize);
        }
        // Coberta por outra janela, a página do app também congela. Transparente, ela pode ficar no topo.
        let _ = SetWindowPos(hwnd, Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Se o MyWindows fechou no meio de uma chamada, a janela do Claude volta a aparecer.
/// E a conversa fica pronta de antemão, se a pessoa já usou o modo voz, para a primeira chamada não demorar.
pub fn start(app: AppHandle) {
    thread::spawn(move || {
        every().into_iter().for_each(|h| veil(h, false));
        let Some(dir) = agent::folder(&app).filter(|d| d.join(ROOM).is_dir()) else { return };
        agent::quiet(&dir, false);
        system::speech(agent::speech(&dir), false);
        thread::sleep(Duration::from_secs(20));
        if let Some(Err(e)) = room(&app).map(|d| session(&d)) { eprintln!("a chamada não ficou pronta: {e}") }
    });
}

/// O app está com um pedido de permissão na tela? Só a pessoa responde.
fn asking(all: &[(UIA_CONTROLTYPE_ID, String)]) -> bool { all.iter().filter(|(k, _)| *k == UIA_ButtonControlTypeId).map(|(_, n)| n.to_lowercase()).any(|n| ["permitir", "sempre permitir", "allow", "always allow"].iter().any(|a| n.starts_with(a))) }

/// Janelas que a pessoa já tinha abertas, e se estavam minimizadas: no fim da chamada elas voltam. As outras se fecham.
static OPEN: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

fn remember() {
    let mut open = OPEN.lock().unwrap();
    for h in windows().into_iter().filter(|h| !veiled(*h)) {
        open.retain(|(o, _)| *o != h);
        open.push((h, unsafe { IsIconic(HWND(h as _)) }.as_bool()));
    }
}

fn leave() {
    let open = std::mem::take(&mut *OPEN.lock().unwrap());
    for h in windows().into_iter().filter(|h| veiled(*h)) {
        match open.iter().find(|(o, _)| *o == h) {
            // Quem fecha é o app, que vai para a bandeja: escondida ou reaberta por fora, a página dele fica em branco.
            None => {
                let _ = unsafe { PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                wait(5, || (!shown(h)).then_some(()));
            }
            Some((_, true)) => { let _ = unsafe { ShowWindow(HWND(h as _), SW_SHOWMINNOACTIVE) }; }
            _ => {}
        }
        veil(h, false);
    }
}

/// A janela com uma chamada em andamento.
fn active() -> Option<(isize, IUIAutomationElement)> {
    windows().into_iter().find_map(|h| named(&buttons(h), &END).cloned().map(|e| (h, e)))
}

/// Encerra a chamada, se houver uma.
fn hang() -> bool {
    if DEAF.load(Ordering::Relaxed) { mic(true); }
    let Some((_, end)) = active() else { return false };
    press(&end);
    wait(4, || active().is_none().then_some(()));
    true
}

/// A pasta que faz da sessão o Sherex: quem ele é e as ferramentas dele.
fn room(app: &AppHandle) -> Option<PathBuf> {
    let dir = agent::folder(app)?.join(ROOM);
    fs::create_dir_all(&dir).ok()?;
    let [who, tools] = agent::prepare(app, STYLE)?;
    fs::copy(who, dir.join("CLAUDE.md")).ok()?;
    fs::copy(tools, dir.join(".mcp.json")).ok()?;
    Some(dir)
}

/// A sessão da chamada anterior, se for recente; senão, uma nova em que ele já se apresentou. Diz também se ela já existia.
fn session(dir: &Path) -> std::result::Result<(String, bool), String> {
    // A preparação ao ligar e o clique da pessoa podem chegar juntos.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let note = dir.join("sessao.txt");
    let recent = fs::metadata(&note).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age < FRESH);
    if let Some(id) = fs::read_to_string(&note).ok().map(|t| t.trim().to_string()).filter(|id| recent && ask::is_session(id)) { return Ok((id, true)) }
    // Uma falha passageira do serviço não derruba a chamada.
    let id = greet(dir).or_else(|_| greet(dir))?;
    let _ = fs::write(note, &id);
    Ok((id, false))
}

fn greet(dir: &Path) -> std::result::Result<String, String> {
    let out = ask::command(ask::program()?)?.current_dir(dir)
        .args(["-p", HELLO, "--name", "Sherex", "--model", agent::MODEL, "--effort", "low", "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--output-format", "json"])
        .output().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "O Claude Code não respondeu.")?;
    let last = v.as_array().and_then(|a| a.last()).unwrap_or(&v);
    if last["is_error"] == true { return Err(last["result"].as_str().unwrap_or("O Claude não conseguiu preparar a chamada.").chars().take(300).collect()) }
    let id = last["session_id"].as_str().filter(|id| ask::is_session(id)).ok_or("O Claude Code respondeu algo inesperado.")?;
    Ok(id.into())
}

fn wait<T>(secs: u64, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(t) = look() { return Some(t) }
        if start.elapsed() > Duration::from_secs(secs) { return None }
        thread::sleep(Duration::from_millis(400));
    }
}

fn dial(app: &AppHandle) -> std::result::Result<(), String> {
    match reach(app)? {
        Some(talk) if !press(&talk) => return Err("O app do Claude não aceitou o clique para começar a chamada.".into()),
        Some(_) => {}
        None => return Err("O app do Claude não mostrou o botão de chamada. Confira se ele está aberto e com a sua conta.".into()),
    }
    // Na primeira vez, o app pode perguntar algo antes. Quem responde é a pessoa.
    wait(8, active).or_else(|| { windows().into_iter().for_each(|h| veil(h, false)); wait(60, active) }).ok_or("A chamada não começou. Veja se o app do Claude está perguntando algo.")?;
    Ok(())
}

/// Leva o app à sessão do Sherex e acha o botão de chamada dela.
fn reach(app: &AppHandle) -> std::result::Result<Option<IUIAutomationElement>, String> {
    let dir = room(app).ok_or("Não consegui preparar o Sherex.")?;
    let (id, known) = session(&dir)?;
    let ready = || windows().into_iter().filter(|h| page(*h).is_some_and(|u| u.ends_with(&id))).find_map(|h| named(&buttons(h), &TALK).cloned());
    // Se o app já está aberto, a janela dele some durante a chamada. Se estiver na sessão certa, nem precisa abrir nada.
    for h in windows() {
        veil(h, true);
        let _ = unsafe { ShowWindow(HWND(h as _), SW_SHOWNOACTIVATE) };
    }
    // Reativado, o app volta na última página aberta, que costuma ser a do Sherex.
    let wake = || { apps::name(APP); let _ = apps::launch(APP); };
    let mut talk = None;
    if known {
        if windows().is_empty() { wake() }
        talk = wait(6, ready);
        // Com um rascunho no campo de mensagem, o app troca o botão de chamada pelo de enviar. O rascunho fica, e a chamada vai para outra sessão.
        if talk.is_none() && windows().into_iter().any(|h| page(h).is_some_and(|u| u.ends_with(&id)) && named(&buttons(h), &SEND).is_some()) {
            let _ = fs::remove_file(dir.join("sessao.txt"));
            return reach(app);
        }
    }
    if talk.is_none() {
        ask::desktop(&dir, &id)?;
        // Numa sessão que o app já conhece, o comando pode não trazer a janela da bandeja.
        if wait(6, || (!windows().is_empty()).then_some(())).is_none() { wake() }
        talk = wait(30, ready);
    }
    Ok(talk)
}

/// Começa a chamada ou, se já houver uma, encerra.
pub fn toggle(app: &AppHandle) {
    if BUSY.swap(true, Ordering::Relaxed) { return }
    let app = app.clone();
    thread::spawn(move || {
        if hang() || state() == "quiet" {
            mark(&app, "");
            leave();
        } else {
            mark(&app, "dialing");
            OPEN.lock().unwrap().clear();
            BARE.store(false, Ordering::Relaxed);
            { let mut s = SHOWN.lock().unwrap(); s.lines.clear(); s.card = None; }
            remember();
            cover();
            match dial(&app) {
                Ok(()) => { mark(&app, "on"); watch(app.clone()); guard(app.clone()) }
                Err(e) => { mark(&app, ""); every().into_iter().for_each(|h| veil(h, false)); island::complain(&app, &e) }
            }
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}

/// Do começo ao fim da chamada: cobre a janela assim que ela surge e devolve o foco a quem estava com ele.
/// Sem isso, o que a pessoa digita iria parar numa janela que ela não vê.
fn cover() {
    let mut seen = windows();
    let desktop = unsafe { FindWindowW(w!("Progman"), None) }.map_or(0, |h| h.0 as isize);
    thread::spawn(move || {
        let mut front = desktop;
        while !state().is_empty() {
            let dialing = state() == "dialing";
            if dialing {
                for h in windows() {
                    if seen.contains(&h) { continue }
                    seen.push(h);
                    veil(h, true);
                }
            }
            let now = unsafe { GetForegroundWindow() }.0 as isize;
            if now != 0 && !veiled(now) && !seen.contains(&now) { front = now } else if veiled(now) {
                // Sem chamada, quem trouxe a janela foi a pessoa: ela aparece.
                if RESTING.load(Ordering::Relaxed) { veil(now, false) } else { focus(front) }
            }
            thread::sleep(Duration::from_millis(if dialing { 15 } else { 60 }));
        }
    });
}

/// O Windows só deixa trocar o foco quem divide a entrada com a janela que o tem.
fn focus(h: isize) {
    unsafe {
        // Uma linha de execução só pode dividir a entrada depois de ter a própria fila de mensagens.
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
        let joined = AttachThreadInput(me, other, true).as_bool();
        let _ = BringWindowToTop(HWND(h as _));
        let _ = SetForegroundWindow(HWND(h as _));
        if joined { let _ = AttachThreadInput(me, other, false); }
    }
}

type Seen = Vec<(UIA_CONTROLTYPE_ID, String)>;

/// Botões, grupos e textos de uma parte da janela, na ordem da página e numa leitura só.
fn read(ui: &IUIAutomation, part: &IUIAutomationElement) -> Result<Seen> {
    unsafe {
        let kind = |k: UIA_CONTROLTYPE_ID| ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(k.0));
        let any = ui.CreateOrCondition(&ui.CreateOrCondition(&kind(UIA_ButtonControlTypeId)?, &kind(UIA_GroupControlTypeId)?)?, &kind(UIA_TextControlTypeId)?)?;
        let keep = ui.CreateCacheRequest()?;
        keep.AddProperty(UIA_NamePropertyId)?;
        keep.AddProperty(UIA_ControlTypePropertyId)?;
        keep.SetAutomationElementMode(AutomationElementMode_None)?;
        let all = part.FindAllBuildCache(TreeScope_Subtree, &any, &keep)?;
        Ok((0..all.Length()?).filter_map(|i| all.GetElement(i).ok()).filter_map(|e| Some((e.CachedControlType().ok()?, e.CachedName().ok()?.to_string()))).collect())
    }
}

/// A janela inteira. Fica cara numa conversa longa ou com o computador ocupado.
fn look(hwnd: isize) -> Seen {
    let find = || -> Result<_> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            read(&ui, &ui.ElementFromHandle(HWND(hwnd as _))?)
        }
    };
    find().unwrap_or_default()
}

/// A lista de mensagens da conversa, para ler só o fim dela, que custa poucos milésimos.
struct Talk { ui: IUIAutomation, list: IUIAutomationElement }

impl Talk {
    const LAST: usize = 5;

    fn find(hwnd: isize) -> Option<Self> {
        let one = all_of(hwnd, UIA_GroupControlTypeId).into_iter().rfind(|e| unsafe { e.CurrentName() }.is_ok_and(|n| ["Mensagem ", "Message "].iter().any(|p| n.to_string().starts_with(p))))?;
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()?;
            let list = ui.ControlViewWalker().ok()?.GetParentElement(&one).ok()?;
            Some(Self { ui, list })
        }
    }

    /// `None` se a lista não existe mais.
    fn end(&self) -> Option<Seen> {
        unsafe {
            let walk = self.ui.ControlViewWalker().ok()?;
            let mut parts = vec![walk.GetLastChildElement(&self.list).ok()?];
            while parts.len() < Self::LAST { let Ok(e) = walk.GetPreviousSiblingElement(parts.last()?) else { break }; parts.push(e) }
            Some(parts.iter().rev().filter_map(|e| read(&self.ui, e).ok()).flatten().collect())
        }
    }
}

/// O que a pessoa disse, com o número de cada mensagem.
fn said(all: &[(UIA_CONTROLTYPE_ID, String)]) -> Vec<(u32, String)> {
    let (mut number, mut lines) = (0, Vec::new());
    for (i, (kind, name)) in all.iter().enumerate() {
        if *kind == UIA_GroupControlTypeId {
            if let Some(n) = name.strip_prefix("Mensagem ").or_else(|| name.strip_prefix("Message ")).and_then(|n| n.parse().ok()) { number = n }
        } else if *kind == UIA_TextControlTypeId {
            // O título só traz a primeira frase; a fala inteira é o texto seguinte.
            let Some(first) = name.strip_prefix("Você disse: ").or_else(|| name.strip_prefix("You said: ")) else { continue };
            let whole = all.get(i + 1).filter(|(k, t)| *k == UIA_TextControlTypeId && t.starts_with(first)).map_or(first, |(_, t)| t);
            lines.push((number, whole.to_string()));
        }
    }
    lines
}

/// O que o app escreve junto da resposta e ninguém diz.
const JUNK: [&str; 8] = ["Usando ", "Usou ", "executando", "Processando", "Pensando", "Permitir que", "Using ", "Used "];

/// A última resposta do Claude, com o número da mensagem. Enquanto ele fala, cada palavra é um texto separado, mas a resposta já está toda lá.
fn reply(all: &[(UIA_CONTROLTYPE_ID, String)]) -> Option<(u32, String)> {
    let mut number = 0;
    let mut last = None;
    for (i, (kind, name)) in all.iter().enumerate() {
        if *kind == UIA_GroupControlTypeId {
            if let Some(n) = name.strip_prefix("Mensagem ").or_else(|| name.strip_prefix("Message ")).and_then(|n| n.parse().ok()) { number = n }
        } else if *kind == UIA_TextControlTypeId && ["O Claude respondeu: ", "Claude responded: "].iter().any(|p| name.starts_with(p)) { last = Some((number, i + 1)) }
    }
    let (number, from) = last?;
    let text: Vec<_> = all[from..].iter().take_while(|(k, n)| !(*k == UIA_GroupControlTypeId && ["Mensagem ", "Message "].iter().any(|p| n.starts_with(p))) && !["Modo chat", "Chat mode", "Copiar", "Copy"].contains(&n.as_str()) && !["Mostrar ações", "Show message"].iter().any(|p| n.starts_with(p)))
        // As ferramentas usadas aparecem como botões no meio da resposta.
        .filter(|(k, n)| *k == UIA_TextControlTypeId && !JUNK.iter().any(|j| n.trim_start().starts_with(j))).flat_map(|(_, n)| n.split_whitespace()).collect();
    (!text.is_empty()).then(|| (number, text.join(" ")))
}

/// Onde começa a despedida no fim de uma resposta ("se precisar, é só chamar"), em letras. A voz do Claude as repete mesmo com ordem em contrário.
/// Uma resposta que é só isso fica: calar tudo parece defeito.
fn farewell(text: &str) -> Option<usize> {
    const OFFERS: [&str; 19] = ["so falar", "so chamar", "so dizer", "so pedir", "so me chamar", "so me avisar", "so me dizer", "so avisar", "se precisar", "posso ajudar", "posso te ajudar", "posso fazer por", "mais alguma coisa", "algo mais", "quer que eu faca", "a disposicao", "se quiser mais", "conte comigo", "diga se quiser"];
    let mut sentences = vec![0];
    let letters: Vec<char> = text.chars().collect();
    for i in 1..letters.len() { if ".!?".contains(letters[i - 1]) && letters[i] == ' ' { sentences.push(i) } }
    let mut start = None;
    for (n, &from) in sentences.iter().enumerate().skip(1).rev() {
        let to = sentences.get(n + 1).copied().unwrap_or(letters.len());
        let one = words(&letters[from..to].iter().collect::<String>()).join(" ");
        if !OFFERS.iter().any(|o| one.contains(o)) { break }
        start = Some(from);
    }
    start
}

/// Um chamado ou cumprimento ("oi", "tá me escutando?"): a resposta é conversa e se ouve inteira.
fn greets(text: &str) -> bool { calls(text) || words(text).len() <= 3 || ["escutando", "ouvindo", "ta ai"].iter().any(|p| words(text).join(" ").contains(p)) }

/// A última frase, se for curta como um pedido. Numa fala comprida, "abre" ou "toca" costuma ser assunto.
fn request(text: &str) -> Vec<String> {
    let last = words(text.trim_end_matches(['.', '!', '?', ' ']).rsplit(['.', '!', '?']).next().unwrap_or_default());
    if last.len() <= 12 { last } else { Vec::new() }
}

/// Mais palavras do inglês que do português: é a música, não a pessoa.
fn foreign(text: &str) -> bool {
    let w = words(text);
    let count = |list: &[&str]| w.iter().filter(|w| list.contains(&w.as_str())).count();
    let english = count(&["the", "you", "your", "and", "is", "it", "to", "my", "of", "in", "im", "its", "i", "that", "this", "but", "cant", "dont", "got", "with", "for", "on", "we", "are", "was", "love", "know", "can", "what", "now", "ill", "keep", "here"]);
    let order = w.iter().take(4).any(|w| ["toca", "tocar", "coloca", "bota", "poe", "abre", "abrir", "pesquisa", "procura"].contains(&w.as_str()));
    !order && english >= 4 && english > 2 * count(&["o", "a", "e", "de", "que", "do", "da", "um", "uma", "no", "na", "para", "pra", "com", "eu", "voce", "nao", "os", "as", "toca", "abre", "coloca"])
}

/// Falas que não respondem nada: o aviso antes de agir e o comentário sobre a música ao fundo.
fn idle_talk(text: &str) -> bool {
    let w = words(text);
    let all = w.join(" ");
    w.len() <= 7 && ["vou passar", "ja passo", "ja passei", "passo isso", "passando", "pode deixar", "deixa comigo", "um momento", "um instante", "ja vou", "vou aumentar", "vou diminuir", "vou abaixar", "vou tocar", "vou colocar", "vou pausar", "vou abrir", "vou parar", "vou pesquisar", "deixa eu", "let me", "pass that on", "care of that", "one moment", "on it", "got it", "hang on", "one sec"].iter().any(|p| all.contains(p))
        || ["letra da musica", "letra de musica", "letra de uma musica", "musica tocando", "ao fundo", "de fundo"].iter().any(|p| all.contains(p)) && ["parece", "soa", "pedido", "captei", "ouvi"].iter().any(|p| all.contains(p))
}

/// Um pedido de som: volume, pausa, troca de faixa ou música para tocar. Com música ligada, a transcrição junta a letra com o pedido, que fica no fim.
fn about_sound(text: &str) -> bool {
    let all = format!(" {} ", request(text).join(" "));
    let asks = [" que musica", " qual ", " quem ", " quanto ", " quando ", " por que ", " como "].iter().any(|p| all.contains(p));
    !asks && ([" volume ", " pausa ", " pausar ", " pause ", " despausa ", " pula ", " pular ", " proxima ", " musica anterior ", " faixa anterior ", " toca ", " tocar ", " mais alto ", " mais baixo ", " aumenta ", " diminui ", " abaixa ", " mudo "].iter().any(|p| all.contains(p))
        || [" para ", " parar ", " pare ", " bota ", " coloca ", " poe ", " continua ", " volta "].iter().any(|p| all.contains(p)) && [" musica ", " som ", " spotify ", " playlist ", " musicas ", " video ", " videos ", " youtube "].iter().any(|p| all.contains(p)))
}

/// Outros pedidos de ação: entre o pedido e o resultado, a voz só avisaria que vai fazer.
fn about_action(text: &str) -> bool {
    request(text).iter().any(|w| ["abre", "abra", "abrir", "reabre", "pesquisa", "pesquise", "procura", "lembra", "guarda", "anota"].contains(&w.as_str()))
}

/// Depois de um pedido de som, só interessa ouvir o que deu errado ou uma pergunta.
fn matters(reply: &str) -> bool {
    let w = words(reply);
    !idle_talk(reply) && (reply.contains('?') || w.len() > 14 || w.iter().any(|w| ["nao", "nada", "nenhum", "nenhuma", "erro", "falhou", "faltou", "preciso", "precisa"].contains(&w.as_str())))
}

/// Depois de tocar, a voz atrapalharia o som. Só vale ouvir um erro ou uma pergunta, por mais longa que seja a resposta.
fn urgent(reply: &str) -> bool {
    reply.contains('?') || words(reply).iter().any(|w| ["nao", "nenhum", "nenhuma", "erro", "falhou", "faltou", "preciso", "precisa"].contains(&w.as_str()))
}

/// O corte de uma despedida: a voz some na pausa antes dela e volta quando ela já teria acabado.
struct Cut { began: Instant, from: f32, to: f32, on: bool }

impl Cut {
    /// Ritmo medido na voz do Claude em português, em segundos por letra.
    const PACE: f32 = 0.082;

    fn new(began: Instant, start: usize, length: usize) -> Self {
        Self { began, from: start as f32 * Self::PACE, to: length as f32 * Self::PACE * 1.15 + 1.0, on: false }
    }

    /// `None` quando já passou.
    fn step(&mut self, time: f32, pause: bool) -> Option<bool> {
        // Só numa pausa: ouvir a despedida é melhor que perder uma palavra no meio.
        self.on |= self.from == 0.0 || time >= self.from * 0.85 && pause;
        (time < self.to).then_some(self.on)
    }
}

fn words(text: &str) -> Vec<String> { text.split_whitespace().map(agent::plain).filter(|w| !w.is_empty()).collect() }

/// "Silêncio", "fica quieto". Só em frases curtas: numa conversa comprida, é assunto, não pedido.
fn hushes(text: &str) -> bool {
    let end = text.trim_end_matches(['.', '!', '?', ' ']).rsplit(['.', '!', '?']).next().unwrap_or_default();
    let w = words(end);
    w.len() <= 7 && (w.iter().any(|w| ["silencio", "quieto", "quieta", "calado", "calada", "shh"].contains(&w.as_str())) || ["cala a boca", "cala boca", "para de falar"].iter().any(|p| w.join(" ").contains(p)))
}

/// Uma letra trocada, a mais ou a menos.
fn close(a: &str, b: &str) -> bool {
    let (a, b): (Vec<_>, Vec<_>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 { return false }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    a.len().max(b.len()) - start - end <= 1
}

/// O nome dele, também como a transcrição costuma escrever: "Xerox", "Laude".
fn calls(text: &str) -> bool {
    words(text).iter().any(|w| ["shrek", "cloudy"].contains(&w.as_str()) || w.chars().count() > 4 && ["sherex", "xerex", "xerox", "sherek", "claude", "claudi", "claudio"].iter().any(|n| close(w, n)))
}

/// No modo de espera dela, a voz do Claude só acorda com uma frase em inglês. Religar a chamada tem o mesmo efeito, só com o nome.
fn redial(app: &AppHandle) -> std::result::Result<(), String> {
    mark(app, "dialing");
    hang();
    remember();
    dial(app)
}

/// Volta do silêncio. Falso se a pessoa encerrou a chamada enquanto isso.
fn back(app: &AppHandle, dir: &Path) -> bool {
    agent::quiet(dir, false);
    // Se a chamada for encerrada enquanto religa, vale o encerramento.
    if BUSY.swap(true, Ordering::Relaxed) { return false }
    let done = redial(app);
    BUSY.store(false, Ordering::Relaxed);
    match done { Ok(()) => mark(app, "on"), Err(e) => { mark(app, ""); leave(); island::complain(app, &e) } }
    true
}

/// Com o Whisper pronto, desliga a chamada e espera o nome. Sem ele, a própria chamada, muda, continua ouvindo.
fn rest(app: &AppHandle, dir: &Path) {
    if !voice::scouting(app) || BUSY.swap(true, Ordering::Relaxed) { return }
    let off = hang() && active().is_none();
    // As janelas que eram da pessoa voltam para ela durante o silêncio.
    if off && !OPEN.lock().unwrap().is_empty() { leave() }
    BUSY.store(false, Ordering::Relaxed);
    if !off { return }
    RESTING.store(true, Ordering::Relaxed);
    let named = voice::called(app, HINT, || state() == "quiet", summons);
    RESTING.store(false, Ordering::Relaxed);
    voice::dismiss(app);
    if named && state() == "quiet" { back(app, dir); }
}

/// O Whisper às vezes devolve a própria dica quando só ouve ruído; ninguém chama pelos dois nomes de uma vez.
pub fn summons(text: &str) -> bool {
    let w = words(text);
    calls(text) && !(w.iter().any(|w| close(w, "sherex")) && w.iter().any(|w| w.starts_with("claud")))
}

/// Acompanha a chamada. Ela também pode terminar pelo app: umas leituras seguidas sem o botão de encerrar confirmam.
fn watch(app: AppHandle) {
    let Some(dir) = agent::folder(&app) else { return };
    thread::spawn(move || {
        let (mut gone, mut mute, mut last) = (0, false, None);
        let (mut meters, mut loud, mut still, mut told, mut cut): (_, _, u32, (u32, String), Option<Cut>) = (system::meters(), false, 0, Default::default(), None);
        // Um pedido de som, e desde quando a voz se cala por causa dele.
        let (mut asked, mut order): ((u32, String), Option<Instant>) = Default::default();
        // O que foi posto para tocar, e em qual pedido: até o próximo, a voz não comenta.
        let (mut tune, mut quiet) = (agent::played(&dir), None::<(Instant, u32)>);
        // Quando a pessoa falou por último: logo depois, a tela é lida mais vezes, para a voz se calar a tempo.
        let (mut ear, mut spoke) = (system::ear(), None::<Instant>);
        // Quando a fala de agora começou, e se o texto dela já foi lido.
        let (mut began, mut fresh) = (Instant::now(), true);
        // A janela da chamada, a conversa nela e quando ela foi lida por inteiro.
        let mut place: Option<(isize, Option<Talk>, Instant)> = None;
        // A última mensagem de antes desta chamada.
        let mut base = None;
        let mut question = 0;
        while live() {
            // O silêncio depois de mexer no som precisa chegar antes da frase.
            for turn in 0..10 {
                thread::sleep(Duration::from_millis(40));
                loud = system::sounding(&meters);
                if system::hearing(&ear) { spoke = Some(Instant::now()) }
                // Depois de quase um segundo calada, é uma fala nova.
                if loud && still >= 20 {
                    // O texto também pode chegar um instante antes do som.
                    fresh = fresh && began.elapsed() < Duration::from_millis(1200);
                    began = Instant::now();
                    if let Some(c) = cut.as_mut().filter(|_| fresh) { c.began = began }
                }
                still = if loud { 0 } else { still + 1 };
                let parting = match cut.as_mut().map(|c| c.step(c.began.elapsed().as_secs_f32(), still >= 5)) {
                    Some(Some(on)) => on,
                    Some(None) => { cut = None; false }
                    None => false,
                };
                let latest = agent::played(&dir);
                if latest != tune { tune = latest; quiet = Some((Instant::now(), asked.0)) }
                // Com prazo, para um recado que chegue bem depois não se perder.
                let playing = quiet.is_some_and(|(at, n)| n == asked.0 && at.elapsed() < Duration::from_secs(60) && !(told.0 > n && urgent(&told.1)));
                let now = playing || parting || order.is_some_and(|o| o.elapsed() < Duration::from_secs(15)) || state() == "quiet" || agent::hushed(&dir);
                if now != mute { mute = now; system::speech(agent::speech(&dir), mute) }
                // O texto da resposta surge logo que a voz começa: até ele aparecer, lê mais vezes.
                if loud && !fresh && turn >= 1 || turn >= 1 && spoke.is_some_and(|s| s.elapsed() < Duration::from_millis(2500)) { break }
            }
            // Religada, a chamada pode ter um canal novo.
            if !loud { meters = system::meters(); if ear.is_none() || spoke.is_none_or(|s| s.elapsed() > Duration::from_secs(5)) { ear = system::ear() } }
            // Por inteiro, só de tempos em tempos: para ver se a chamada continua e se o app pergunta algo.
            if place.as_ref().is_none_or(|p| p.2.elapsed() > Duration::from_secs(2)) {
                place = windows().into_iter().find_map(|h| {
                    let all = look(h);
                    all.iter().any(|(_, n)| END.contains(&n.to_lowercase().as_str())).then(|| {
                        let now = card(&all);
                        // Minimizada, a página congela: volta a ficar só transparente.
                        if unsafe { IsIconic(HWND(h as _)) }.as_bool() {
                            BARE.store(false, Ordering::Relaxed);
                            veil(h, true);
                            let _ = unsafe { ShowWindow(HWND(h as _), SW_SHOWNOACTIVATE) };
                        }
                        // Um pedido que não dá para entender aparece no próprio app.
                        veil(h, !BARE.load(Ordering::Relaxed) && !(asking(&all) && now.is_none()));
                        post(&app, now);
                        let talk = place.take().filter(|p| p.0 == h && p.1.as_ref().is_some_and(|t| t.end().is_some_and(|e| !e.is_empty()))).and_then(|p| p.1).or_else(|| Talk::find(h));
                        (h, talk, Instant::now())
                    })
                });
            }
            let here = place.is_some();
            if let Some(all) = place.as_ref().map(|(h, talk, _)| talk.as_ref().and_then(Talk::end).filter(|e| !e.is_empty()).unwrap_or_else(|| look(*h))) {
                // Lida enquanto muda, a tela pode vir pela metade: uma mensagem de número menor não é nova.
                let lines = said(&all);
                if let Some(line) = lines.last().filter(|l| l.0 > asked.0 || l.0 == asked.0 && l.1 != asked.1) {
                    asked = line.clone();
                    order = (last.is_some() && (about_sound(&asked.1) || about_action(&asked.1))).then(Instant::now);
                }
                if let Some(now) = reply(&all).filter(|r| r.0 >= told.0 && *r != told) {
                    if now.0 != told.0 { cut = None; fresh = true; if !loud { began = Instant::now() } }
                    // O que já estava na tela quando a chamada começou não está sendo dito.
                    if last.is_some() {
                        if now.0 > asked.0 && (matters(&now.1) || !about_sound(&asked.1) && !idle_talk(&now.1) && !foreign(&now.1)) { order = None }
                        let start = if foreign(&now.1) || idle_talk(&now.1) { Some(0) } else { farewell(&now.1).filter(|_| !lines.last().is_some_and(|l| greets(&l.1))) };
                        // Se a resposta cresceu durante o corte, ele dura até o novo fim.
                        let on = cut.as_ref().is_some_and(|c| c.on);
                        cut = start.map(|s| Cut { on, ..Cut::new(began, s, now.1.chars().count()) });
                    }
                    told = now;
                }
                // O que já estava na tela quando a chamada começou não conta.
                let seen: (u32, String) = last.take().unwrap_or_else(|| lines.last().cloned().unwrap_or_default());
                for line in lines.iter().filter(|l| l.0 > seen.0 || l.0 == seen.0 && l.1 != seen.1) {
                    if hushes(&line.1) { agent::quiet(&dir, true); mark(&app, "quiet") }
                    else if state() == "quiet" && calls(&line.1) {
                        if !back(&app, &dir) { break }
                    }
                }
                let first = *base.get_or_insert(seen.0.max(told.0));
                for (n, text) in lines.iter().filter(|l| l.0 > first) { note(&app, *n, true, text) }
                if let Some(line) = lines.last().filter(|l| l.0 > first && last.as_ref() != Some(l)) {
                    *HEARD.lock().unwrap() = Some(Instant::now());
                    if let Some(on) = listens(&line.1) { LISTEN.store(on, Ordering::Relaxed) }
                }
                // A pergunta só vale depois de dita: até lá, a voz dele ocupa o ar.
                if told.0 > first && told.1.trim_end().ends_with('?') { if question != told.0 && !loud && still >= 12 && began.elapsed() > Duration::from_secs(1) { question = told.0; ASKED.store(true, Ordering::Relaxed) } }
                if told.0 > first && !idle_talk(&told.1) { note(&app, told.0, false, &told.1) }
                last = Some(lines.last().cloned().unwrap_or(seen));
            }
            system::speech(agent::speech(&dir), state() == "quiet" || mute);
            if state() == "quiet" { rest(&app, &dir) }
            if !live() { break }
            gone = if here { 0 } else { gone + 1 };
            if gone >= 6 { mark(&app, ""); leave() }
        }
        agent::quiet(&dir, false);
        voice::dismiss(&app);
        post(&app, None);
        // O Windows guarda o mudo de cada programa.
        system::speech(agent::speech(&dir), false);
    });
}

#[tauri::command]
pub async fn call_toggle(window: WebviewWindow) -> std::result::Result<(), String> {
    if !island::face(window.label()) { return Err("indisponível nesta janela".into()) }
    toggle(window.app_handle());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_silence_and_its_name() {
        for t in ["Silêncio.", "Faz silêncio.", "Cara, você cala a boca.", "Sherex, fica quieto!"] { assert!(hushes(t), "{t}") }
        for t in ["Aumenta o volume pra 60.", "O silêncio daquela casa de noite era uma coisa que assustava todo mundo", "Cala, calça"] { assert!(!hushes(t), "{t}") }
        for t in ["Xerex.", "Cláudio, abaixa o volume.", "ô Claude", "Laude.", "Cherex", "Cláudia"] { assert!(calls(t), "{t}") }
        for t in ["Claro.", "Pula essa.", "Nude.", "Silêncio.", "saúde", ""] { assert!(!calls(t), "{t}") }
    }

    #[test]
    fn ignores_the_hint_coming_back() {
        for t in ["Sherex.", "Cherex, toca Geese", "Claudo."] { assert!(summons(t), "{t}") }
        for t in ["Sherex, Cláudio, Claude.", "Tchadrex.", "Toca uma música."] { assert!(!summons(t), "{t}") }
    }

    #[test]
    fn finds_the_farewell() {
        let rest = |t: &str| farewell(t).map(|n| t.chars().take(n).collect::<String>());
        assert_eq!(rest("Por nada, Bia! Se precisar de algo, é só chamar.").as_deref(), Some("Por nada, Bia!"));
        assert_eq!(rest("Pronto. Quer mais alguma coisa? É só falar.").as_deref(), Some("Pronto."));
        for t in ["Pode continuar, Bia, tô aqui.", "Tô sim, Bia, tô te ouvindo. Pode falar.", "Fala aí, o que você precisa?", "Se precisar, é só chamar.", "A capital é Camberra. Muita gente pensa que é Sydney.", "Se precisar, use o cabo. Ele fica na gaveta.", "Qual playlist eu toco?"] { assert_eq!(rest(t), None, "{t}") }
        for t in ["Tá me escutando, Cláudio?", "Oi!", "Tá me ouvindo agora?", "Cloudy."] { assert!(greets(t), "{t}") }
        assert!(!greets("Qual é a capital da Austrália?"));
        for t in ["A gente tá fazendo um sistema que abre tudo sozinho sem você ter que pedir permissão pra nada", "Eu queria que a voz ficasse mais alto quando a pessoa pedir pra ela falar mais perto de mim"] { assert!(!about_action(t) && !about_sound(t), "{t}") }
    }

    #[test]
    fn tells_songs_and_notices_from_talk() {
        assert!(foreign("time to fly out, you got me feeling, but I can't comprehend the meaning"));
        for t in ["Toca Let It Be dos Beatles", "Toca I Want to Hold Your Hand, dos Beatles", "Aumenta o volume para 60.", "Abre o YouTube", ""] { assert!(!foreign(t), "{t}") }
        for t in ["Pausa a música.", "I'm hitting switches like I've been fixed when I drop it. Up and down. Pausa a música", "Aumenta o volume para 60.", "Para a música", "Toca Geese", "Próxima."] { assert!(about_sound(t), "{t}") }
        for t in ["Que música tá tocando?", "Abre o YouTube", "Volta para o assunto de ontem", "Qual o volume?", "Para que serve isso"] { assert!(!about_sound(t), "{t}") }
        for t in ["Let me pass that on.", "I'll take care of that.", "Já vou abrir."] { assert!(idle_talk(t), "{t}") }
        assert!(about_action("Abre o YouTube no navegador.") && !about_action("Qual é a capital da Itália?") && !idle_talk("YouTube aberto."));
        for t in ["Vou parar a música. Música pausada.", "Pausada.", "Volume em 60.", "Vou passar isso adiante."] { assert!(!matters(t), "{t}") }
        for t in ["Não achei essa banda.", "Qual das duas playlists?", "O Spotify precisa estar aberto."] { assert!(matters(t), "{t}") }
        assert!(hushes("Up and down like a roller coaster. Silêncio."));
        assert!(idle_talk("Isso soa como um discurso ou vídeo tocando ao fundo, não um pedido pra mim."));
        for t in ["Vou passar isso adiante.", "Já passo isso.", "Parece que isso é a letra da música tocando ao fundo, não um pedido pra mim."] { assert!(idle_talk(t), "{t}") }
        for t in ["São 00:13.", "A letra da música fala de uma viagem.", "Não achei essa música.", "Qual playlist eu toco?"] { assert!(!idle_talk(t), "{t}") }
    }

    #[test]
    fn cuts_at_the_pause() {
        let mut c = Cut::new(Instant::now(), 20, 50);
        assert_eq!((c.step(0.5, true), c.step(1.4, false), c.step(1.5, true), c.step(2.0, false), c.step(9.0, false)), (Some(false), Some(false), Some(true), Some(true), None));
        assert_eq!(Cut::new(Instant::now(), 0, 20).step(0.0, false), Some(true));
    }

    #[test]
    fn stays_quiet_after_playing() {
        for t in ["Vídeo aberto.", "Já está tocando.", "Tocando.", "Reabri o do Kim Kataguiri.", "Cameron Winter, \"Love Takes Miles\".", "Coloquei para tocar a playlist de rock que você pediu, com as músicas mais ouvidas do momento no YouTube."] { assert!(!urgent(t), "{t}") }
        for t in ["Não achei esse vídeo.", "Qual das duas playlists?", "O Spotify precisa estar aberto."] { assert!(urgent(t), "{t}") }
        for t in ["Coloca um vídeo do Kim.", "Bota uma playlist no YouTube"] { assert!(about_sound(t), "{t}") }
    }

    #[test]
    fn hears_the_video_only_when_asked() {
        for t in ["Escuta o vídeo aí.", "Sherex, ouve essa música", "Presta atenção no vídeo e me resume"] { assert_eq!(listens(t), Some(true), "{t}") }
        for t in ["Para de escutar o vídeo.", "Não escuta a música"] { assert_eq!(listens(t), Some(false), "{t}") }
        for t in ["Pausa o vídeo.", "Tá me ouvindo?", "Toca uma música"] { assert_eq!(listens(t), None, "{t}") }
    }

    #[test]
    fn understands_the_permission() {
        let (g, t, b) = (UIA_GroupControlTypeId, UIA_TextControlTypeId, UIA_ButtonControlTypeId);
        let make = |v: &[(UIA_CONTROLTYPE_ID, &str)]| v.iter().map(|(k, n)| (*k, n.to_string())).collect::<Vec<_>>();
        let ask = [(t, "O Claude respondeu: Oi."), (b, "Copiar"), (g, ""), (t, "Permitir que o Claude"), (t, " "), (t, "use"), (t, "abrir site (sherex)"), (t, "?"), (t, "endereco: youtube.com"), (b, "Negar"), (t, "Negar"), (b, "Sempre permitir"), (b, "Permitir uma vez"), (t, "Modo chat"), (b, "Enviar")];
        let c = card(&make(&ask)).unwrap();
        assert_eq!((c.text, c.options), (vec!["Permitir que o Claude use abrir site (sherex)?".to_string(), "endereco: youtube.com".into()], vec!["Negar".to_string(), "Sempre permitir".into(), "Permitir uma vez".into()]));
        // Sem como negar, com botões repetidos ou só citada na conversa, quem mostra é o app.
        assert_eq!(card(&make(&[(t, "Permitir que o Claude"), (t, "?"), (b, "Permitir")])), None);
        assert_eq!(card(&make(&[(t, "Permitir que o Claude"), (t, "?"), (b, "Negar"), (b, "Permitir"), (b, "Permitir")])), None);
        assert_eq!(card(&make(&[(t, "Permitir que o Claude abra o site?"), (b, "Copiar")])), None);
    }

    /// Quanto custa ler a janela.
    #[test]
    #[ignore]
    fn real_cost() {
        for h in every() {
            for _ in 0..6 {
                let t = Instant::now();
                let all = look(h);
                if let Some(talk) = Talk::find(h) { let t = Instant::now(); let n = talk.end().map(|e| e.len()); println!("  só o fim: {n:?} itens em {:?}", t.elapsed()); }
                println!("{h} visível {} itens {} mensagens {} em {:?}", shown(h), all.len(), all.iter().filter(|(k, n)| *k == UIA_GroupControlTypeId && n.starts_with("Mensagem ")).count(), t.elapsed());
            }
        }
    }

    /// Mostra o que o código lê numa chamada em andamento.
    #[test]
    #[ignore]
    fn real_call() {
        let (start, mut before) = (Instant::now(), String::new());
        while start.elapsed() < Duration::from_secs(45) {
            for h in windows() {
                let all = look(h);
                let (heard, now) = (said(&all).last().cloned().unwrap_or_default(), reply(&all).unwrap_or_default());
                let line = format!("{heard:?} -> {now:?} importa {} aviso {} inglês {}", matters(&now.1), idle_talk(&now.1), foreign(&now.1));
                if line != before { println!("{:5.2}s {line}", start.elapsed().as_secs_f32()); before = line }
            }
            thread::sleep(Duration::from_millis(150));
        }
    }

    #[test]
    fn reads_what_was_said() {
        let (g, t, b) = (UIA_GroupControlTypeId, UIA_TextControlTypeId, UIA_ButtonControlTypeId);
        let all: Vec<_> = [(g, "Mensagem 7"), (t, "Você disse: Ei."), (t, "Ei. Toca Geese"), (b, "Mostrar ações da mensagem para Você disse: Ei."), (g, "Mensagem 8"), (t, "Você disse: Xerex."), (t, "Xerex.")]
            .map(|(k, n)| (k, n.to_string())).into();
        let talk: Vec<_> = [(g, "Mensagem 9"), (t, "O Claude respondeu: Oi!"), (t, "Oi!"), (t, " "), (t, "Tudo"), (t, "bem?"), (t, "Modo chat"), (t, "Opus")].map(|(k, n)| (k, n.to_string())).into();
        assert_eq!(reply(&talk), Some((9, "Oi! Tudo bem?".to_string())));
        let tool: Vec<_> = [(g, "Mensagem 16"), (t, "O Claude respondeu: Não achei."), (g, ""), (b, "Usando sherex: abrir app Falhou"), (t, "Usando sherex: abrir app Falhou"), (t, "Não achei."), (b, "Copiar"), (t, "0:30")].map(|(k, n)| (k, n.to_string())).into();
        assert_eq!(reply(&tool), Some((16, "Não achei.".to_string())));
        assert_eq!(said(&all), [(7, "Ei. Toca Geese".to_string()), (8, "Xerex.".to_string())]);
    }
}
