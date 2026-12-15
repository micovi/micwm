// The canvas and its CSS background share the same crop, even in portrait.
// One pixel here corresponds to two pixels in the painted landscape.
{
  const canvas = document.querySelector('#dusk')
  const ctx = canvas.getContext('2d')
  const motion = matchMedia('(prefers-reduced-motion: reduce)')
  const narrowSky = matchMedia('(min-aspect-ratio: 5/4) and (max-width: 1280px)')
  const demo = document.querySelector('.install-demo')
  const { sin, cos, PI, round } = Math
  const stars = [
    [48, 23], [107, 12], [182, 29], [247, 17], [309, 35], [63, 135],
    [372, 62], [98, 212], [416, 19], [448, 144], [456, 92], [478, 212],
    [505, 37], [513, 137], [555, 13], [582, 93], [650, 61], [681, 29],
    [730, 53], [797, 43], [108, 159], [456, 236], [350, 16], [493, 61],
    [560, 56], [602, 11], [707, 46], [440, 110], [471, 165], [634, 22],
    [65, 87], [154, 68], [257, 95], [24, 178], [58, 244], [401, 96]
  ]
  const windows = [[687, 297], [665, 340], [700, 342], [742, 342]]
  const flies = Array.from({ length: 34 }, (_, i) => ({
    x: 104 + (i * 197) % 710, y: 0.28 + (i * 0.37) % 1,
    phase: i * 2.4, speed: 0.55 + (i * 0.13) % 0.65
  }))

  function dot(x, y, color, alpha, width = 1, height = width) {
    ctx.fillStyle = color
    ctx.globalAlpha = alpha
    ctx.fillRect(round(x), round(y), width, height)
  }

  function light(x, y, radius, color, intensity) {
    const glow = ctx.createRadialGradient(x, y, 0, x, y, radius)
    glow.addColorStop(0, color)
    glow.addColorStop(1, color + '00')
    dot(x - radius, y - radius, glow, intensity, radius * 2)
  }

  function star(x, y, brightness, size) {
    dot(x, y, '#fff8d2', brightness, 2)
    if (size > 0) {
      dot(x - size, y, '#fff3bd', brightness * .8, size * 2 + 2, 2)
      dot(x, y - size, '#fff3bd', brightness * .8, 2, size * 2 + 2)
    }
  }

  function meteor(progress, x, y) {
    if (progress < 0 || progress > 1) return
    const alpha = sin(progress * PI)
    for (let i = 0; i < 68; i++) {
      const px = x - 206 * progress + i
      const py = y + 84 * progress - i * .41
      if (i === 0) {
        light(px, py, 14, '#ffc578', alpha * .5)
        star(px, py, alpha, 3)
      } else {
        dot(px, py, '#ffe1a1', alpha * (1 - i / 68) ** 2, 2)
      }
    }
  }

  // The last spark from the folder travels across the sky to the cottage.
  let spark
  function sendSpark(folder, done) {
    if (motion.matches) return done()
    const rect = canvas.getBoundingClientRect()
    const start = folder.getBoundingClientRect()
    const x = (start.right - rect.left) * canvas.width / rect.width
    const y = (start.top - rect.top) * canvas.height / rect.height
    spark = { x: y < 0 ? 640 : x, y: Math.max(0, y), time: elapsed, done }
  }

  function lightCottage(time) {
    if (!spark) return
    const progress = (time - spark.time) / 1.05
    if (motion.matches || progress >= 2) {
      const { done } = spark
      spark = null
      return done()
    }
    for (let i = 0; i < 24; i++) {
      const t = progress - i * .008
      if (t < 0 || t > 1) continue
      const x = spark.x + (687 - spark.x) * (1 - (1 - t) ** 2)
      const y = spark.y + (297 - spark.y) * t - sin(t * PI) * Math.min(154, spark.y + 32)
      if (i === 0) {
        light(x, y, 22, '#ffc040', .8)
        star(x, y, 1, 4)
      } else {
        dot(x, y + sin(i * 5) * 2, '#fff0aa', 1 - i / 24, 2)
      }
    }
    if (progress > 1) {
      const glow = sin((progress - 1) * PI)
      for (const [x, y] of windows) light(x, y, 53, '#ffc359', glow * .85)
    }
  }

  function paint(time) {
    ctx.clearRect(0, 0, canvas.width, canvas.height)
    // On small landscape screens the setup text takes up more of the sky.
    ctx.save()
    if (narrowSky.matches) {
      ctx.beginPath()
      ctx.rect(0, 0, canvas.width, 40)
      ctx.rect(535, 40, canvas.width - 535, 220)
      ctx.clip()
    }
    stars.forEach(([x, y], i) => {
      const pulse = .5 + .5 * sin(i * 3.8 + time * (1 + i % 4 * .37))
      star(x, y, .21 + .79 * pulse, i % 3 === 0 ? Math.floor(pulse * 3.4) : 0)
    })
    light(771, 49, 61, '#ffe5ae', .1 + .05 * sin(time))
    if (!motion.matches) {
      meteor(((time % 12) - .55) / 1.65, narrowSky.matches ? 736 : 663, 11)
      if (!narrowSky.matches) meteor(((time % 17) - 7) / 1.2, 480, 6)
    }
    ctx.restore()

    // Warm lamplight and wisps rising past the oak.
    windows.forEach(([x, y], i) => {
      const flicker = .37 + .15 * sin(time * 2 + i) + .08 * sin(time * 5 + i * 3)
      light(x, y, 28, '#ff9626', flicker)
    })
    lightCottage(time)
    for (let i = 0; i < 9; i++) {
      const age = (time / 6 + i / 9) % 1
      const x = 740 + age * 29 - sin(age * 13 + time * .9) * (2 + age * 6)
      const y = 262 - age * 64
      const r = round(2 + age * 7)
      const alpha = .33 * (1 - age)
      dot(x - r, y - r / 2, '#c6b5d8', alpha, 2 * r, r)
      dot(x - r / 2, y - r, '#ffe1c7', alpha * .65, r, 2 * r)
    }

    flies.forEach(({ x, y, phase, speed }, i) => {
      const t = time * speed + phase
      const px = x + sin(t) * 10 + cos(t * .41) * 17
      const py = 422 - x * .105 + y * 62 + cos(t * 1.2) * 10 + sin(t * .57) * 6
      const pulse = (.5 + .5 * sin(t * 2.2)) ** 2
      light(px, py, i % 3 ? 6 : 10, '#ffc824', pulse * .85)
      dot(px, py, '#fffba3', .08 + pulse * .92, i % 3 ? 2 : 3)
    })
  }

  let visible = false
  let frame
  let last = 0
  let elapsed = 0
  function tick(now) {
    if (!visible || document.hidden || motion.matches) return
    if (now - last >= 1000 / 24) {
      elapsed += Math.min(now - last, 100) / 1000
      last = now
      paint(elapsed)
    }
    frame = requestAnimationFrame(tick)
  }

  function update() {
    cancelAnimationFrame(frame)
    if (!visible || document.hidden) return
    if (motion.matches) return paint(0)
    last = performance.now()
    frame = requestAnimationFrame(tick)
  }

  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting
    canvas.parentElement.classList.toggle('in-view', visible)
    update()
  }).observe(canvas.parentElement)
  motion.addEventListener('change', update)
  document.addEventListener('visibilitychange', update)

  if (demo) {
    const app = demo.querySelector('.app-icon')
    const folder = demo.querySelector('.folder')
    const hint = document.querySelector('#install-hint')
    const download = document.querySelector('#setup [data-download]')
    const instruction = hint.textContent
    let drag, skipClick, flight, reset

    // Both routes dispatch the same link, including the local preview notice.
    // A direct click during the demo takes precedence over its pending download.
    function cancelDemo() {
      flight?.cancel()
      spark = null
      demo.removeAttribute('aria-busy')
      demo.classList.remove('arrived')
    }
    download.addEventListener('click', event => {
      cancelDemo()
      if (!event.defaultPrevented) hint.textContent = 'Open the DMG and drag micwm into Applications.'
      clearTimeout(reset)
      reset = setTimeout(() => {
        hint.textContent = instruction
      }, 4500)
    })
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) cancelDemo()
    })

    function arrive() {
      demo.setAttribute('aria-busy', 'true')
      demo.classList.add('arrived')
      sendSpark(folder, () => download.click())
    }

    // Click, tap and keyboard activation play the same gesture as a drag.
    demo.onclick = event => {
      if (demo.hasAttribute('aria-busy') || (event.detail && skipClick)) return
      if (motion.matches) return arrive()
      demo.setAttribute('aria-busy', 'true')
      const distance = folder.offsetLeft - app.offsetLeft
      flight = app.animate([
        { transform:'translate(0,0)' },
        { transform:`translate(${distance / 2}px,-24px) scale(.92)`, offset:.4 },
        { transform:`translate(${distance}px,0) scale(.28)`, opacity:0, offset:.8 },
        { transform:'scale(.85)', opacity:0, offset:.81 },
        { transform:'scale(1)', opacity:1 }
      ], { duration:840, easing:'ease-in-out' })
      flight.onfinish = arrive
    }
    demo.onpointerdown = event => {
      if (!event.isPrimary || event.button !== 0 || demo.hasAttribute('aria-busy')) return
      skipClick = false
      if (event.target !== app) return
      demo.setPointerCapture(event.pointerId)
      drag = { x:event.clientX, y:event.clientY }
    }
    demo.onpointermove = event => {
      if (!drag || !demo.hasPointerCapture(event.pointerId)) return
      const x = event.clientX - drag.x
      const y = event.clientY - drag.y
      if (!skipClick && Math.hypot(x, y) < 5) return
      skipClick = true
      demo.classList.add('dragging')
      app.style.transform = `translate(${x}px,${y}px) scale(.84)`
      const target = folder.getBoundingClientRect()
      const over = Math.abs(event.clientX - target.left - target.width / 2) < target.width * .65
        && Math.abs(event.clientY - target.top - target.height / 2) < target.height * .65
      demo.classList.toggle('over-folder', over)
    }
    demo.onpointerup = event => {
      if (demo.hasPointerCapture(event.pointerId) && demo.classList.contains('over-folder')) arrive()
    }
    demo.onlostpointercapture = () => {
      drag = null
      app.style.transform = ''
      demo.classList.remove('dragging', 'over-folder')
    }
  }
}
