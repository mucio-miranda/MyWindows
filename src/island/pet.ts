import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { mascot, wake } from './mascot'
import './island.css'

/** O Sherex fora da ilha. A janela é só ele: mover, mostrar e esconder é com o Rust. */
const root = document.documentElement
root.classList.add('is-pet')
document.getElementById('glass')!.remove()
document.getElementById('card')!.outerHTML = mascot
const face = document.querySelector<HTMLElement>('.mascot')!
const hold = (on: boolean) => face.classList.toggle('held', on)

const pet = wake(face)
getCurrentWindow().listen<boolean>('held', e => hold(e.payload))

let from: { x: number; y: number } | null = null, carried = false
face.addEventListener('pointerdown', e => { carried = false; if (!e.button) from = { x: e.clientX, y: e.clientY } })
addEventListener('pointermove', e => {
  if (!from) return
  if (!e.buttons) { from = null; return }
  if (Math.hypot(e.clientX - from.x, e.clientY - from.y) < 7) return
  const r = face.getBoundingClientRect(), grip = [r.left + r.width / 2 - from.x, r.top + r.height / 2 - from.y]
  from = null
  carried = true
  invoke('pet_grab', { unread: false, grip })
})
addEventListener('pointerup', () => { from = null })
// Soltar ele em outro lugar não é um clique.
addEventListener('click', e => { if (carried && e.detail) { carried = false; e.stopImmediatePropagation() } }, true)
addEventListener('contextmenu', e => e.preventDefault())

requestAnimationFrame(async () => {
  const was = await invoke<{ mood: string; call: string; open: boolean; unread: boolean; held: boolean }>('pet_ready')
  pet.restore(was)
  hold(was.held)
})
