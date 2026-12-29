import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

/** Fundo ao vivo: o que está atrás da janela agora. Null quando nada mudou. */
export async function loadBehind(blur: number, force: boolean): Promise<Backdrop | null> {
  const data = await invoke<ArrayBuffer>('read_behind', { force })
  if (!data.byteLength) return null
  const [x, y, width, height] = new Int32Array(data, 0, 4)
  const w = width / 2, h = height / 2
  const sharp = new OffscreenCanvas(w, h), image = new OffscreenCanvas(w, h)
  sharp.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(data, 16), w, h), 0, 0)
  const ctx = image.getContext('2d')!
  ctx.drawImage(sharp, 0, 0)
  ctx.filter = `blur(${blur * devicePixelRatio / 2}px)`
  ctx.drawImage(sharp, 0, 0)
  return { x, y, width, height, image }
}

interface Screen { x: number; y: number; width: number; height: number; path: string; position: number; color: number[] }
export interface Backdrop { x: number; y: number; width: number; height: number; image: OffscreenCanvas }

const CENTER = 0, STRETCH = 2, FIT = 3, FILL = 4, LIVE = 6

let kept: Promise<Backdrop[]> | null = null, timer = 0
listen('wallpaper', () => { kept = null })

/** Papel de parede de cada monitor, desfocado. O original fica guardado por alguns segundos,
 *  para arrastar o controle do vidro sem ler o arquivo a cada passo. */
export async function loadBackdrops(blur: number): Promise<Backdrop[]> {
  clearTimeout(timer)
  timer = window.setTimeout(() => { kept = null }, 8000)
  const all = await (kept ??= loadScreens())
  if (!blur) return all
  return all.map(b => {
    const image = new OffscreenCanvas(b.image.width, b.image.height), ctx = image.getContext('2d')!
    // Desenha primeiro sem desfoque para a borda da tela não escurecer.
    ctx.drawImage(b.image, 0, 0)
    ctx.filter = `blur(${blur * devicePixelRatio / 2}px)`
    ctx.drawImage(b.image, 0, 0)
    return { ...b, image }
  })
}

/** Remonta o papel de parede de cada monitor como o Windows o desenha. */
async function loadScreens(): Promise<Backdrop[]> {
  const screens = await invoke<Screen[]>('get_wallpapers')
  return Promise.all(screens.map(async (s, index) => {
    // Meia resolução basta: o vidro sempre desfoca.
    const w = Math.round(s.width / 2), h = Math.round(s.height / 2)
    const image = new OffscreenCanvas(w, h)
    const ctx = image.getContext('2d')!
    ctx.fillStyle = `rgb(${s.color.join(' ')})`
    ctx.fillRect(0, 0, w, h)
    if (s.path) {
      try {
        const bitmap = await createImageBitmap(new Blob([await invoke<ArrayBuffer>('read_wallpaper', { index })]))
        const rx = w / bitmap.width, ry = h / bitmap.height
        const k = s.position === CENTER ? .5 : s.position === FIT ? Math.min(rx, ry) : Math.max(rx, ry) * (s.position === LIVE ? 1.06 : 1)
        const iw = s.position === STRETCH ? w : bitmap.width * k
        const ih = s.position === STRETCH ? h : bitmap.height * k
        // Ao preencher, o Windows corta um terço da sobra em cima e dois embaixo.
        const x = (w - iw) / 2, y = (h - ih) / (s.position === FILL ? 3 : 2)
        ctx.drawImage(bitmap, x, y, iw, ih)
        bitmap.close()
      } catch (e) {
        console.warn('papel de parede ilegível', e)
      }
    }
    return { x: s.x, y: s.y, width: s.width, height: s.height, image }
  }))
}
