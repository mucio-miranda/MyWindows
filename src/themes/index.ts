import { frostOf, type Material } from '../core/glass'
import './glass.css'

interface Theme { name: string; radius: number; materials: Record<string, { name: string; mode: Material['mode'] }> }

/** Um tema novo é uma entrada aqui e um CSS com [data-theme="id"]. */
export const themes: Record<string, Theme> = {
  glass: {
    name: 'Vidro',
    radius: 28,
    materials: { clear: { name: 'Automático', mode: 'auto' }, light: { name: 'Claro', mode: 'light' }, dark: { name: 'Escuro', mode: 'dark' } },
  },
}

/** Material escolhido, no ponto atual do controle do Liquid Glass. */
export function resolve(theme: string, material: string, level: number) {
  const t = themes[theme] ?? themes.glass, id = material in t.materials ? material : Object.keys(t.materials)[0]
  return { theme: t, id, material: { ...t.materials[id], level }, frost: frostOf(level) }
}
