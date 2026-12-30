import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type Options = Record<string, string | string[] | City | null>
export interface WidgetConfig { kind: string; design: string; material?: string | null; options: Options; x?: number | null; y?: number | null }
export interface Config {
  theme: string
  material: string
  /** Ponto do controle do Liquid Glass, de 0 a 1. */
  glass: number
  widgets: Record<string, WidgetConfig>
  agent: { place: string }
  island: { enabled: boolean; design: string; mode: string; items: string[]; material?: string | null; city: City | null; win_key: boolean; seen: number; cleared: number }
  live: { scene: string; image: string; amount: number; lightning: boolean }
  rest: boolean
  dock: { enabled: boolean; pins: string[] | null; size: number; zoom: number; hide: string; material?: string | null }
}
export interface City { name: string; lat: number; lon: number }
export interface Limit { utilization: number; resets_at: string | null }
export interface Usage {
  status: 'loading' | 'ok' | 'busy' | 'expired' | 'login' | 'offline'
  five_hour: Limit | null
  week: Limit | null
  month_tokens: number
  month_days: number[]
}
export interface Mod { id: string; name: string; description: string; enabled: boolean; update: boolean; settings: Record<string, string | number> }
export interface ModInfo { id: string; name: string; description: string; users: number; rating: number }
export type ModChange = { install: string } | { remove: string } | { update: string } | { enable: string } | { disable: string } | { set: [string, Record<string, string>] }
type Patch<T> = { [K in keyof T]?: (T[K] extends unknown[] ? T[K] : T[K] extends object ? Patch<T[K]> : T[K]) | null }

export const getConfig = () => invoke<Config>('get_config')
export const updateConfig = (patch: Patch<Config>) => invoke('update_config', { patch })
export const onConfig = (fn: (c: Config) => void) => listen<Config>('config', e => fn(e.payload))
export const getUsage = () => invoke<Usage>('get_usage')
export const onUsage = (fn: (u: Usage) => void) => listen<Usage>('usage', e => fn(e.payload))
export const fit = (width: number, height: number) => invoke('fit', { width, height })
export const addWidget = (kind: string, design: string) => invoke<string>('add_widget', { kind, design })
export const ask = (text: string, model: string) => invoke('ask', { text, model })
export interface Live { state: string; deaf?: boolean; lines: { mine: boolean; text: string }[]; card: { id: number; text: string[]; options: string[] } | null }
export const callNow = () => invoke<Live>('call_now')
export const callShow = () => invoke('call_show')
export const callSay = (text: string) => invoke('call_say', { text })
export const callAnswer = (id: number, option: string) => invoke('call_answer', { id, option })
export const askStop = () => invoke('ask_stop')
export const askClear = () => invoke('ask_clear')
export const askOpen = (desktop: boolean) => invoke('ask_open', { desktop })
interface Scene { id: string; name: string; about: string; author: string; license: string; source: string; ready: boolean }
export const liveList = () => invoke<{ scenes: Scene[]; photos: { id: string; name: string; author: string }[]; own: string | null }>('live_list')
export const livePicture = (id: string) => invoke<ArrayBuffer>('live_picture', { id })
export const livePhoto = (id: string) => invoke('live_photo', { id })
export const liveOwn = () => invoke<string | null>('live_own')
export const liveDownload = (id: string) => invoke('live_download', { id })
export const openLink = (url: string) => invoke('open_link', { url })
export const agentOpen = () => invoke('agent_open')
/** Volume da fala, de 0 a 100. Sem valor, só lê. */
export const agentSpeech = (level?: number) => invoke<number>('agent_speech', { level })
export const agentReady = () => invoke<boolean>('agent_ready')
export const findCity = (name: string) => invoke<City[]>('find_city', { name })
export const voiceReady = () => invoke<boolean>('voice_ready')
export const voiceStart = (unmute: boolean) => invoke('voice_start', { unmute })
export const voiceStop = (cancel: boolean) => invoke('voice_stop', { cancel })
export const spotifyUntil = () => invoke<string | null>('spotify_until')
export const spotifyConnect = (client: string) => invoke('spotify_connect', { client })
export const spotifyForget = () => invoke('spotify_forget')
export const saveCursor = (style: string, role: string, file: Uint8Array) => invoke('save_cursor', file, { headers: { style, role } })
export const setCursors = (style: string) => invoke('set_cursors', { style })
export const getCursors = () => invoke<string>('get_cursors')
export const getMods = () => invoke<Mod[]>('get_mods')
export const getCatalog = () => invoke<ModInfo[]>('get_catalog')
export const changeMods = (changes: ModChange[]) => invoke('change_mods', { changes })
export const openPanel = () => invoke('open_panel')
export const openBrain = () => invoke('brain_open')
export const openEdit = (id: string) => invoke('open_edit', { id })
export const closeWindow = () => invoke('close_window')
export const getAutostart = () => invoke<boolean>('get_autostart')
export const setAutostart = (enabled: boolean) => invoke('set_autostart', { enabled })
