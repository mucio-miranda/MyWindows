import { getCurrentWindow } from '@tauri-apps/api/window'
import './style.css'

const { label } = getCurrentWindow()
if (label === 'island') import('./island')
else if (/^dock(-|$)/.test(label)) import('./dock')
else import('./main')
