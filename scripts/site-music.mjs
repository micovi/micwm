// One paid ElevenLabs Music v2 generation via fal. Requires Node 20+ and ffmpeg.
// node scripts/site-music.mjs [1Password-item-id]  (or use FAL_KEY)
import { execFileSync } from 'node:child_process'
import { mkdtempSync, renameSync, rmSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { join } from 'node:path'

const site = fileURLToPath(new URL('../site/', import.meta.url))

function credentials() {
  if (process.env.FAL_KEY) return process.env.FAL_KEY
  const id = process.argv[2]
  if (!id || !/^[a-z0-9]{26}$/i.test(id)) {
    throw Error('Set FAL_KEY or pass a 1Password item ID. Never pass an API key on the command line.')
  }
  const item = execFileSync('op', ['item', 'get', id, '--format=json'], { encoding: 'utf8' })
  const field = JSON.parse(item).fields.find(f =>
    /^(fal[ _-]?)?(api[ _-]?)?(key|token|password|credential)$/i.test(f.label) &&
    /^[a-f0-9-]+:[a-f0-9]+$/i.test(f.value))
  if (!field) throw Error('No fal API key field found. Use FAL_KEY instead.')
  return field.value
}

async function generate() {
  const request = await fetch('https://fal.run/elevenlabs/music/v2', {
    method: 'POST',
    redirect: 'error',
    headers: { Authorization: 'Key ' + credentials(), 'Content-Type': 'application/json' },
    body: JSON.stringify({
      prompt: 'A tiny cottage in the Carpathians, golden daylight slipping into a starry evening. ' +
        'Peaceful, spacious instrumental game score for a cozy pixel landscape. Intimate felt piano ' +
        'plays a delicate four-note folk motif, answered quietly by fingerpicked nylon strings. ' +
        'Warm sustained harmonics and a hint of breeze in the grass, soft stereo room. D major, ' +
        'gentle 3/4 at 60 bpm. Continuous loop, opening and closing bars on the same D add9 chord. ' +
        'Keep the dynamics very soft and even. No drums, vocals, buildup, intro or fade out.',
      force_instrumental: true,
      music_length_ms: 54000,
      output_format: 'mp3_44100_128'
    }),
    signal: AbortSignal.timeout(240000)
  })
  if (!request.ok) throw Error('fal generation failed (HTTP ' + request.status + ')')
  const { audio } = await request.json()
  const url = new URL(audio.url)
  if (url.protocol !== 'https:') throw Error('Expected an HTTPS audio file')
  const response = await fetch(url, { signal: AbortSignal.timeout(60000) })
  if (!response.ok) throw Error('Unable to download audio (HTTP ' + response.status + ')')
  return Buffer.from(await response.arrayBuffer())
}

// Put the crossfade in the middle so the file boundary joins adjacent samples.
const filters = [
  '[0:a]loudnorm=I=-25:TP=-3:LRA=7,aresample=44100,asplit[a][b]',
  '[a]atrim=start=27:end=52.5,asetpts=PTS-STARTPTS[end]',
  '[b]atrim=start=1.5:end=27,asetpts=PTS-STARTPTS[start]',
  '[end][start]acrossfade=d=3:c1=qsin:c2=qsin'
].join(';')

const temp = mkdtempSync(join(site, '.music-'))
try {
  const file = join(temp, 'loop.mp3')
  execFileSync('ffmpeg', ['-version'])
  execFileSync('ffprobe', ['-version'])
  const input = await generate()
  execFileSync('ffmpeg', ['-v', 'error', '-f', 'mp3', '-i', 'pipe:0', '-filter_complex', filters,
    '-ar', '44100', '-c:a', 'libmp3lame', '-b:a', '112k', file], { input })
  const duration = Number(execFileSync('ffprobe', ['-v', 'error', '-show_entries', 'format=duration',
    '-of', 'csv=p=0', file]))
  if (!(duration >= 47.9 && duration < 48.1)) throw Error('Unexpected track length. Kept the previous loop.')
  renameSync(file, join(site, 'valley.mp3'))
  console.log('Updated site/valley.mp3. Reload the page to hear the new track.')
} catch (error) {
  console.error(error.message)
  process.exitCode = 1
} finally {
  rmSync(temp, { recursive: true, force: true })
}
