export const escape = (s: string) => s.replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`)

/** Negrito, código e links de uma linha. O texto da nota é sempre escapado antes. */
const inline = (s: string) => escape(s)
  .replace(/\[\[(?:[^\]|]*\|)?([^\]|]+)\]\]/g, '$1')
  .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, label, url) => `<button class="link" data-action="link" data-value="${url}">${label}</button>`)
  .replace(/\*\*(.+?)\*\*/g, '<b>$1</b>')
  .replace(/`([^`]+)`/g, '<code>$1</code>')

/** O corpo da nota em HTML simples. Título, imagens e a linha de categoria já aparecem em outro lugar da tela. */
export function text(source: string) {
  const out: string[] = []
  let items: string[] = [], skip = false
  const flush = () => { if (items.length) out.push(`<ul>${items.map(i => `<li>${i}</li>`).join('')}</ul>`); items = [] }
  for (const raw of source.replace(/\r/g, '').split('\n')) {
    const line = raw.trim()
    if (line.startsWith('## ')) { flush(); skip = /^## Ligações/.test(line); if (!skip) out.push(`<h2>${inline(line.slice(3))}</h2>`); continue }
    if (skip || !line || line === '-' || line === '---' || line.startsWith('# ') || line.startsWith('![') || line.startsWith('**Categoria:**') || line.startsWith('**Post:**')) { if (!line) flush(); continue }
    if (/^[-*] /.test(line)) { items.push(inline(line.slice(2))); continue }
    flush()
    if (line.startsWith('#')) out.push(`<h2>${inline(line.replace(/^#+\s*/, ''))}</h2>`)
    else if (line.startsWith('>')) out.push(`<p class="muted">${inline(line.replace(/^>\s*/, ''))}</p>`)
    else out.push(`<p>${inline(line)}</p>`)
  }
  flush()
  // Um subtítulo sem nada embaixo é só o espaço para preencher.
  return out.filter((h, i) => !h.startsWith('<h2>') || out[i + 1] && !out[i + 1].startsWith('<h2>')).join('')
}
