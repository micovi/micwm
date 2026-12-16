// The Site workflow sets this to the latest release when it deploys; keep it empty here.
const publishedVersion = ''
const local = location.protocol === 'file:' || ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname)
const dmgVersion = publishedVersion || (local ? '0.3.8' : '')

if (/^\d+\.\d+\.\d+$/.test(dmgVersion)) {
  const file = `micwm-${dmgVersion}-arm64.dmg`
  const url = `https://github.com/micovi/micwm/releases/download/v${dmgVersion}/${file}`

  // Insert the release instructions before docs.js indexes the page for search.
  for (const element of document.querySelectorAll('[data-before-dmg]')) element.remove()
  for (const template of document.querySelectorAll('template[data-dmg]')) {
    template.replaceWith(template.content)
  }
  for (const label of document.querySelectorAll('[data-version]')) label.textContent = dmgVersion
  for (const name of document.querySelectorAll('[data-dmg-file]')) name.textContent = file
  for (const link of document.querySelectorAll('a[data-download]')) {
    if (publishedVersion) {
      link.href = url
      continue
    }

    // Keep preview clicks local, including when the link opens in another tab.
    let notice = document.querySelector('#install-hint')
    if (!notice) {
      notice = document.createElement('p')
      notice.id = 'download-preview'
      notice.setAttribute('role', 'status')
      notice.hidden = true
      link.closest('p').after(notice)
    }
    link.href = '#' + notice.id
    link.onclick = event => {
      event.preventDefault()
      notice.hidden = false
      notice.textContent = 'Local preview only. The DMG isn’t available yet.'
    }
  }
}
