//! Modo voz: a chamada de voz do próprio app do Claude, aberta numa sessão que é o Sherex.
//! Voz, transcrição e microfone são todos do app; daqui só saem os cliques em "Falar com o Claude" e "Encerrar chamada".
//! Durante a chamada a janela do app fica transparente. Escondida de verdade, ela congela e o botão de encerrar não aparece.
use crate::{agent, apps, ask, dock, island, system, voice};
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::{Duration, Instant, SystemTime}, fs};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::{
    core::{w, Result, BOOL},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, WPARAM},
        System::{Threading::{AttachThreadInput, GetCurrentThreadId}, Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED}, Variant::VARIANT},
        UI::Accessibility::{AutomationElementMode_None, CUIAutomation, UIA_GroupControlTypeId, UIA_NamePropertyId, UIA_TextControlTypeId, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationValuePattern, TreeScope_Descendants, TreeScope_Subtree, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_InvokePatternId, UIA_ValuePatternId, UIA_CONTROLTYPE_ID},
        UI::WindowsAndMessaging::*,
    },
};

/// Pasta da sessão, com as instruções e as ferramentas dele.
const ROOM: &str = "sherex-voz";
const APP: &str = "Claude_pzs8sxrjxfjjc!Claude";
const TALK: [&str; 2] = ["falar com o claude", "talk to claude"];
const SEND: [&str; 2] = ["enviar", "send"];
const END: [&str; 2] = ["encerrar chamada", "end call"];
/// Uma conversa mais velha que isto começa de novo.
const FRESH: Duration = Duration::from_secs(12 * 3600);
const STYLE: &str = "Você está numa chamada de voz: uma voz lê em voz alta o que você escreve. Som, volume e música: nenhuma palavra, nem antes nem depois. Outra ação feita: até seis palavras. Pergunta: uma frase curta, duas só se for preciso, \
sem listas, links, código ou formatação. Termine na informação, sem frase de fechamento nem oferta de ajuda. Aqui você não edita arquivos nem roda comandos: use só as ferramentas `sherex` e a pesquisa na web.";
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
    if std::mem::replace(&mut *STATE.lock().unwrap(), now) != now { island::faces(app, "call", json!(now)) }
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
            remember();
            cover();
            match dial(&app) {
                Ok(()) => { mark(&app, "on"); watch(app.clone()) }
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
fn farewell(text: &str, keep_first: bool) -> Option<usize> {
    const OFFERS: [&str; 27] = ["so falar", "so chamar", "so dizer", "so pedir", "so me chamar", "so me avisar", "so me dizer", "so avisar", "me avisa", "me chama", "se precisar", "por aqui", "to aqui", "estou aqui",
        "posso ajudar", "posso te ajudar", "posso fazer por", "mais alguma coisa", "algo mais", "que voce precisa", "que precisa", "quer que eu faca", "a disposicao", "pode falar", "se quiser mais", "conte comigo", "diga se quiser"];
    let mut sentences = vec![0];
    let letters: Vec<char> = text.chars().collect();
    for i in 1..letters.len() { if ".!?".contains(letters[i - 1]) && letters[i] == ' ' { sentences.push(i) } }
    let mut start = None;
    for (n, &from) in sentences.iter().enumerate().rev() {
        let to = sentences.get(n + 1).copied().unwrap_or(letters.len());
        let one = words(&letters[from..to].iter().collect::<String>()).join(" ");
        if n == 0 && keep_first || one != "tudo bem" && !OFFERS.iter().any(|o| one.contains(o)) { break }
        start = Some(from);
    }
    start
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
    let w = words(text);
    let end = &w[w.len().saturating_sub(12)..];
    let all = format!(" {} ", end.join(" "));
    let asks = [" que musica", " qual ", " quem ", " quanto ", " quando ", " por que ", " como "].iter().any(|p| all.contains(p));
    !asks && ([" volume ", " pausa ", " pausar ", " pause ", " despausa ", " pula ", " pular ", " proxima ", " musica anterior ", " faixa anterior ", " toca ", " tocar ", " mais alto ", " mais baixo ", " aumenta ", " diminui ", " abaixa ", " mudo "].iter().any(|p| all.contains(p))
        || [" para ", " parar ", " pare ", " bota ", " coloca ", " poe ", " continua ", " volta "].iter().any(|p| all.contains(p)) && [" musica ", " som ", " spotify ", " playlist ", " musicas "].iter().any(|p| all.contains(p)))
}

/// Outros pedidos de ação: entre o pedido e o resultado, a voz só avisaria que vai fazer.
fn about_action(text: &str) -> bool {
    let w = words(text);
    let end = &w[w.len().saturating_sub(12)..];
    end.iter().any(|w| ["abre", "abra", "abrir", "reabre", "pesquisa", "pesquise", "procura", "lembra", "guarda", "anota"].contains(&w.as_str()))
}

/// Depois de um pedido de som, só interessa ouvir o que deu errado ou uma pergunta.
fn matters(reply: &str) -> bool {
    let w = words(reply);
    !idle_talk(reply) && (reply.contains('?') || w.len() > 14 || w.iter().any(|w| ["nao", "nada", "nenhum", "nenhuma", "erro", "falhou", "faltou", "preciso", "precisa"].contains(&w.as_str())))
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
        self.on |= time >= self.from * 0.8 && pause || time >= self.from * 1.15;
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
    words(text).iter().any(|w| w == "shrek" || w.chars().count() > 4 && ["sherex", "xerex", "xerox", "sherek", "claude", "claudi", "claudio"].iter().any(|n| close(w, n)))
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
        // Quando a pessoa falou por último: logo depois, a tela é lida mais vezes, para a voz se calar a tempo.
        let (mut ear, mut spoke) = (system::ear(), None::<Instant>);
        // Quando a fala de agora começou, e se o texto dela já foi lido.
        let (mut began, mut fresh) = (Instant::now(), true);
        // A janela da chamada, a conversa nela e quando ela foi lida por inteiro.
        let mut place: Option<(isize, Option<Talk>, Instant)> = None;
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
                let parting = match cut.as_mut().map(|c| c.step(c.began.elapsed().as_secs_f32(), still >= 3)) {
                    Some(Some(on)) => on,
                    Some(None) => { cut = None; false }
                    None => false,
                };
                let now = parting || order.is_some_and(|o| o.elapsed() < Duration::from_secs(15)) || state() == "quiet" || agent::hushed(&dir);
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
                        veil(h, !asking(&all));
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
                        let named = lines.last().is_some_and(|l| calls(&l.1));
                        let heard = lines.last().is_some_and(|l| foreign(&l.1));
                        if now.0 > asked.0 && (matters(&now.1) || !about_sound(&asked.1) && !idle_talk(&now.1) && !foreign(&now.1)) { order = None }
                        let start = if heard && !named && !about_sound(&lines.last().unwrap().1) || foreign(&now.1) || idle_talk(&now.1) { Some(0) } else { farewell(&now.1, named) };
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
        let rest = |t: &str, named| farewell(t, named).map(|n| t.chars().take(n).collect::<String>());
        assert_eq!(rest("Por nada, Bia! Se precisar de algo, é só chamar.", false).as_deref(), Some("Por nada, Bia!"));
        assert_eq!(rest("Oi! Tudo bem? Em que posso te ajudar?", true).as_deref(), Some("Oi!"));
        assert_eq!(rest("Tô por aqui. Precisa de mais alguma coisa?", true).as_deref(), Some("Tô por aqui."));
        assert_eq!(rest("Tô por aqui. Precisa de mais alguma coisa?", false).as_deref(), Some(""));
        assert_eq!(rest("A capital é Camberra. Muita gente pensa que é Sydney.", false), None);
        assert_eq!(rest("Se precisar, use o cabo. Ele fica na gaveta.", false), None);
        assert_eq!(rest("Qual playlist eu toco?", false), None);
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
