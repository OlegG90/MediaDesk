// Builds Media Desk from this checkout and starts it on made-up files, away from
// the maintainer's settings, folders and running app. See SKILL.md beside this file.
//   node start.mjs <data folder> [--program mkvpropedit=<exe>]
import { execFileSync, execSync, spawn } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { crc32 } from 'node:zlib'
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

// Read from the source, so that a service added later starts turned off too. One that
// is only a folder has no key to share, and can be tried on a made-up library.
const services = join(root, 'apps/mediadesk/src/catalogs')
const catalogs = readdirSync(services).flatMap((name) => [...readFileSync(join(services, name), 'utf8').matchAll(/About \{\s*id: "([\w-]+)"[^}]*\}/g)].filter(([about]) => !about.includes('is_folder: true')).map((match) => `catalog:${match[1]}`))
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
// Beside the media: it is added in Catalogs, and not as a folder.
const library = join(dir, 'Calibre library')
if (!existsSync(library)) {
  const making = join(dir, 'library-unfinished')
  rmSync(making, { recursive: true, force: true })
  await makeLibrary(making)
  renameSync(making, library)
}

const state = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : { sources: [{ id: 's-1', path: media }] }
if (state.catalogs?.some(({ books }) => !books)) fail(`${file} has catalogs in it: use another folder`)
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

/** Makes the videos, sound files, subtitles and books, all of them test pictures and tones. */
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
  makeBooks(join(to, 'Books'))
}

/** Makes a Calibre library with one finding of each kind, as far as the check goes. */
async function makeLibrary(to) {
  const { DatabaseSync } = await import('node:sqlite')
  const write = (path, text) => {
    mkdirSync(dirname(join(to, path)), { recursive: true })
    writeFileSync(join(to, path), text)
  }
  const words = Array.from({ length: 60 }, (_, at) => `word ${at}`).join(' ')
  const fb2 = (title, author) =>
    `<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><author><nickname>${author}</nickname></author><book-title>${title}</book-title><lang>en</lang></title-info></description><body><section><p>${title} ${words}</p></section></body></FictionBook>`
  mkdirSync(to, { recursive: true })
  const db = new DatabaseSync(join(to, 'metadata.db'))
  db.exec(`CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT, path TEXT, uuid TEXT, last_modified TEXT);
    CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT UNIQUE);
    CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER, author INTEGER);
    CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER, format TEXT, name TEXT);
    CREATE TABLE library_id (id INTEGER PRIMARY KEY, uuid TEXT);
    INSERT INTO library_id (uuid) VALUES ('00000000-aaaa-4bbb-8ccc-00000000cafe')`)
  const book = (id, title, author, formats) => {
    const [folder, name] = [`${author}/${title} (${id})`, `${title} - ${author}`]
    db.prepare('INSERT INTO books VALUES (?, ?, ?, ?, ?)').run(id, title, folder, `book-${id}`, '2026-01-01 00:00:00+00:00')
    db.prepare('INSERT OR IGNORE INTO authors (name) VALUES (?)').run(author)
    db.prepare('INSERT INTO books_authors_link (book, author) SELECT ?, id FROM authors WHERE name = ?').run(id, author)
    for (const [format, text] of Object.entries(formats)) {
      db.prepare('INSERT INTO data (book, format, name) VALUES (?, ?, ?)').run(id, format, name)
      if (text !== null) write(`${folder}/${name}.${format.toLowerCase()}`, text)
    }
    write(`${folder}/cover.jpg`, 'a cover')
    return folder
  }
  book(1, 'Fine', 'Marko Made-Up', { FB2: fb2('Fine', 'Marko Made-Up'), PDF: 'a made-up PDF' })
  book(2, 'One format gone', 'Marko Made-Up', { FB2: fb2('One format gone', 'Marko Made-Up'), EPUB: null })
  book(3, 'Broken', 'Iryna Sample', { EPUB: 'not a zip', PDF: '' })
  book(4, 'Another name', 'Iryna Sample', { FB2: fb2('Some name', 'Unknown') })
  book(5, 'The same PDF', 'Iryna Sample', { PDF: 'a made-up PDF' })
  const folder = book(6, 'Степова зоря', 'Олена Вигадана', { FB2: fb2('Степова зоря', 'Олена Вигадана') })
  write(`${folder}/copy.fb2`, fb2('Степова зоря', 'Олена Вигадана'))
  write(`${folder}/reworked.fb2`, `${fb2('Степова зоря', 'Олена Вигадана')}\n`)
  write(`${folder}/only here.txt`, 'a made-up text')
  write(`${folder}/Степова зоря.sync-conflict-20260101-101010-ABCDEFG.fb2`, 'a conflict copy')
  write('Nobody/Left behind (77)/cover.jpg', 'a cover')
  // What can be put right.
  // The smallest grey picture.
  const jpeg = Buffer.from(
    '/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AVN//2Q==',
    'base64',
  )
  const fine = fb2('Pictures', 'Jan Sample')
  const pictures = book(7, 'Pictures', 'Jan Sample', {
    FB2: fine.replace('<lang>', '<coverpage><image href="#cover.jpg"/></coverpage><lang>').replace('<section>', '<section><image href="#map.png"/>'),
  })
  writeFileSync(join(to, pictures, 'cover.jpg'), jpeg)
  book(8, 'A name with more', 'Jan M. Sample', { FB2: fb2('A name with more', 'Jan Sample') })
  book(9, 'No title', 'Jan Sample', { FB2: fb2('', 'Jan Sample') })
  book(10, 'No identifier', 'Jan Sample', { EPUB: noIdentifier('No identifier', 'Jan Sample', words) })
  write('Jan Sample/No title (9)/No title - Jan Sample.sync-conflict-20260101-101010-ABCDEFG.fb2', fb2('', 'Jan Sample'))
  write('Jan Sample/No title (9)/~syncthing~cover.jpg.tmp', 'a co')
  db.close()
}

/** An EPUB that says everything but what it is told apart by. */
function noIdentifier(title, author, words) {
  return zip([
    ['mimetype', 'application/epub+zip'],
    ['META-INF/container.xml', '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>'],
    ['content.opf', `<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>${title}</dc:title><dc:creator>${author}</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>`],
    ['a.xhtml', `<html xmlns="http://www.w3.org/1999/xhtml"><head><title>${title}</title></head><body><p>${words}</p></body></html>`],
  ])
}

/** Makes books with something wrong in most of them, for Check books. */
function makeBooks(to) {
  mkdirSync(to, { recursive: true })
  const type = ['mimetype', 'application/epub+zip']
  const container = ['META-INF/container.xml', '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>']
  const page = ['one.xhtml', '<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>A made-up&nbsp;text.</p></body></html>']
  const title = '<dc:title>River Stones</dc:title>'
  const id = '<dc:identifier id="uid">urn:made-up:1</dc:identifier>'
  const opf = (tags) => ['content.opf', `<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    ${tags}
    <dc:creator>Marko Made-Up</dc:creator>
    <dc:language>en</dc:language>
    <dc:description>Letters from a town by a lake.</dc:description>
  </metadata>
  <manifest><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/></manifest>
  <spine><itemref idref="one"/></spine>
</package>`]
  const fb2 = (tags, notes) => `<?xml version="1.0" encoding="UTF-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><genre>sf</genre>
<author><first-name>Олена</first-name><last-name>Вигадана</last-name></author>${tags}<lang>uk</lang></title-info></description>
<body><section><p>Вигаданий текст.</p></section></body><body name="notes">${notes}</body></FictionBook>`
  const epub = (name, ...files) => writeFileSync(join(to, name), zip(files))

  epub('Fine.epub', type, container, opf(id + title), page)
  epub('Type not first, no identifier.epub', container, opf(title), page, type)
  epub('No container, a chapter missing.epub', type, opf(id + title))
  epub('No title.epub', type, container, opf(id), page)
  const section = '<section><p>Примітка.</p></section>'
  writeFileSync(join(to, 'Без назви.fb2'), fb2('', section))
  writeFileSync(join(to, 'Old Maps.fb2.zip'), zip([['Old Maps.fb2', fb2('<book-title>Old Maps</book-title>', '<p>x</p>')]]))
}

/** A zip with the files as they are, none of them compressed. */
function zip(files) {
  const [parts, list] = [[], []]
  let at = 0
  for (const [name, text] of files) {
    const [title, bytes] = [Buffer.from(name), Buffer.from(text)]
    // The version, UTF-8 names, no compression, midnight of 2026-01-01.
    const head = Buffer.alloc(26)
    for (const [value, place] of [[20, 0], [0x800, 2], [0x5c21, 8], [title.length, 22]]) head.writeUInt16LE(value, place)
    for (const [value, place] of [[crc32(bytes), 10], [bytes.length, 14], [bytes.length, 18]]) head.writeUInt32LE(value, place)
    const place = Buffer.alloc(14)
    place.writeUInt32LE(at, 10)
    parts.push(Buffer.from('PK\x03\x04'), head, title, bytes)
    list.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), head, place, title)
    at += 30 + title.length + bytes.length
  }
  const end = Buffer.alloc(18)
  end.writeUInt16LE(files.length, 4)
  end.writeUInt16LE(files.length, 6)
  end.writeUInt32LE(Buffer.concat(list).length, 8)
  end.writeUInt32LE(at, 12)
  return Buffer.concat([...parts, ...list, Buffer.from('PK\x05\x06'), end])
}
