import { saveCursor, setCursors } from '../core/api'

/** Cores de um estilo. Um estilo novo é uma entrada em `styles`. */
interface Style { name: string; fill: [string, string]; line: [string, string]; accent: string; outline: number; glow: string }
/** Traço com largura própria; `soft` é trilho apagado e `accent` usa a cor de destaque. */
interface Stroke { d: string; w: number; closed?: boolean; soft?: boolean; accent?: boolean; turn?: string }
interface Shape { hot: [number, number]; draw(t: number): Stroke[]; frames?: number }

export const styles: Record<string, Style> = {
  vidro: { name: 'Vidro', fill: ['#ffffff', '#b9d4ff'], line: ['#24406f', '#101c38'], accent: '#2f7bff', outline: 1, glow: 'flood-color="#06122e" flood-opacity=".45"' },
  grafite: { name: 'Grafite', fill: ['#2b2e36', '#0c0d11'], line: ['#ffffff', '#ffffff'], accent: '#ffffff', outline: 1.1, glow: 'flood-color="#000" flood-opacity=".4"' },
  neon: { name: 'Neon', fill: ['#0d1230', '#160a2c'], line: ['#35f0ff', '#b45cff'], accent: '#35f0ff', outline: 1.2, glow: 'flood-color="#5a8bff" flood-opacity=".95"' },
}

const arrow: Stroke = { d: 'M5 4L21 10.4L13.8 13.6L10.8 20.8Z', w: 1.6, closed: true }
const wide: Stroke = { d: 'M5.5 16H26.5M10 11.5L5.5 16L10 20.5M22 11.5L26.5 16L22 20.5', w: 2 }
const turned = (a: number): Shape => ({ hot: [16, 16], draw: () => [{ ...wide, turn: `rotate(${a} 16 16)` }] })
const ring = (x: number, y: number, r: number, w: number, t: number): Stroke[] => [
  { d: `M${x} ${y - r}a${r} ${r} 0 1 1 -.01 0Z`, w, soft: true },
  { d: `M${x} ${y - r}A${r} ${r} 0 0 1 ${x + r} ${y}`, w, accent: true, turn: `rotate(${t * 360} ${x} ${y})` },
]
const FRAMES = 24

/** As 17 funções de cursor do Windows, num quadro de 32 x 32. */
export const shapes: Record<string, Shape> = {
  Arrow: { hot: [4, 3], draw: () => [arrow] },
  Hand: { hot: [12, 3], draw: () => [
    { d: 'M12 5.5V17M15.6 11.6V17M19.1 12.4V17M22.4 14V18M7.4 15.6L11 20', w: 3.3 },
    { d: 'M11.6 16H22.8V20.5Q22.8 26 17.6 26H16Q12.8 26 11.2 23L9 19Z', w: 2.4, closed: true },
  ] },
  IBeam: { hot: [16, 16], draw: () => [{ d: 'M12.6 6Q16 6 16 9.2V22.8Q16 26 12.6 26M19.4 6Q16 6 16 9.2M16 22.8Q16 26 19.4 26', w: 1.5 }] },
  Crosshair: { hot: [16, 16], draw: () => [{ d: 'M16 5V12M16 20V27M5 16H12M20 16H27M16 16h.01', w: 1.5 }] },
  Wait: { hot: [16, 16], frames: FRAMES, draw: t => ring(16, 16, 8.5, 3, t) },
  AppStarting: { hot: [4, 3], frames: FRAMES, draw: t => [arrow, ...ring(23, 22.5, 4.4, 2.2, t)] },
  Help: { hot: [4, 3], draw: () => [arrow, { d: 'M20.2 19.4a2.9 2.9 0 1 1 4.3 2.5Q23.1 22.7 23.1 24.2M23.1 27.8h.01', w: 1.9 }] },
  No: { hot: [16, 16], draw: () => [{ d: 'M16 7.5a8.5 8.5 0 1 1 -.01 0ZM10 10L22 22', w: 2.6 }] },
  NWPen: { hot: [5, 27], draw: () => [{ d: 'M5.5 26.5L7.4 20.2L20.6 7L25 11.4L11.8 24.6Z', w: 1.6, closed: true }] },
  SizeWE: turned(0), SizeNS: turned(90), SizeNWSE: turned(45), SizeNESW: turned(-45),
  SizeAll: { hot: [16, 16], draw: () => [{ d: 'M5 16H27M16 5V27M8.2 12.8L5 16L8.2 19.2M23.8 12.8L27 16L23.8 19.2M12.8 8.2L16 5L19.2 8.2M12.8 23.8L16 27L19.2 23.8', w: 1.8 }] },
  UpArrow: { hot: [16, 5], draw: () => [{ d: 'M16 26.5V6.5M10.5 12L16 6.5L21.5 12', w: 2.2 }] },
  Pin: { hot: [4, 3], draw: () => [arrow, { d: 'M23 28C19.6 24 19 22.4 19 21a4 4 0 0 1 8 0C27 22.4 26.4 24 23 28Z', w: 1.2, closed: true }] },
  Person: { hot: [4, 3], draw: () => [arrow, { d: 'M23 17.4a1.9 1.9 0 1 1 -.01 0ZM19.2 27.4a3.8 3.8 0 0 1 7.6 0Z', w: 1.4, closed: true }] },
}

function svg(style: Style, role: string, size: number, t = 0) {
  const strokes = shapes[role].draw(t)
  const pass = (outer: boolean) => strokes.map(s => {
    const paint = outer ? 'url(#l)' : s.accent ? style.accent : 'url(#f)'
    return `<path d="${s.d}" ${s.turn ? `transform="${s.turn}"` : ''} fill="${s.closed ? paint : 'none'}" stroke="${paint}" stroke-width="${s.w + (outer ? style.outline * 2 : 0)}"/>`
  }).join('')
  const grad = (id: string, [a, b]: [string, string]) => `<linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="5" y1="4" x2="25" y2="27"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 32 32"><defs>${grad('f', style.fill)}${grad('l', style.line)}<filter id="s" filterUnits="userSpaceOnUse" x="0" y="0" width="32" height="32"><feDropShadow dx="0" dy=".6" stdDeviation=".9" ${style.glow}/></filter></defs><g filter="url(#s)" stroke-linecap="round" stroke-linejoin="round">${pass(true)}${pass(false)}</g></svg>`
}

export const image = (style: string, role: string, size: number, t = 0) => `data:image/svg+xml;base64,${btoa(svg(styles[style], role, size, t))}`
/** Para experimentar o cursor passando o mouse, sem mudar o Windows. */
export const css = (style: string, role: string) => `cursor:url('${image(style, role, 32)}') ${shapes[role].hot.join(' ')},default`

const SIZES = [32, 48, 64, 96]

async function pixels(style: string, role: string, size: number, t: number) {
  const img = new Image()
  img.src = image(style, role, size, t)
  await img.decode()
  const canvas = new OffscreenCanvas(size, size), g = canvas.getContext('2d', { willReadFrequently: true })!
  g.drawImage(img, 0, 0, size, size)
  return g.getImageData(0, 0, size, size).data
}

/** Formato .cur: um bitmap de 32 bits por tamanho, de baixo para cima, seguido da máscara. */
async function cur(style: string, role: string, t: number) {
  const parts = await Promise.all(SIZES.map(s => pixels(style, role, s, t)))
  const row = (s: number) => Math.ceil(s / 32) * 4, bytes = (s: number) => 40 + s * s * 4 + row(s) * s
  const out = new Uint8Array(6 + 16 * SIZES.length + SIZES.reduce((n, s) => n + bytes(s), 0)), v = new DataView(out.buffer)
  v.setUint16(2, 2, true); v.setUint16(4, SIZES.length, true)
  let at = 6 + 16 * SIZES.length
  SIZES.forEach((s, i) => {
    const e = 6 + 16 * i, [hx, hy] = shapes[role].hot
    out[e] = out[e + 1] = s
    v.setUint16(e + 4, Math.round(hx * s / 32), true); v.setUint16(e + 6, Math.round(hy * s / 32), true)
    v.setUint32(e + 8, bytes(s), true); v.setUint32(e + 12, at, true)
    v.setUint32(at, 40, true); v.setInt32(at + 4, s, true); v.setInt32(at + 8, s * 2, true)
    v.setUint16(at + 12, 1, true); v.setUint16(at + 14, 32, true); v.setUint32(at + 20, s * s * 4 + row(s) * s, true)
    const color = at + 40, mask = color + s * s * 4, p = parts[i]
    for (let y = 0; y < s; y++) for (let x = 0; x < s; x++) {
      const from = ((s - 1 - y) * s + x) * 4, to = color + (y * s + x) * 4
      out[to] = p[from + 2]; out[to + 1] = p[from + 1]; out[to + 2] = p[from]; out[to + 3] = p[from + 3]
      if (!p[from + 3]) out[mask + y * row(s) + (x >> 3)] |= 128 >> (x & 7)
    }
    at += bytes(s)
  })
  return out
}

/** Formato .ani: um RIFF com um .cur por quadro. */
function ani(frames: Uint8Array[]) {
  const total = frames.reduce((n, f) => n + 8 + f.length + f.length % 2, 0)
  const out = new Uint8Array(12 + 8 + 36 + 12 + total), v = new DataView(out.buffer)
  const tag = (at: number, s: string) => { for (let i = 0; i < 4; i++) out[at + i] = s.charCodeAt(i) }
  tag(0, 'RIFF'); v.setUint32(4, out.length - 8, true); tag(8, 'ACON')
  tag(12, 'anih'); v.setUint32(16, 36, true)
  // Tamanho, quadros, passos, 4 campos vazios, 1/60 s por quadro x2, formato de ícone.
  ;[36, frames.length, frames.length, 0, 0, 0, 0, 2, 1].forEach((n, i) => v.setUint32(20 + i * 4, n, true))
  tag(56, 'LIST'); v.setUint32(60, 4 + total, true); tag(64, 'fram')
  let at = 68
  for (const f of frames) { tag(at, 'icon'); v.setUint32(at + 4, f.length, true); out.set(f, at + 8); at += 8 + f.length + f.length % 2 }
  return out
}

/** Desenha os 17 arquivos, grava e só então troca os cursores do Windows. */
export async function useStyle(style: string) {
  if (style) await Promise.all(Object.entries(shapes).map(async ([role, shape]) => {
    const n = shape.frames ?? 1
    const frames = await Promise.all(Array.from({ length: n }, (_, i) => cur(style, role, i / n)))
    await saveCursor(style, role, shape.frames ? ani(frames) : frames[0])
  }))
  await setCursors(style)
}
