// Builds Media Desk from this checkout and starts it on made-up files, away from
// the maintainer's settings, folders and running app. See SKILL.md beside this file.
//   node start.mjs <data folder> [--program mkvpropedit=<exe>]
import { execFileSync, execSync, spawn } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'

const root = fileURLToPath(new URL('../../../', import.meta.url))
// What reaches other computers, or keys that every copy of the app shares.
const OFF = ['web-search']

/** Says why the copy can't be started, and stops. */
function fail(message) {
  console.error(message)
  process.exit(1)
}

const { values, positionals } = parseArgs({ allowPositionals: true, options: { program: { type: 'string', multiple: true, default: [] } } })
const [folder] = positionals
if (!folder) fail('Usage: node start.mjs <data folder> [--program mkvpropedit=<exe>]')
const programs = Object.fromEntries(values.program.map((given) => {
  const at = given.indexOf('=')
  const path = resolve(given.slice(at + 1))
  if (at < 1 || !existsSync(path)) fail(`No program at ${given}: write it as mkvpropedit=<exe>`)
  return [given.slice(0, at), path]
}))

const dir = resolve(folder)
// The app keeps the settings of an exe in `target` elsewhere, and would not see the ones made here.
if (`${dir}${sep}`.toLowerCase().startsWith(join(root, 'target', sep).toLowerCase())) fail(`${dir} is a build folder: use one in the scratchpad`)
const file = join(dir, 'mediadesk.json')
// Marks a folder this script made, so it never takes one with real data.
const mark = join(dir, 'test-copy')
if (existsSync(dir) && readdirSync(dir).length && !existsSync(mark)) fail(`${dir} has files that this script didn't make: use another folder`)

// Read from the source, so that a service added later starts turned off too.
const services = join(root, 'apps/mediadesk/src/catalogs')
const catalogs = readdirSync(services).flatMap((name) => [...readFileSync(join(services, name), 'utf8').matchAll(/About \{\s*id: "([\w-]+)"/g)].map((match) => `catalog:${match[1]}`))
if (!catalogs.length) fail("Can't read the services in src/catalogs: have they changed?")

// Always built: `cargo test` leaves an exe without the page at the same place.
execSync('npm run build:web', { cwd: root, stdio: 'inherit' })
execSync('cargo build -p mediadesk --features tauri/custom-protocol', { cwd: root, stdio: 'inherit' })

mkdirSync(dir, { recursive: true })
writeFileSync(mark, '')
// The settings are beside the exe, so a copy of it has its own. Being a debug
// build, it also runs beside the installed app instead of handing over to it.
const exe = join(dir, 'mediadesk.exe')
try {
  copyFileSync(join(root, 'target/debug/mediadesk.exe'), exe)
} catch (error) {
  fail(`Can't replace ${exe}: ${error.message}\nIs this copy still running? Stop it first.`)
}

const media = join(dir, 'media')
if (!existsSync(media)) {
  // Renamed when all of it is there, so that a stopped start leaves no half of it.
  const making = join(dir, 'media-unfinished')
  rmSync(making, { recursive: true, force: true })
  makeMedia(making)
  renameSync(making, media)
}

const state = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { sources: [{ id: 's-1', path: media }] }
if (state.catalogs?.length) fail(`${file} has catalogs in it: use another folder`)
state.disabledModules = [...new Set([...(state.disabledModules ?? []), ...OFF, ...catalogs])]
state.programs = { ...state.programs, ...programs }
writeFileSync(file, JSON.stringify(state, null, 2))

const app = spawn(exe, [], { cwd: dir, detached: true, stdio: 'ignore' })
app.on('error', (error) => fail(`Can't start ${exe}: ${error.message}`))
app.on('exit', () => fail('The copy closed at once: another debug build is running and took the launch. Stop that one first.'))
setTimeout(() => {
  console.log(`Running, process ${app.pid}\nFiles: ${media}\nSettings: ${file}`)
  process.exit(0)
}, 3000)

/** Makes the videos, sound files and subtitles, all of them test pictures and tones. */
function makeMedia(to) {
  const ffmpeg = (path, ...args) => {
    const out = join(to, path)
    mkdirSync(dirname(out), { recursive: true })
    try {
      execFileSync('ffmpeg', ['-v', 'error', '-y', ...args, out], { stdio: ['ignore', 'inherit', 'inherit'] })
    } catch (error) {
      fail(`ffmpeg can't make ${path}: ${error.message}`)
    }
  }
  const picture = (size, seconds) => ['-f', 'lavfi', '-i', `testsrc2=s=${size}:r=25:d=${seconds}`]
  const tone = (hertz, seconds) => ['-f', 'lavfi', '-i', `sine=${hertz}:d=${seconds}`]
  const x264 = ['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p']
  const tags = (all) => Object.entries(all).flatMap(([name, value]) => ['-metadata', `${name}=${value}`])

  const srt = join(to, 'Films', 'Made.Up.Film.2021.uk.srt')
  mkdirSync(dirname(srt), { recursive: true })
  writeFileSync(srt, '1\n00:00:01,000 --> 00:00:08,000\nA made-up line\n')

  // Two sound tracks and subtitles, for Edit tracks.
  ffmpeg('Films/Made.Up.Film.2021.1080p.mkv', ...picture('1920x1080', 20), ...tone(440, 20), ...tone(660, 20), '-i', srt,
    '-map', '0', '-map', '1', '-map', '2', '-map', '3', ...x264, '-c:a', 'aac', '-c:s', 'srt',
    '-metadata:s:a:0', 'language=ukr', '-metadata:s:a:1', 'language=eng', '-metadata:s:s:0', 'language=ukr')
  // Long enough for the progress of Convert to be seen.
  ffmpeg('Films/Another.Film.2019.2160p.mp4', ...picture('3840x2160', 60), ...tone(330, 60), ...x264, '-crf', '36', '-c:a', 'aac')
  for (const episode of ['S01E01', 'S01E02', 'S02E01']) {
    ffmpeg(`Series/Made.Up.Show.${episode}.720p.mkv`, ...picture('1280x720', 5), ...tone(550, 5), ...x264, '-c:a', 'aac')
  }
  const album = { artist: 'Made-up Band', album: 'Test Tones' }
  ffmpeg('Music/01.flac', ...tone(262, 10), ...tags({ ...album, title: 'First Tone', track: 1 }))
  ffmpeg('Music/02.mp3', ...tone(294, 10), ...tags({ ...album, title: 'Second Tone', track: 2 }))
  ffmpeg('Music/Made-up Band - No Tags.mp3', ...tone(330, 10))
}
