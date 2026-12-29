//! Salvar e tirar a música atual das Músicas Curtidas. Sem senha nem cadastro: o próprio Spotify aberto
//! conta pela acessibilidade do Windows se a música está salva, e o botão dele é acionado por ali.
use crate::dock;
use std::{sync::Mutex, thread, time::{Duration, Instant}};
use windows::{
    core::{Result, BSTR},
    Win32::{
        Foundation::{COLORREF, HWND},
        System::{Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED}, Variant::VARIANT},
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationTogglePattern,
                ToggleState_On, TreeScope_Children, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
                UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_TogglePatternId, UIA_CONTROLTYPE_ID,
            },
            WindowsAndMessaging::{
                GetWindowLongPtrW, IsIconic, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
                LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
            },
        },
    },
};

/// Uma mudança por vez.
static BUSY: Mutex<()> = Mutex::new(());

struct Player { ui: IUIAutomation, root: IUIAutomationElement }

impl Player {
    fn new(hwnd: HWND) -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            let root = ui.ElementFromHandle(hwnd)?;
            Ok(Self { ui, root })
        }
    }

    fn kind(&self, from: &IUIAutomationElement, all: bool, kind: UIA_CONTROLTYPE_ID) -> Vec<IUIAutomationElement> {
        unsafe {
            let find = || -> Result<_> {
                let only = self.ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?;
                from.FindAll(if all { TreeScope_Descendants } else { TreeScope_Children }, &only)
            };
            list(find())
        }
    }

    /// O botão de salvar ao lado da música atual, na barra de baixo do Spotify.
    fn button(&self) -> Option<IUIAutomationElement> {
        unsafe {
            let main = self.ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from("main"))).and_then(|c| self.root.FindFirst(TreeScope_Descendants, &c)).ok()?;
            let any = self.ui.CreateTrueCondition().ok()?;
            let song = list(main.FindAll(TreeScope_Children, &any)).iter().flat_map(|g| list(g.FindAll(TreeScope_Children, &any)))
                .find(|r| { let n = name(r); n.starts_with("tocando agora:") || n.starts_with("now playing:") })?;
            self.kind(&song, false, UIA_ButtonControlTypeId).pop()
        }
    }

    /// Fora das curtidas, o botão oferece pôr nelas; já salva, ele oferece as playlists.
    fn liked(&self) -> Option<bool> {
        let n = name(&self.button()?);
        if n.contains("curtid") || n.contains("liked") { Some(false) } else if n.contains("playlist") { Some(true) } else { None }
    }

    fn press(&self) -> Option<()> {
        unsafe {
            let b = self.button()?;
            if let Ok(p) = b.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId) { return p.Expand().ok() }
            b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok()
        }
    }

    /// Tirar passa pelo menu de playlists: desmarcar as curtidas e confirmar.
    fn remove(&self) -> Option<()> {
        let mark = || self.kind(&self.root, true, UIA_CheckBoxControlTypeId).into_iter().find(|c| { let n = name(c); n.contains("curtidas") || n.contains("liked songs") });
        let state = |c: &IUIAutomationElement| unsafe { c.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) }.ok();
        // O primeiro toque pode só fechar um menu que tinha ficado aberto.
        if mark().is_none() { self.press()?; }
        if wait(1800, mark).is_none() { self.press()?; wait(1800, mark)?; }
        // Clicar enquanto o menu ainda desliza se perde.
        thread::sleep(Duration::from_millis(600));
        let on = || mark().and_then(|c| state(&c)).and_then(|t| unsafe { t.CurrentToggleState() }.ok()).map(|s| s == ToggleState_On);
        for _ in 0..3 {
            if on() != Some(true) { break }
            unsafe { state(&mark()?)?.Toggle() }.ok()?;
            wait(900, || (on() == Some(false)).then_some(()));
        }
        let done = wait(2000, || self.kind(&self.root, true, UIA_ButtonControlTypeId).into_iter().find(|b| ["pronto", "concluído", "done"].contains(&name(b).as_str())))?;
        unsafe { done.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok() }
    }
}

fn list(found: Result<windows::Win32::UI::Accessibility::IUIAutomationElementArray>) -> Vec<IUIAutomationElement> {
    let Ok(a) = found else { return vec![] };
    unsafe { (0..a.Length().unwrap_or(0)).filter_map(|i| a.GetElement(i).ok()).collect() }
}

fn name(e: &IUIAutomationElement) -> String { unsafe { e.CurrentName() }.map(|n| n.to_string().to_lowercase()).unwrap_or_default() }

fn wait<T>(ms: u64, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(t) = look() { return Some(t) }
        if start.elapsed() > Duration::from_millis(ms) { return None }
        thread::sleep(Duration::from_millis(100));
    }
}

fn window() -> Option<HWND> { dock::windows_of("spotify").first().map(|h| HWND(*h as _)) }

/// Minimizado, o Spotify para de atualizar a tela dele. Aqui ele fica aberto por um instante, mas
/// totalmente transparente e sem receber clique, e volta exatamente como estava.
fn awake<T>(hwnd: HWND, work: impl FnOnce() -> T) -> T {
    unsafe {
        if !IsIconic(hwnd).as_bool() { return work() }
        let still = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, still);
        let out = work();
        let _ = ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, still);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        out
    }
}

/// Se a música atual está nas curtidas; vazio quando o Spotify não respondeu.
pub fn liked() -> Option<bool> {
    let _one = BUSY.try_lock().ok()?;
    Player::new(window()?).ok()?.liked()
}

/// Põe ou tira a música atual e devolve como ela ficou.
pub fn like(want: bool) -> Option<bool> {
    let _one = BUSY.lock().unwrap();
    let hwnd = window()?;
    awake(hwnd, || {
        let player = Player::new(hwnd).ok()?;
        // Na primeira vez, o Spotify leva um momento para se descrever ao Windows.
        let now = wait(4000, || player.liked())?;
        if now == want { return Some(now) }
        if want { player.press()? } else { player.remove()? }
        wait(3000, || player.liked().filter(|l| *l == want)).or_else(|| player.liked())
    })
}

#[cfg(test)]
mod tests {
    /// Põe e tira a música que está tocando de verdade; termina como começou.
    #[test]
    #[ignore]
    fn real_like() {
        let title = || super::window().map(super::dock::title);
        let (song, was) = (title(), super::liked().expect("abra o Spotify com uma música"));
        println!("{song:?} estava {was}; mudou para {:?}", super::like(!was));
        std::thread::sleep(std::time::Duration::from_secs(1));
        // Se a música trocou no meio, não mexe na seguinte.
        assert_eq!(title(), song);
        println!("voltou para {:?}", super::like(was));
    }
}
