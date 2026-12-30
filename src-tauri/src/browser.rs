//! As abas abertas no Chrome, lidas pela acessibilidade do Windows: ver quais são, ir para uma e mudar o endereço dela.
use crate::dock;
use std::{thread, time::{Duration, Instant}};
use windows::{
    core::{Result, BSTR},
    Win32::{
        Foundation::HWND,
        System::{Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED}, Variant::VARIANT},
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationSelectionItemPattern, IUIAutomationValuePattern, TreeScope_Descendants,
                UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_SelectionItemPatternId, UIA_TabItemControlTypeId, UIA_ValuePatternId,
            },
            Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_RETURN},
            WindowsAndMessaging::{GetForegroundWindow, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE},
        },
    },
};

pub struct Tab { pub name: String, pub on: bool, hwnd: HWND, ui: IUIAutomation, root: IUIAutomationElement, item: IUIAutomationSelectionItemPattern }

/// Todas as abas, janela por janela, na ordem da tela.
pub fn tabs() -> Vec<Tab> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let of = |hwnd: HWND| -> Result<Vec<Tab>> {
        unsafe {
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            let root = ui.ElementFromHandle(hwnd)?;
            let all = root.FindAll(TreeScope_Descendants, &ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?)?;
            let one = |i| -> Result<Option<Tab>> {
                let e = all.GetElement(i)?;
                // Páginas também podem ter abas desenhadas nelas; as do Chrome têm esta classe.
                if e.CurrentClassName()? != "Tab" { return Ok(None) }
                let item: IUIAutomationSelectionItemPattern = e.GetCurrentPatternAs(UIA_SelectionItemPatternId)?;
                Ok(Some(Tab { name: e.CurrentName()?.to_string(), on: item.CurrentIsSelected()?.as_bool(), hwnd, ui: ui.clone(), root: root.clone(), item }))
            };
            Ok((0..all.Length()?).filter_map(|i| one(i).ok().flatten()).collect())
        }
    };
    dock::windows_of("chrome").into_iter().flat_map(|h| of(HWND(h as _)).unwrap_or_default()).collect()
}

impl Tab {
    pub fn show(&self) -> Result<()> {
        unsafe {
            if IsIconic(self.hwnd).as_bool() { let _ = ShowWindow(self.hwnd, SW_RESTORE); }
            self.item.Select()?;
            let _ = SetForegroundWindow(self.hwnd);
        }
        Ok(())
    }

    /// Muda o endereço da aba. Falso quando a barra de endereço não recebeu o foco.
    pub fn go(&self, link: &str) -> Result<bool> {
        self.show()?;
        thread::sleep(Duration::from_millis(150));
        unsafe {
            let bar = self.root.FindFirst(TreeScope_Descendants, &self.ui.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from(BSTR::from("OmniboxViewViews")))?)?;
            bar.SetFocus()?;
            bar.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?.SetValue(&BSTR::from(link))?;
            // O Enter só sai com a barra de endereço em foco: em outro lugar, poderia enviar algo da pessoa.
            let until = Instant::now() + Duration::from_millis(900);
            while GetForegroundWindow() != self.hwnd || !bar.CurrentHasKeyboardFocus()?.as_bool() {
                if Instant::now() > until { return Ok(false) }
                thread::sleep(Duration::from_millis(30));
            }
            let key = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_RETURN, dwFlags: flags, ..Default::default() } } };
            Ok(SendInput(&[key(Default::default()), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) == 2)
        }
    }
}
