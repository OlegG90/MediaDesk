// Media Desk's tools for Pi. They do nothing themselves: each call goes to
// Media Desk over the pipe named in the environment, and Media Desk answers.
import net from 'node:net'

/** Sends one call and waits for its answer, each a line of JSON. */
function call(tool, args, signal) {
  return new Promise((resolve, reject) => {
    const socket = net.connect(process.env.MEDIADESK_PIPE)
    const stop = () => socket.destroy(new Error('stopped'))
    signal?.addEventListener('abort', stop, { once: true })
    let answer = ''
    socket.setEncoding('utf8')
    socket.on('connect', () => socket.write(JSON.stringify({ tool, args }) + '\n'))
    socket.on('data', (text) => {
      answer += text
      if (!answer.endsWith('\n')) return
      const { text: result, error } = JSON.parse(answer)
      if (error === undefined) resolve(result)
      else reject(new Error(error))
      socket.destroy()
    })
    socket.on('error', reject)
    socket.on('close', () => {
      signal?.removeEventListener('abort', stop)
      // Of no effect once there was an answer.
      reject(new Error('Media Desk did not answer'))
    })
  })
}

const string = (description) => ({ type: 'string', description })
const integer = (description) => ({ type: 'integer', description })
const object = (properties, required = []) => ({ type: 'object', properties, required })
const list = (items) => ({ type: 'array', items })

const TOOLS = [
  {
    name: 'mediadesk_selection',
    label: 'Selected files',
    description: 'Lists the files the user selected: an id, a relative path and the size of each, and the tags and length of music; and the databases, with what each is for, and whether the web can be searched.',
    parameters: object({}),
  },
  {
    name: 'mediadesk_lookup',
    label: 'Lookup',
    description:
      'Searches a database of films, series or music. A query gives candidates with their ids; an id gives the plot and the cast of a film or series, or all the tracks of an album. With a season it lists the episodes of that season too, of the best candidate or of the id.',
    parameters: object(
      {
        database: string('The name of the database, one of those in mediadesk_selection'),
        query: string('The title alone, without the year or the artist'),
        artist: string('The artist, for music'),
        id: string('The id of a candidate from an earlier answer, in place of the query'),
        year: integer('The year of the film, of the first season or of the album'),
        kind: { type: 'string', enum: ['film', 'series', 'album', 'track'] },
        season: integer('The season whose episodes are wanted'),
        language: string('The language of the titles, such as en-US or uk-UA; not every database has it'),
      },
      ['database'],
    ),
  },
  {
    name: 'mediadesk_web',
    label: 'Web search',
    description:
      'Searches the web: the last resort, for what mediadesk_lookup did not find or no database is for. Gives up to five pages, each with its title, address and a part of its text.',
    parameters: object({ query: string('A few words to search for, such as the title, the year and what is wanted') }, ['query']),
  },
  {
    name: 'mediadesk_propose',
    label: 'Propose names and tags',
    description:
      'Shows the user new names for the selected files, and new tags for music. The user decides; nothing is changed by this call. Put all the files in one call. A new call replaces the one before.',
    parameters: object(
      {
        changes: list(
          object(
            {
              id: integer('The id from mediadesk_selection'),
              name: string('The new file name with the same extension, without a folder; leave it out to keep the name'),
              tags: {
                ...object({
                  title: string('The title of the track'),
                  artist: string('The artist of the track'),
                  album: string('The title of the album'),
                  track: integer('The number of the track on its disc'),
                }),
                description: 'For music: the tags that are to change, the others left out. An empty text or a track 0 removes the tag',
              },
              why: string('The reason in a few words, such as the database and the title found'),
            },
            ['id'],
          ),
        ),
        skipped: list(object({ id: integer('The id from mediadesk_selection'), why: string('Why it stays as it is') }, ['id', 'why'])),
      },
      ['changes'],
    ),
  },
  {
    name: 'mediadesk_catalogs',
    label: 'Catalogs',
    description:
      'Lists the libraries of the services the user connected, such as Jellyfin: a number for each, its name and kind, what new files it is the main library for, and a few of its files as they are laid out. Also the templates for new folders.',
    parameters: object({}),
  },
  {
    name: 'mediadesk_find',
    label: 'Find in catalogs',
    description:
      'Looks in the libraries. With a query: the folders and files whose names have all its words, and films and series Jellyfin knows by such a title. With a library and a folder instead: what is in that folder.',
    parameters: object({
      query: string('A title or an artist, without the year'),
      kind: { type: 'string', enum: ['films', 'series', 'music'] },
      library: integer('The number from mediadesk_catalogs; only with a folder, without a query'),
      folder: string('A path found before, such as Condor (2018)/Season 01; empty for the whole library'),
    }),
  },
  {
    name: 'mediadesk_place',
    label: 'Propose places',
    description:
      'Shows the user where in the libraries the selected files would go. The user decides; nothing is moved by this call. Put all the files in one call. A new call replaces the one before.',
    parameters: object(
      {
        places: list(
          object(
            {
              id: integer('The id from mediadesk_selection'),
              library: integer('The number from mediadesk_catalogs'),
              folder: string('The folder below the library, such as Condor (2018)/Season 01. Those that are not there yet will be made; empty for the library itself'),
              already: { type: 'boolean', description: 'The library has this film, episode or track already' },
              why: string('The reason in a few words, such as: the series and the season are there already'),
            },
            ['id', 'library', 'folder', 'why'],
          ),
        ),
        skipped: list(object({ id: integer('The id from mediadesk_selection'), why: string('Why it gets no place') }, ['id', 'why'])),
      },
      ['places'],
    ),
  },
]

export default function (pi) {
  for (const tool of TOOLS) {
    pi.registerTool({
      ...tool,
      execute: async (_id, args, signal) => ({
        content: [{ type: 'text', text: await call(tool.name, args, signal) }],
        details: undefined,
      }),
    })
  }
}
