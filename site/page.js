// Keep the little islands still until their part of the story comes into view.
new IntersectionObserver(([entry]) => {
  entry.target.classList.toggle('in-view', entry.isIntersecting)
}).observe(document.querySelector('.islands'))

const desktop = document.querySelector('.desktop')
const windows = [...desktop.querySelectorAll('.window')]
const zoom = document.querySelector('#zoom')
const focusNext = document.querySelector('#focus-next')
const swap = document.querySelector('#swap')
const divider = document.querySelector('#divider')
const feedback = document.querySelector('#feedback')
let selected = windows[0]

// Slots are the large tile on the left, then top right and bottom right.
// The buttons follow a clockwise path. The keyboard can go either way.
const directions = [{ L: 1 }, { H: 0, J: 2 }, { H: 0, K: 1 }]
const clockwise = ['L', 'J', 'H']
const positions = ['left', 'top right', 'bottom right']

function render(full = false) {
  const slot = selected.dataset.slot
  for (const tile of windows) {
    tile.setAttribute('aria-pressed', tile === selected)
    tile.classList.toggle('full', full && tile === selected)
    tile.inert = full && tile !== selected
  }
  zoom.querySelector('span').textContent = full ? 'Restore' : 'Zoom'
  focusNext.querySelector('kbd').textContent = '⌥ ' + clockwise[slot]
  swap.querySelector('kbd').textContent = '⌥ ⇧ ' + clockwise[slot]
  feedback.textContent = selected.querySelector('span').textContent + (full ? ' zoomed' : ' focused, ' + positions[slot])
}

function move(direction, exchange) {
  const slot = selected.dataset.slot
  const destination = directions[slot][direction]
  if (destination === undefined) return
  const neighbor = windows.find(tile => Number(tile.dataset.slot) === destination)
  const followFocus = windows.includes(document.activeElement)
  if (exchange) {
    neighbor.dataset.slot = slot
    selected.dataset.slot = destination
  } else {
    selected = neighbor
  }
  render()
  if (followFocus) selected.focus({ preventScroll: true })
}

for (const tile of windows) {
  tile.onclick = () => {
    selected = tile
    render()
  }
}
render()
zoom.onclick = () => render(!selected.classList.contains('full'))
focusNext.onclick = () => move(clockwise[selected.dataset.slot], false)
swap.onclick = () => move(clockwise[selected.dataset.slot], true)

document.querySelector('#play').onkeydown = event => {
  if (event.ctrlKey || event.metaKey) return
  const key = event.code.replace(/^Key/, '')
  if (key === 'Escape' && selected.classList.contains('full')) {
    render()
  } else if (event.altKey && key === 'F' && !event.shiftKey) {
    if (!event.repeat) zoom.click()
  } else if (event.altKey && ['H', 'J', 'K', 'L'].includes(key)) {
    move(key, event.shiftKey)
  } else {
    return
  }
  event.preventDefault()
}

function resize(percent) {
  const split = Math.max(35, Math.min(65, Math.round(percent)))
  desktop.style.setProperty('--split', split + '%')
  divider.setAttribute('aria-valuenow', split)
}

divider.onpointerdown = event => {
  if (event.button !== 0 || !event.isPrimary) return
  divider.setPointerCapture(event.pointerId)
  desktop.classList.add('resizing')
}
divider.onpointermove = event => {
  if (!divider.hasPointerCapture(event.pointerId)) return
  const x = event.clientX - desktop.getBoundingClientRect().left - desktop.clientLeft
  resize(100 * x / desktop.clientWidth)
}
divider.onlostpointercapture = () => desktop.classList.remove('resizing')
divider.ondblclick = () => resize(50)
divider.onkeydown = event => {
  const split = Number(divider.getAttribute('aria-valuenow'))
  const targets = { ArrowLeft: split - 5, ArrowRight: split + 5, Home: 35, End: 65, Enter: 50 }
  if (!(event.key in targets)) return
  event.preventDefault()
  resize(targets[event.key])
}

// A single loop shared by the sky and cottage controls. No audio request until play.
const track = new Audio()
track.preload = 'none'
track.loop = true
track.src = 'valley.mp3'
const controls = document.querySelectorAll('#audio, #night-audio')
const statusText = document.querySelector('.sound-state')
let soundOn = false
let fade

function toggleSound() {
  soundOn = !soundOn
  for (const control of controls) control.setAttribute('aria-pressed', soundOn)
  statusText.textContent = soundOn ? 'Sound on' : 'Sound off'
  cancelAnimationFrame(fade)
  if (soundOn && track.paused) {
    track.volume = 0
    track.play().catch(error => {
      if (error.name === 'AbortError' || !soundOn) return
      soundOn = false
      cancelAnimationFrame(fade)
      for (const control of controls) control.setAttribute('aria-pressed', 'false')
      statusText.textContent = 'Try again'
    })
  }

  const start = performance.now()
  const initial = track.volume
  const target = soundOn ? .82 : 0
  function adjustVolume(now) {
    const progress = Math.max(0, Math.min(1, (now - start) / (soundOn ? 750 : 250)))
    track.volume = initial + (target - initial) * progress
    if (progress < 1) fade = requestAnimationFrame(adjustVolume)
    else if (!soundOn) track.pause()
  }
  fade = requestAnimationFrame(adjustVolume)
}

for (const control of controls) control.onclick = toggleSound

const copy = document.querySelector('#copy')
let reset
copy?.addEventListener('click', async () => {
  const commands = document.querySelector('.commands code')
  try {
    await navigator.clipboard.writeText(commands.textContent)
    copy.textContent = 'Copied'
  } catch {
    const selection = window.getSelection()
    selection.selectAllChildren(commands)
    copy.textContent = 'Selected for manual copy'
  }
  clearTimeout(reset)
  reset = setTimeout(() => { copy.textContent = 'Copy commands' }, 2500)
})
