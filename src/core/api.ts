import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type Options = Record<string, string | string[]>
export interface WidgetConfig { kind: string; design: string; material?: string | null; options: Options; x?: number | null; y?: number | null }
export interface Config {
  theme: string
  material: string
  widgets: Record<string, WidgetConfig>
}
export interface Limit { utilization: number; resets_at: string | null }
export interface Usage {
  status: 'loading' | 'ok' | 'expired' | 'login' | 'offline'
  five_hour: Limit | null
  week: Limit | null
  month_tokens: number
  month_days: number[]
}
type Patch<T> = { [K in keyof T]?: (T[K] extends unknown[] ? T[K] : T[K] extends object ? Patch<T[K]> : T[K]) | null }

export const getConfig = () => invoke<Config>('get_config')
export const updateConfig = (patch: Patch<Config>) => invoke('update_config', { patch })
export const onConfig = (fn: (c: Config) => void) => listen<Config>('config', e => fn(e.payload))
export const getUsage = () => invoke<Usage>('get_usage')
export const onUsage = (fn: (u: Usage) => void) => listen<Usage>('usage', e => fn(e.payload))
export const fit = (width: number, height: number) => invoke('fit', { width, height })
export const addWidget = (kind: string, design: string) => invoke<string>('add_widget', { kind, design })
export const ask = (text: string, model: string) => invoke('ask', { text, model })
export const askStop = () => invoke('ask_stop')
export const askClear = () => invoke('ask_clear')
export const askOpen = (desktop: boolean) => invoke('ask_open', { desktop })
export const openLink = (url: string) => invoke('open_link', { url })
export const saveCursor = (style: string, role: string, file: Uint8Array) => invoke('save_cursor', file, { headers: { style, role } })
export const setCursors = (style: string) => invoke('set_cursors', { style })
export const getCursors = () => invoke<string>('get_cursors')
export const openPanel = () => invoke('open_panel')
export const openEdit = (id: string) => invoke('open_edit', { id })
export const closeWindow = () => invoke('close_window')
export const getAutostart = () => invoke<boolean>('get_autostart')
export const setAutostart = (enabled: boolean) => invoke('set_autostart', { enabled })
