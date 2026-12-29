import type { Material } from '../core/glass'
import './glass.css'

/** `panel` é o material de janelas com texto denso, usado quando o escolhido é o primeiro. */
export interface Theme { name: string; radius: number; materials: Record<string, Material>; panel: Material }

const liquid = { refraction: .7, depth: 30, dispersion: .2, splay: .2 }

/** Um tema novo é uma entrada aqui e um CSS com [data-theme="id"]. */
export const themes: Record<string, Theme> = {
  glass: {
    name: 'Vidro',
    radius: 28,
    panel: { name: 'Fumê', mode: 3, frost: 12, ...liquid, light: .3, edge: .102, shadow: .45 },
    materials: {
      clear: { name: 'Transparente', mode: 0, frost: 6, ...liquid, light: .4, edge: .157, shadow: .16 },
      dark: { name: 'Escuro', mode: 1, frost: 16, ...liquid, light: .25, edge: .102, shadow: .45 },
      light: { name: 'Claro', mode: 2, frost: 16, ...liquid, light: .25, edge: .157, shadow: .25 },
    },
  },
}

export function resolve(theme: string, material: string) {
  const t = themes[theme] ?? themes.glass
  const id = material in t.materials ? material : Object.keys(t.materials)[0]
  return { theme: t, id, material: t.materials[id] }
}
