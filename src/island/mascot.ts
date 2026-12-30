import { getCurrentWindow } from '@tauri-apps/api/window'
import { invoke } from '@tauri-apps/api/core'
import { agentOpen } from '../core/api'

/** O mascote do Claude, na grade original de 16 por 10 pixels. Cada pixel vale 2 na tela. */
const px = (x: number, y: number, w: number, h: number, cls = '') => `<rect class="${cls}" x="${x - 8}" y="${y - 5}" width="${w}" height="${h}"/>`

export const mascot = `<button class="mascot" data-mood="idle" aria-label="Falar com o Sherex" title="Clique para conversar. Botão direito para o modo voz e, de novo, para encerrar.">
  <svg viewBox="-10 -10 20 20" shape-rendering="crispEdges"><circle class="halo" r="7.5" shape-rendering="auto"/><g class="body">
  ${px(3, 7, 1, 3, 'leg')}${px(5, 7, 1, 3, 'leg b')}${px(10, 7, 1, 3, 'leg')}${px(12, 7, 1, 3, 'leg b')}
  ${px(0, 4, 3, 2, 'arm')}${px(13, 4, 3, 2, 'arm')}${px(2, 0, 12, 8)}
  <g class="eyes">${px(4, 2, 1, 2)}${px(11, 2, 1, 2)}</g></g><circle class="news" cx="6.6" cy="-4.8" r="1.7" shape-rendering="auto"/><circle class="rec" cx="6.6" cy="-4.8" r="1.9" shape-rendering="auto"/><g class="talk" shape-rendering="auto"><rect x="2.6" y="-8" width="7.2" height="5.6" rx="2.8"/>${[4.2, 5.7, 7.2].map(x => `<rect class="bar" x="${x}" y="-6.9" width="1" height="3.4" rx=".5"/>`).join('')}</g></svg></button>`

export function wake(el: HTMLElement) {
  const win = getCurrentWindow()
  let open = false
  win.listen<string>('mood', ({ payload }) => {
    // Resposta pronta com a conversa recolhida vira um pontinho até você abrir.
    if (payload === 'done') el.classList.toggle('unread', !open)
    el.dataset.mood = payload === 'done' ? 'idle' : payload
  })
  win.listen<string>('call', e => { el.dataset.call = e.payload })
  win.listen<boolean>('open', e => { open = e.payload; if (open) el.classList.remove('unread') })
  win.listen<{ level?: number }>('voice', e => el.style.setProperty('--level', String(e.payload.level ?? 0)))
  win.listen<[number, number]>('look', e => { el.style.setProperty('--x', String(e.payload[0] / 20)); el.style.setProperty('--y', String(e.payload[1] / 20)) })
  // Fora de casa, o que fica na ilha é só o lugar dele: o clique chama de volta.
  el.addEventListener('click', () => el.classList.contains('away') ? invoke('pet_home') : agentOpen())
  el.addEventListener('contextmenu', e => { e.preventDefault(); e.stopPropagation(); invoke('call_toggle') })
  const blink = () => {
    el.classList.add('blink')
    setTimeout(() => el.classList.remove('blink'), 130)
    setTimeout(blink, 2500 + Math.random() * 4500)
  }
  setTimeout(blink, 2000)
  return {
    restore(was: { mood: string; call: string; open: boolean; unread: boolean }) {
      open = was.open
      el.dataset.mood = was.mood
      el.dataset.call = was.call
      el.classList.toggle('unread', was.unread)
    },
  }
}
