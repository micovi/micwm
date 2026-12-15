document.documentElement.classList.add('js')
const topics = document.querySelector('#topics')
const menu = document.querySelector('#menu')
const search = document.querySelector('#search')
const dialog = document.querySelector('dialog')
const query = document.querySelector('#query')
const results = document.querySelector('#results')
const count = document.querySelector('#count')
const sections = [...document.querySelectorAll('main section')]
const links = [...topics.querySelectorAll('a')]

function toggleMenu(open) {
  topics.classList.toggle('open', open)
  menu.setAttribute('aria-expanded', open)
}
menu.onclick = () => {
  const opening = !topics.classList.contains('open')
  toggleMenu(opening)
  if (opening) topics.querySelector('[aria-current]').focus()
}
document.addEventListener('click', event => {
  if (event.target !== menu && !event.target.closest('nav h2')) toggleMenu(false)
})
document.addEventListener('focusin', event => {
  if (event.target !== menu && !topics.contains(event.target)) toggleMenu(false)
})

let active
function updateSection() {
  const bottom = scrollY + innerHeight >= document.documentElement.scrollHeight - 2
  const index = bottom ? sections.length - 1 : sections.findLastIndex(section =>
    section.getBoundingClientRect().top <= 148)
  const current = links[Math.max(0, index)]
  if (active === current) return
  active?.removeAttribute('aria-current')
  active = current
  active.setAttribute('aria-current', 'location')
  if (topics.clientHeight && !topics.classList.contains('open')) {
    if (active.offsetTop < topics.scrollTop || active.offsetTop + active.offsetHeight > topics.scrollTop + topics.clientHeight) {
      topics.scrollTop = active.offsetTop - topics.clientHeight / 2
    }
  }
}
updateSection()
window.addEventListener('scroll', updateSection, { passive: true })
window.addEventListener('resize', updateSection)

// Keep code as ordinary selectable text, including when clipboard access is denied.
async function copyCode(code, button) {
  try {
    await navigator.clipboard.writeText(code.textContent)
    button.textContent = 'Copied'
  } catch {
    window.getSelection().selectAllChildren(code)
    button.textContent = 'Selected · copy manually'
  }
  setTimeout(() => { button.textContent = 'Copy' }, 2200)
}

for (const block of document.querySelectorAll('pre')) {
  const code = block.querySelector('code')
  const bar = document.createElement('div')
  bar.className = 'code-bar'
  bar.textContent = block.classList.contains('lua') ? 'init.lua' : 'Terminal'
  const copy = document.createElement('button')
  copy.innerHTML = '<svg aria-hidden="true" viewBox="0 0 20 20"><rect x="7" y="7" width="11" height="11" rx="2"/><path d="M4 13H2V2h11v2"/></svg><span aria-live="polite">Copy</span>'
  copy.onclick = () => copyCode(code, copy.querySelector('span'))
  bar.append(copy)
  block.prepend(bar)

  if (block.classList.contains('lua')) {
    for (const node of [...code.childNodes]) {
      if (node.nodeType !== Node.TEXT_NODE) continue
      const pieces = node.textContent.split(/("[^"]*"|\b(?:local|function|end|false|true|require|set|bind|rule|mode|\d+)\b)/g)
      node.replaceWith(...pieces.map((text, i) => {
        if (i % 2 === 0) return text
        const part = document.createElement('span')
        part.className = text.startsWith('"') ? 'string' : /^(require|set|bind|rule|mode)$/.test(text) ? 'method' : 'keyword'
        part.textContent = text
        return part
      }))
    }
  }
}

const slider = document.querySelector('#gaps')
const preview = document.querySelector('.gap-demo')
function showGaps() {
  preview.querySelector('.tiles').style.setProperty('--gap', slider.value + 'px')
  preview.querySelector('output').value = slider.value + ' pt'
  document.querySelector('#gap-value').textContent = slider.value
}
preview.hidden = false
slider.oninput = showGaps
document.querySelector('#reset-gaps').onclick = () => {
  slider.value = 8
  showGaps()
}
showGaps()

// Build a small search index from the document itself. Results point to the
// nearest heading, so the same link works on a static host or from disk.
const pages = []
for (const section of sections) {
  const title = section.querySelector('h1,h2').textContent
  let page
  for (const child of section.children) {
    if (child.matches('h2,h3,.opening')) {
      const isSubheading = child.matches('h3,.subheading')
      const label = isSubheading ? child.textContent : title
      const id = isSubheading ? child.id || label.toLowerCase().replace(/[^a-z0-9]+/g, '-') : section.id
      if (isSubheading) child.id = id
      if (!child.matches('.opening')) {
        const link = document.createElement('a')
        link.href = '#' + id
        link.textContent = label
        child.replaceChildren(link)
      }
      page = { id, title: isSubheading ? title + ' / ' + label : title, parts: [] }
      pages.push(page)
    }
    const parts = child.querySelectorAll('p, li, dt, dd, tr, pre code')
    const values = child.matches('p') ? [child] : parts
    for (const value of values) {
      const text = value.matches('tr') ? [...value.cells].map(cell => cell.textContent).join(' — ') : value.textContent
      page.parts.push(text.trim().replace(/\s+/g, ' '))
    }
  }
}

function showResults() {
  const terms = query.value.trim().toLowerCase().split(/\s+/)
  results.replaceChildren()
  const matches = []
  for (const page of pages) {
    const title = page.title.toLowerCase()
    const part = page.parts.find(text => terms.every(word => (title + ' ' + text.toLowerCase()).includes(word)))
    if (!part && !terms.every(word => title.includes(word))) continue
    const row = document.createElement('a')
    row.href = '#' + page.id
    const heading = document.createElement('strong')
    heading.textContent = page.title
    const excerpt = document.createElement('span')
    const text = part || page.parts[0] || ''
    const offset = Math.max(0, text.toLowerCase().indexOf(terms[0]) - 38)
    excerpt.textContent = (offset ? '…' : '') + text.slice(offset, offset + 116) + (text.length > offset + 116 ? '…' : '')
    row.append(heading, excerpt)
    row.onclick = () => dialog.close()
    matches.push({ row, score: terms.filter(word => title.includes(word)).length })
  }
  matches.sort((a, b) => b.score - a.score)
  count.textContent = matches.length + ' matching topics'
  results.append(...matches.map(match => match.row))
  if (!matches.length) {
    const empty = document.createElement('p')
    empty.textContent = 'No results. Try “gaps”, “mode” or “server status”.'
    results.append(empty)
  }
  results.scrollTop = 0
}

search.hidden = false
search.onclick = () => {
  toggleMenu(false)
  if (!dialog.open) dialog.showModal()
  query.focus()
  query.select()
  showResults()
}
document.querySelector('#close').onclick = () => dialog.close()
dialog.onclick = event => {
  if (event.target === dialog) dialog.close()
}
query.oninput = showResults
document.addEventListener('keydown', event => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault()
    search.click()
  } else if (dialog.open) {
    const focused = document.activeElement
    if (event.key === 'Enter' && focused === query) results.firstElementChild?.click()
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault()
      const next = event.key === 'ArrowDown'
        ? focused.nextElementSibling || query : focused.previousElementSibling || query
      if (results.contains(focused)) next.focus()
      else if (event.key === 'ArrowDown') results.firstElementChild?.focus()
      else results.lastElementChild?.focus()
    }
  } else if (event.key === 'Escape' && topics.classList.contains('open')) {
    toggleMenu(false)
    menu.focus()
  }
})
