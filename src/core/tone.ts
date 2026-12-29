import type { Backdrop } from './wallpaper'

/** Como o vidro transparente reage ao fundo: a cor do texto e quanto véu ele precisa. */
interface Tone { dark: boolean; veil: number }

/** Lado de cada amostra, em px físicos. */
const CELL = 16
/** Claridade mais alta em que texto branco ainda se lê, e a mais baixa para texto escuro. */
const WHITE_MAX = .5, DARK_MIN = .6
/** Vantagem que o outro lado precisa ter, para o texto não ficar piscando no meio-termo. */
const STAY = .14

export interface Light { w: number; h: number; values: Float32Array }

/** Miniatura só com a claridade do fundo, lida uma vez a cada fundo novo. */
export function lightOf(b: Backdrop): Light {
  const w = Math.max(1, Math.ceil(b.width / CELL)), h = Math.max(1, Math.ceil(b.height / CELL))
  const ctx = new OffscreenCanvas(w, h).getContext('2d', { willReadFrequently: true })!
  ctx.imageSmoothingQuality = 'medium'
  ctx.drawImage(b.image, 0, 0, w, h)
  const { data } = ctx.getImageData(0, 0, w, h), values = new Float32Array(w * h)
  // O material soma um pouco de luz ao fundo.
  for (let i = 0; i < values.length; i++) values[i] = Math.min(1, (data[i * 4] * .3 + data[i * 4 + 1] * .59 + data[i * 4 + 2] * .11) / 255 + .06)
  return { w, h, values }
}

/** Escolhe o texto que exige menos véu nesta área, em px físicos dentro do fundo. `force` fixa a escolha. */
export function toneOf(light: Light, x: number, y: number, width: number, height: number, before: boolean, force?: boolean): Tone {
  const clamp = (v: number, max: number) => Math.max(0, Math.min(max, v))
  const x0 = clamp(Math.floor(x / CELL), light.w - 1), x1 = Math.max(x0, clamp(Math.ceil((x + width) / CELL) - 1, light.w - 1))
  const y0 = clamp(Math.floor(y / CELL), light.h - 1), y1 = Math.max(y0, clamp(Math.ceil((y + height) / CELL) - 1, light.h - 1))
  // Sempre ao menos uma amostra, mesmo com a área fora do fundo.
  const found: number[] = []
  for (let r = y0; r <= y1; r++) for (let c = x0; c <= x1; c++) found.push(light.values[r * light.w + c])
  found.sort((a, b) => a - b)
  const low = found[Math.floor((found.length - 1) * .08)], high = found[Math.floor((found.length - 1) * .92)]
  const white = Math.max(0, 1 - WHITE_MAX / Math.max(high, .001)), ink = low >= DARK_MIN ? 0 : (DARK_MIN - low) / (1 - low)
  const dark = force ?? (before ? ink <= white + STAY : ink < white - STAY)
  return { dark, veil: dark ? ink : white }
}
