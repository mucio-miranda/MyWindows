//! O que a ilha mostra do computador: volume, mídia, placa de vídeo e clima.
use crate::{game, apps, config::City, dock, island::{self, set}, notes, playlist, spotify, App};
use serde_json::{json, Value};
use std::{mem::size_of, net::ToSocketAddrs, sync::OnceLock, thread, time::{Duration, Instant}};
use tauri::{AppHandle, Manager, WebviewWindow};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};
use windows::{
    core::{interface, w, Interface, IUnknown, IUnknown_Vtbl, Result, GUID, HRESULT, HSTRING, PCWSTR},
    Storage::Streams::DataReader,
    Devices::Radios::{Radio, RadioKind, RadioState},
    Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status},
    Win32::{
        Devices::Display::{DestroyPhysicalMonitors, GetMonitorBrightness, GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR},
        Foundation::{FILETIME, HANDLE, LPARAM, POINT, WPARAM},
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        NetworkManagement::WiFi::{dot11_BSS_type_any, wlan_connection_mode_profile, WlanCloseHandle, WlanConnect, WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WLAN_CONNECTION_PARAMETERS},
        System::Com::STGM_READ,
        UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE},
        Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY},
        Media::Audio::{eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, DEVICE_STATE_ACTIVE, Endpoints::{IAudioEndpointVolume, IAudioMeterInformation}, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator},
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
            Performance::{PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY},
        },
        System::{Shutdown::LockWorkStation, SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX}, Threading::GetSystemTimes},
        UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN},
    },
};

fn speaker() -> Result<IAudioEndpointVolume> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

fn microphone() -> Result<IAudioEndpointVolume> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eCapture, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

pub fn muted() -> bool { microphone().and_then(|m| unsafe { m.GetMute() }).is_ok_and(|m| m.as_bool()) }

pub fn unmute(app: &AppHandle) -> bool {
    let done = microphone().and_then(|m| unsafe { m.SetMute(false, std::ptr::null()) }).is_ok();
    mic(app);
    done && !muted()
}

fn mic(app: &AppHandle) {
    let on = microphone().and_then(|m| unsafe { Ok(!m.GetMute()?.as_bool()) });
    set(app, "mic", on.map_or(Value::Null, |v| json!(v)));
}

fn radio(kind: RadioKind) -> Result<Radio> {
    let all = Radio::GetRadiosAsync()?.get()?;
    all.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind)).ok_or_else(windows::core::Error::empty)
}

/// Aparelho que o computador não tem fica nulo e não aparece.
fn radios(app: &AppHandle) {
    for (key, kind) in [("wifi", RadioKind::WiFi), ("bluetooth", RadioKind::Bluetooth)] {
        let on = radio(kind).and_then(|r| r.State()).map(|s| s == RadioState::On);
        set(app, key, on.map_or(Value::Null, |v| json!(v)));
    }
}

fn flip(kind: RadioKind) -> Result<()> {
    let r = radio(kind)?;
    let next = if r.State()? == RadioState::On { RadioState::Off } else { RadioState::On };
    r.SetStateAsync(next)?.get().map(|_| ())
}

/// Brilho do monitor principal, pelo próprio cabo de vídeo. Nem todo monitor aceita.
fn screen<T>(f: impl Fn(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut one = [PHYSICAL_MONITOR::default()];
        GetPhysicalMonitorsFromHMONITOR(monitor, &mut one).ok()?;
        let found = f(one[0].hPhysicalMonitor);
        let _ = DestroyPhysicalMonitors(&one);
        found
    }
}

fn brightness() -> Option<i32> {
    screen(|m| {
        let (mut low, mut now, mut high) = (0, 0, 0);
        let ok = unsafe { GetMonitorBrightness(m, &mut low, &mut now, &mut high) } != 0;
        (ok && high > low).then(|| ((now - low) * 100 / (high - low)) as i32)
    })
}

fn set_brightness(percent: i32) -> bool {
    screen(|m| {
        let (mut low, mut now, mut high) = (0, 0, 0);
        unsafe {
            if GetMonitorBrightness(m, &mut low, &mut now, &mut high) == 0 { return None }
            (SetMonitorBrightness(m, low + (high - low) * percent.clamp(0, 100) as u32 / 100) != 0).then_some(())
        }
    }).is_some()
}

fn memory() -> Option<i32> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad as i32)
}

/// Tempo ocioso e total do processador, para comparar duas leituras.
fn times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    Some((n(idle), n(kernel) + n(user)))
}

fn volume(app: &AppHandle) {
    let now = speaker().and_then(|s| unsafe { Ok(json!({ "level": (s.GetMasterVolumeLevelScalar()? * 100.0).round() as i32, "muted": s.GetMute()?.as_bool() })) });
    set(app, "volume", now.unwrap_or(Value::Null));
}

const SPOTIFY: &str = "spotify";

fn source(s: &Session) -> String { s.SourceAppUserModelId().map(|i| i.to_string().to_lowercase()).unwrap_or_default() }

/// O Spotify vem antes; sem ele, vale o que o Windows considera em uso.
fn session() -> Result<Session> {
    let all = Sessions::RequestAsync()?.get()?;
    let own = all.GetSessions()?.into_iter().find(|s| source(s).contains(SPOTIFY));
    own.map_or_else(|| all.GetCurrentSession(), Ok)
}

const BROWSERS: [&str; 7] = ["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi"];

fn playing(s: &Session) -> bool { s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|p| p == Status::Playing) }

/// Quem recebe um pedido por voz: o lugar que a pessoa disse ou, sem isso, o que está tocando. A ilha é outra história: mostra sempre o Spotify.
fn target(place: &str) -> Result<Session> {
    let all = Sessions::RequestAsync()?.get()?;
    let list: Vec<Session> = all.GetSessions()?.into_iter().filter(|s| match place {
        "spotify" => source(s).contains(SPOTIFY),
        "navegador" => BROWSERS.iter().any(|b| source(s).contains(b)),
        _ => true,
    }).collect();
    let current = all.GetCurrentSession().ok().map(|s| source(&s));
    let best = list.iter().max_by_key(|s| (playing(s), Some(source(s)) == current)).cloned();
    best.map_or_else(|| Err(windows::core::Error::empty()), Ok)
}

/// O nome do que está no navegador, para achar a aba dele.
pub fn browser_title() -> Option<String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    target("navegador").ok()?.TryGetMediaPropertiesAsync().ok()?.get().ok()?.Title().ok().map(|t| t.to_string())
}

/// Uma música nova em um lugar não toca junto com a do outro.
pub fn hold(place: &str) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if let Ok(s) = target(place) { if playing(&s) { let _ = s.TryPauseAsync().and_then(|o| o.get()); } }
}

/// Os programas que estão tocando algo agora.
pub fn players() -> Vec<String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let list = || -> Result<Vec<String>> { Ok(Sessions::RequestAsync()?.get()?.GetSessions()?.into_iter().filter(playing).map(|s| source(&s)).filter(|s| !s.contains("claude")).collect()) };
    list().unwrap_or_default()
}

/// O som abaixado enquanto a pessoa fala com o Sherex. Ao soltar, volta ao que era, a não ser que alguém o tenha mudado no meio.
pub struct Duck(Vec<(ISimpleAudioVolume, f32, f32)>);

pub fn duck() -> Duck {
    let all = players().iter().flat_map(|p| channels(p).unwrap_or_default()).collect::<Vec<_>>();
    Duck(all.into_iter().filter_map(|c| unsafe {
        let was = c.GetMasterVolume().ok()?;
        c.SetMasterVolume(was * 0.2, std::ptr::null()).ok()?;
        Some((c, was, was * 0.2))
    }).collect())
}

impl Drop for Duck {
    fn drop(&mut self) {
        // De trás para a frente: um canal que apareceu duas vezes volta ao primeiro valor.
        for (c, was, low) in self.0.iter().rev() {
            unsafe { if c.GetMasterVolume().is_ok_and(|now| (now - low).abs() < 0.01) { let _ = c.SetMasterVolume(*was, std::ptr::null()); } }
        }
    }
}

/// Volume só do programa que está tocando, como no misturador do Windows.
/// Um programa pode ter vários canais de som; todos mudam juntos.
fn channels(source: &str) -> Result<Vec<ISimpleAudioVolume>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let manager: IAudioSessionManager2 = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut found = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(one) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let Some(path) = one.GetProcessId().ok().filter(|p| *p != 0).and_then(dock::exe) else { continue };
            let stem = path.rsplit('\\').next().unwrap_or("").to_lowercase().trim_end_matches(".exe").to_string();
            if !stem.is_empty() && source.contains(&stem) { found.push(one.cast()?) }
        }
        Ok(found)
    }
}

/// Abre o Spotify minimizado, para o player da ilha funcionar sem ninguém ir até ele.
pub fn wake_player() {
    if !dock::windows_of(SPOTIFY).is_empty() || session().is_ok_and(|s| source(&s).contains(SPOTIFY)) { return }
    let Some(id) = apps::named("Spotify").map(|e| e.id) else { return };
    if apps::launch(&id).is_err() { return }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        thread::sleep(Duration::from_millis(150));
        if dock::minimize(SPOTIFY) { return }
    }
}

fn media() -> Option<Value> {
    let s = session().ok()?;
    let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing;
    let info = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = info.Title().ok()?.to_string();
    let line = s.GetTimelineProperties().ok();
    let at = |t: windows::core::Result<windows::Foundation::TimeSpan>| t.map_or(0, |t| t.Duration / 10_000_000);
    let (now, end) = line.map_or((0, 0), |l| (at(l.Position()), at(l.EndTime())));
    let volume = channels(&source(&s)).ok().and_then(|c| unsafe { c.first()?.GetMasterVolume().ok() }).map(|v| (v * 100.0).round() as i32);
    (!title.is_empty()).then(|| json!({ "volume": volume, "spotify": source(&s).contains(SPOTIFY), "now": now, "end": end, "title": title, "artist": info.Artist().map(|a| a.to_string()).unwrap_or_default(), "playing": playing }))
}

/// Uso de 3D somado de todos os programas, como no Gerenciador de Tarefas.
struct Gpu { query: PDH_HQUERY, counter: PDH_HCOUNTER }

impl Gpu {
    fn new() -> Option<Self> {
        unsafe {
            let (mut query, mut counter) = (PDH_HQUERY::default(), PDH_HCOUNTER::default());
            if PdhOpenQueryW(None, 0, &mut query) != 0 { return None }
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"), 0, &mut counter) != 0 { return None }
            PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn read(&self) -> Option<i32> {
        unsafe {
            PdhCollectQueryData(self.query);
            let (mut bytes, mut count) = (0, 0);
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
            if bytes == 0 { return None }
            let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1];
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items.as_mut_ptr())) != 0 { return None }
            let sum: f64 = items[..count as usize].iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| i.FmtValue.Anonymous.doubleValue).sum();
            Some(sum.round().clamp(0.0, 100.0) as i32)
        }
    }
}

/// Capa do que está tocando, no formato em que o programa a entregou.
#[tauri::command]
pub async fn media_cover(window: WebviewWindow) -> std::result::Result<tauri::ipc::Response, String> {
    if window.label() != island::SHEET { return Err("indisponível nesta janela".into()) }
    let read = || -> Result<Vec<u8>> {
        let stream = session()?.TryGetMediaPropertiesAsync()?.get()?.Thumbnail()?.OpenReadAsync()?.get()?;
        let size = stream.Size()?.min(8 << 20) as u32;
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size)?.get()?;
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    read().map(tauri::ipc::Response::new).map_err(|e| e.message())
}

const LOOK: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn dark() -> bool {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(LOOK).and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme")).is_ok_and(|v| v == 0)
}

fn flip_dark() {
    let light = dark() as u32;
    if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(LOOK) {
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] { let _ = k.set_value(name, &light); }
    }
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None) };
}

/// Aparelhos ligados de um lado: por onde o som sai ou por onde entra.
fn devices(flow: EDataFlow) -> Result<Value> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let current = all.GetDefaultAudioEndpoint(flow, eMultimedia)?.GetId()?.to_string().unwrap_or_default();
        let found = all.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut list = Vec::new();
        for i in 0..found.GetCount()? {
            let d = found.Item(i)?;
            let id = d.GetId()?.to_string().unwrap_or_default();
            let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            list.push(json!({ "on": id == current, "id": id, "name": name }));
        }
        Ok(json!(list))
    }
}

/// Interface de áudio que o próprio Windows usa para trocar a saída. Não é documentada;
/// as entradas antes de `set_default` só guardam lugar.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn skip1(&self) -> HRESULT;
    fn skip2(&self) -> HRESULT;
    fn skip3(&self) -> HRESULT;
    fn skip4(&self) -> HRESULT;
    fn skip5(&self) -> HRESULT;
    fn skip6(&self) -> HRESULT;
    fn skip7(&self) -> HRESULT;
    fn skip8(&self) -> HRESULT;
    fn skip9(&self) -> HRESULT;
    fn skip10(&self) -> HRESULT;
    fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

fn sides(app: &AppHandle) {
    for (name, flow) in [("outputs", eRender), ("inputs", eCapture)] { set(app, name, devices(flow).unwrap_or(Value::Null)) }
}

/// Troca a saída de som ou o microfone, conforme o aparelho escolhido.
#[tauri::command]
pub async fn pick_output(window: WebviewWindow, id: String) -> std::result::Result<(), String> {
    if window.label() != island::SHEET { return Err("indisponível nesta janela".into()) }
    let known = [eRender, eCapture].into_iter().any(|f| devices(f).is_ok_and(|l| l.as_array().is_some_and(|l| l.iter().any(|o| o["id"] == json!(id)))));
    if !known { return Err("aparelho de som desconhecido".into()) }
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9), None, CLSCTX_ALL).map_err(|e| e.message())?;
        let wide = HSTRING::from(id);
        for role in [eConsole, eMultimedia, eCommunications] { policy.set_default(PCWSTR(wide.as_ptr()), role).ok().map_err(|e| e.message())? }
    }
    sides(window.app_handle());
    mic(window.app_handle());
    volume(window.app_handle());
    Ok(())
}

/// Abre o serviço de Wi-Fi e entrega a primeira placa.
fn wlan<T>(f: impl FnOnce(HANDLE, &GUID) -> Option<T>) -> Option<T> {
    unsafe {
        let (mut version, mut handle, mut list) = (0, HANDLE::default(), std::ptr::null_mut());
        if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 { return None }
        let mut out = None;
        if WlanEnumInterfaces(handle, None, &mut list) == 0 {
            if (*list).dwNumberOfItems > 0 { out = f(handle, &(*list).InterfaceInfo[0].InterfaceGuid) }
            WlanFreeMemory(list as _);
        }
        WlanCloseHandle(handle, None);
        out
    }
}

/// Redes por perto, a mais forte primeiro. Só dá para entrar nas que o Windows já conhece.
fn networks() -> Value {
    wlan(|h, card| unsafe {
        let mut list = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(h, card, 0, None, &mut list) != 0 { return None }
        let all = std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
        let mut out: Vec<(String, u32, bool, bool)> = Vec::new();
        for n in all {
            let name = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)]).into_owned();
            let (on, known) = (n.dwFlags & 1 != 0, n.dwFlags & 2 != 0);
            if name.is_empty() { continue }
            match out.iter_mut().find(|o| o.0 == name) {
                Some(o) => { o.1 = o.1.max(n.wlanSignalQuality); o.2 |= on; o.3 |= known }
                None => out.push((name, n.wlanSignalQuality, on, known)),
            }
        }
        WlanFreeMemory(list as _);
        out.sort_by_key(|o| (!o.2, !o.3, u32::MAX - o.1));
        Some(json!(out.iter().take(12).map(|o| json!({ "name": o.0, "signal": o.1, "on": o.2, "known": o.3 })).collect::<Vec<_>>()))
    }).unwrap_or(Value::Null)
}

#[tauri::command]
pub async fn join_wifi(window: WebviewWindow, name: String) -> std::result::Result<(), String> {
    if window.label() != island::SHEET { return Err("indisponível nesta janela".into()) }
    let known = networks().as_array().is_some_and(|l| l.iter().any(|n| n["name"] == json!(name) && n["known"] == json!(true)));
    if !known { return Err("Entre nessa rede uma vez pelo Windows para ela aparecer aqui.".into()) }
    let profile = HSTRING::from(name);
    wlan(|h, card| unsafe {
        let how = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(profile.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        (WlanConnect(h, card, &how, None) == 0).then_some(())
    }).ok_or_else(|| "O Windows não conectou.".into())
}

fn get(url: &str, query: &[(&str, &str)]) -> std::result::Result<Value, String> {
    // O servidor também anuncia IPv6, que muita rede não tem: IPv4 primeiro, espera curta e outra tentativa.
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| ureq::AgentBuilder::new()
        .resolver(|host: &str| { let mut all: Vec<_> = host.to_socket_addrs()?.collect(); all.sort_by_key(|a| a.is_ipv6()); Ok(all) })
        .timeout_connect(Duration::from_secs(3)).timeout(Duration::from_secs(5)).build());
    let once = || query.iter().fold(agent.get(url), |r, (k, v)| r.query(k, v)).call();
    once().or_else(|_| once()).map_err(|_| "Sem resposta do serviço de clima. Tente de novo.".to_string())?.into_json().map_err(|e| e.to_string())
}

fn weather(city: &City) -> Option<Value> {
    let (lat, lon) = (city.lat.to_string(), city.lon.to_string());
    let v = get("https://api.open-meteo.com/v1/forecast", &[("latitude", &lat), ("longitude", &lon), ("current", "temperature_2m,weather_code,is_day"),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min"), ("forecast_days", "6"), ("timezone", "auto")]).ok()?;
    let (c, d) = (&v["current"], &v["daily"]);
    let days: Vec<Value> = d["time"].as_array()?.iter().enumerate()
        .map(|(i, t)| json!({ "date": t, "code": d["weather_code"][i], "high": d["temperature_2m_max"][i], "low": d["temperature_2m_min"][i] })).collect();
    Some(json!({ "degrees": c["temperature_2m"].as_f64()?.round() as i32, "code": c["weather_code"], "day": c["is_day"] == 1, "city": city.name, "days": days }))
}

/// Procura cidades pelo nome que a pessoa digitou. Nada é enviado sem ela pedir.
#[tauri::command]
pub async fn find_city(name: String) -> std::result::Result<Vec<City>, String> {
    let name = name.trim().to_string();
    if name.chars().count() < 2 { return Ok(vec![]) }
    let v = get("https://geocoding-api.open-meteo.com/v1/search", &[("name", &name), ("count", "5"), ("language", "pt")])?;
    Ok(v["results"].as_array().into_iter().flatten().filter_map(|c| {
        let place = [&c["name"], &c["admin1"], &c["country_code"]].iter().filter_map(|p| p.as_str()).collect::<Vec<_>>().join(", ");
        Some(City { name: place, lat: c["latitude"].as_f64()?, lon: c["longitude"].as_f64()? })
    }).collect())
}

pub fn press(keys: &[u16]) {
    let key = |k: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k), dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
    };
    let all: Vec<INPUT> = keys.iter().map(|&k| key(k, false)).chain(keys.iter().rev().map(|&k| key(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// O som comandado pelo agente, com ações sem ida e volta: "pausar" nunca volta a tocar.
/// Com `more`, o valor soma ao volume de agora em vez de substituí-lo.
pub fn remote(action: &str, value: Option<f64>, more: bool, place: &str) -> std::result::Result<(), String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    match action {
        "tocar" => target(place).and_then(|s| s.TryPlayAsync()?.get()),
        "pausar" => target(place).and_then(|s| s.TryPauseAsync()?.get()),
        "proxima" => target(place).and_then(|s| s.TrySkipNextAsync()?.get()),
        "anterior" => target(place).and_then(|s| s.TrySkipPreviousAsync()?.get()),
        "volume" => {
            let value = value.ok_or("Faltou o volume, de 0 a 100.")? as f32 / 100.0;
            speaker().and_then(|s| unsafe { let level = (value + if more { s.GetMasterVolumeLevelScalar()? } else { 0.0 }).clamp(0.0, 1.0); s.SetMasterVolumeLevelScalar(level, std::ptr::null())?; s.SetMute(level == 0.0, std::ptr::null())?; Ok(true) })
        }
        _ => return Err("ação desconhecida".into()),
    }.map_err(|_| "Nada está tocando agora.".to_string()).and_then(|done| if done { Ok(()) } else { Err("O programa que está tocando não aceitou esse comando.".into()) })
}

/// Os medidores do canal do Claude, para saber quando ele está falando.
pub fn meters() -> Vec<IAudioMeterInformation> { channels("claude").unwrap_or_default().iter().filter_map(|c| c.cast().ok()).collect() }
/// O medidor do microfone, para saber quando a pessoa está falando. Só o nível do som, nunca o som.
pub fn ear() -> Option<IAudioMeterInformation> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        all.GetDefaultAudioEndpoint(eCapture, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}
pub fn hearing(ear: &Option<IAudioMeterInformation>) -> bool { ear.as_ref().is_some_and(|m| unsafe { m.GetPeakValue() }.is_ok_and(|p| p > 0.01)) }
pub fn sounding(all: &[IAudioMeterInformation]) -> bool { all.iter().any(|m| unsafe { m.GetPeakValue() }.is_ok_and(|p| p > 0.0005)) }

/// A voz do Sherex sai pelo app do Claude, que tem um canal só dele no misturador do Windows.
pub fn speech(level: i32, hush: bool) {
    let want = level.clamp(0, 100) as f32 / 100.0;
    for c in channels("claude").unwrap_or_default() {
        unsafe {
            if c.GetMasterVolume().is_ok_and(|now| (now - want).abs() > 0.005) { let _ = c.SetMasterVolume(want, std::ptr::null()); }
            if c.GetMute().is_ok_and(|now| now.as_bool() != hush) { let _ = c.SetMute(hush, std::ptr::null()); }
        }
    }
}

pub fn act(app: &AppHandle, name: &str, amount: i32) -> std::result::Result<(), String> {
    let done = match name {
        "volume" => speaker().and_then(|s| unsafe {
            let next = (s.GetMasterVolumeLevelScalar()? + amount.clamp(-10, 10) as f32 / 100.0).clamp(0.0, 1.0);
            s.SetMasterVolumeLevelScalar(next, std::ptr::null())?;
            if amount > 0 { s.SetMute(false, std::ptr::null())? }
            Ok(())
        }),
        "volume-set" => speaker().and_then(|s| unsafe {
            s.SetMasterVolumeLevelScalar(amount.clamp(0, 100) as f32 / 100.0, std::ptr::null())?;
            s.SetMute(amount <= 0, std::ptr::null())
        }),
        "brightness-set" => { if set_brightness(amount) { set(app, "brightness", json!(amount.clamp(0, 100))) } Ok(()) }
        "mic" => microphone().and_then(|m| unsafe { m.SetMute(!m.GetMute()?.as_bool(), std::ptr::null()) }),
        "wifi" => flip(RadioKind::WiFi),
        "bluetooth" => flip(RadioKind::Bluetooth),
        "next" => session().and_then(|s| s.TrySkipNextAsync()?.get().map(|_| ())),
        "previous" => session().and_then(|s| s.TrySkipPreviousAsync()?.get().map(|_| ())),
        "windows" => { press(&[VK_LWIN.0, b'I' as u16]); Ok(()) }
        "lock" => unsafe { LockWorkStation() },
        "mute" => speaker().and_then(|s| unsafe { s.SetMute(!s.GetMute()?.as_bool(), std::ptr::null()) }),
        "seek" => session().and_then(|s| s.TryChangePlaybackPositionAsync(amount as i64 * 10_000_000)?.get().map(|_| ())),
        // Aberto e parado, o Spotify ainda não se apresenta ao Windows; a tecla de tocar o acorda.
        "media" => session().and_then(|s| s.TryTogglePlayPauseAsync()?.get().map(|_| ())).or_else(|_| { press(&[0xB3]); Ok(()) }),
        "like" | "unlike" => {
            // Mostra na hora e corrige se o Spotify não obedecer.
            let (app, want) = (app.clone(), name == "like");
            set(&app, "liked", json!(want));
            thread::spawn(move || { let title = media().and_then(|m| Some(m["title"].as_str()?.to_string())).unwrap_or_default(); let now = playlist::like(&app, want, &title).or_else(|| spotify::like(want)).or_else(spotify::liked); set(&app, "liked", json!(now)) });
            Ok(())
        }
        "player-open" => { thread::spawn(wake_player); Ok(()) }
        "player-set" | "player" => session().and_then(|s| {
            for c in channels(&source(&s))? {
                unsafe {
                    let level = if name == "player" { c.GetMasterVolume()? + amount.clamp(-10, 10) as f32 / 100.0 } else { amount as f32 / 100.0 };
                    c.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null())?;
                    c.SetMute(false, std::ptr::null())?;
                }
            }
            Ok(())
        }),
        "dark" => { flip_dark(); set(app, "dark", json!(dark())); Ok(()) }
        _ => return Err("ação desconhecida".into()),
    };
    if name.starts_with("volume") || name == "mute" { volume(app) }
    if name == "mic" { mic(app) }
    if name == "wifi" || name == "bluetooth" { radios(app) }
    if name == "media" || name.starts_with("player") { set(app, "media", media().unwrap_or(Value::Null)) }
    done.map_err(|e| e.message())
}

/// Lê só o que está à mostra na ilha.
pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (mut gpu, mut turn) = (None, 0u32);
        let (mut before, mut open, mut song) = (None, None, String::new());
        let mut sky: Option<(City, Instant)> = None;
        let handle = app.clone();
        thread::spawn(move || { apps::list(); set(&handle, "player", json!(apps::named("Spotify").map(|e| e.id))) });
        loop {
            // Espera em passos curtos, para uma folha recém-aberta não demorar a mostrar os dados.
            for _ in 0..5 {
                thread::sleep(Duration::from_millis(200));
                if island::sheet().is_some_and(|s| Some(s) != open) { break }
            }
            let c = app.state::<App>().config.lock().unwrap().island.clone();
            if !c.enabled || game::asleep(island::ISLAND) { continue }
            let on = |item: &str| c.items.iter().any(|i| i == item);
            // Cada folha só é alimentada enquanto está aberta.
            let sheet = island::sheet();
            let opened = sheet != open;
            open = sheet;
            let (controls, usage) = (matches!(open.as_deref(), Some("controls" | "sound")), open.as_deref() == Some("system"));
            if controls && (opened || turn % 3 == 0) { mic(&app); radios(&app); }
            if controls && opened {
                set(&app, "dark", json!(dark()));
                sides(&app);
                set(&app, "brightness", json!(brightness()));
            }
            if open.as_deref() == Some("wifi") && (opened || turn % 5 == 0) { set(&app, "networks", networks()) }
            if on("bell") && turn % 3 == 0 { set(&app, "fresh", json!(notes::fresh(c.seen, c.cleared))) }
            if usage {
                set(&app, "memory", json!(memory()));
                let now = times();
                if let (Some((i0, t0)), Some((i1, t1))) = (before, now) {
                    if t1 > t0 { set(&app, "cpu", json!(100 - u64::min((i1 - i0) * 100 / (t1 - t0), 100) as i32)) }
                }
                before = now;
            } else { before = None }
            if on("volume") || controls { volume(&app) }
            let player = open.as_deref() == Some("media");
            if on("media") || controls || player {
                let now = media().unwrap_or(Value::Null);
                let title = now["title"].as_str().unwrap_or("").to_string();
                // O coração da música anterior não vale para a nova.
                if title != song { song = title; set(&app, "liked", Value::Null) }
                let ours = now.is_null() || now["spotify"] == true;
                set(&app, "media", now);
                if player && ours && !playlist::tend(&app, &song, opened) && (opened || turn % 2 == 0) {
                    if let Some(now) = spotify::liked() { set(&app, "liked", json!(now)) }
                }
            }
            if (on("gpu") || usage) && turn % 2 == 0 {
                let g = gpu.get_or_insert_with(Gpu::new);
                set(&app, "gpu", json!(g.as_ref().and_then(Gpu::read)));
            }
            if let Some(city) = c.city.filter(|_| on("weather")) {
                let due = sky.as_ref().is_none_or(|(old, next)| *old != city || Instant::now() >= *next);
                if due {
                    let now = weather(&city);
                    // Sem rede, mantém a última leitura e tenta de novo logo.
                    let wait = if now.is_some() { 900 } else { 60 };
                    if now.is_some() || sky.as_ref().is_none_or(|(old, _)| *old != city) { island::set(&app, "weather", now.unwrap_or(Value::Null)) }
                    sky = Some((city, Instant::now() + Duration::from_secs(wait)));
                }
            }
            turn = turn.wrapping_add(1);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lê o computador de verdade, sem mudar nada.
    #[test]
    #[ignore]
    fn real_readings() {
        let s = speaker().unwrap();
        println!("volume {:?} mudo {:?}", unsafe { s.GetMasterVolumeLevelScalar() }, unsafe { s.GetMute() });
        println!("tem mídia: {}", media().is_some());
        let gpu = Gpu::new().unwrap();
        thread::sleep(Duration::from_millis(1100));
        println!("gpu {:?}", gpu.read().unwrap());
        println!("microfone {:?} wifi {:?} bluetooth {:?} brilho {:?} memória {:?} cpu {:?}", microphone().is_ok(), radio(RadioKind::WiFi).is_ok(), radio(RadioKind::Bluetooth).is_ok(), brightness(), memory(), times().is_some());
        println!("saídas {:?} redes {:?} escuro {}", devices(eRender).unwrap().as_array().map(|l| l.len()), networks().as_array().map(|l| l.len()), dark());
        println!("clima {:?}", weather(&City { name: "teste".into(), lat: 0.0, lon: 0.0 }).unwrap());
    }
}
