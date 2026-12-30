import { listen } from '@tauri-apps/api/event'
import { mascot } from './island/mascot'
import './island/island.css'
import './intro.css'

/** O Sherex no meio da tela enquanto as janelas carregam. No fim, ele salta para a ilha. */
document.getElementById('glass')!.remove()
document.getElementById('card')!.outerHTML = `<div class="intro"><div class="hop">${mascot}</div><i class="floor"></i></div>`
const all = document.querySelector('.intro')!
await listen('begin', () => all.classList.add('go'))
requestAnimationFrame(() => all.classList.add('in'))
