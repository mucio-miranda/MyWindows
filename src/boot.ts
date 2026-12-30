import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import './style.css'

const { label } = getCurrentWindow(), dock = /^dock(-|$)/.test(label)
/** O que abre junto com o MyWindows espera o conjunto carregar. O resto aparece na hora. */
const waits = !/^(intro|pet|panel|brain|agent|sheet|edit-.*)$/.test(label)

async function enter() {
  const body = document.body
  let begin = () => {}
  const began = new Promise<void>(done => { begin = done })
  const off = await listen('begin', begin)
  // Dois quadros garantem que o vidro já foi pintado. Escondida, a janela não tem quadros.
  await Promise.race([new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))), new Promise(r => setTimeout(r, 400))])
  if (!await invoke<boolean>('intro_ready')) {
    await began
    // A ilha recebe o mascote, a barra sobe, e os widgets chegam de cima para baixo.
    await new Promise(r => setTimeout(r, label === 'island' ? 420 : dock ? 520 : 560 + Math.max(0, screenY) / screen.height * 420))
  }
  off()
  body.dataset.enter = label === 'island' ? 'down' : dock ? 'up' : 'rise'
  body.classList.remove('waiting')
  setTimeout(() => delete body.dataset.enter, 900)
}

if (waits) document.body.classList.add('waiting')
const page = label === 'intro' ? import('./intro') : label === 'island' ? import('./island') : label === 'pet' ? import('./island/pet') : dock ? import('./dock') : import('./main')
if (waits) page.finally(enter)
