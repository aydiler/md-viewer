import { expect, test } from 'claude-code/testing'

const REPLY = { plugin: 'md-links', surface: 'terminal', component: 'AssistantMessage' } as const
const DIRS = ['/work/docs', '/work/src/ui']
const FILES = ['/work/docs/notes.md', '/work/README.md', '/work/src/app.py', '/home/me/a b.md']

const host = (on: any, ran: string[][], supported = true) => {
  on('session.cwd', () => ({ value: '/work' }))
  on('env.get', () => ({ value: '/home/me' }))
  on('fs.stat', (_: unknown, e: any) => {
    const kind = DIRS.includes(e.path) ? 'dir' : FILES.includes(e.path) ? 'file' : undefined
    if (kind === undefined) throw new Error('missing')
    return { value: { kind, size: 1, mtimeMs: 0, isLink: false, version: 1 } }
  })
  on('process.run', (_: unknown, e: any) => {
    const isCheck = e.argv.length === 4
    if (!isCheck) ran.push(e.argv.slice(3))
    return { value: { exitCode: isCheck && !supported ? 1 : 0, stdout: '', stderr: '' } }
  })
}

const mount = ($: any, text: string) =>
  $.ui.mount({ ...REPLY, props: { text, isFirstOfReply: true } })

test('Markdown files and folders become links, anything else stays', async ($, on) => {
  host(on, [])
  const ui = await mount(
    $,
    'See `docs/notes.md:3`, [readme](README.md#top), docs/notes.md, `src/ui`, `src/app.py`, `gone.md`, `a/b` and `~/a b.md`.',
  )
  expect((await ui.find({ key: 'reply' }))?.props.text).toBe(
    'See [docs/notes.md:3](file:///work/docs/notes.md), [readme](file:///work/README.md), ' +
      '[docs/notes.md](file:///work/docs/notes.md), [src/ui](file:///work/src/ui), `src/app.py`, `gone.md`, `a/b` ' +
      'and [~/a b.md](file:///home/me/a%20b.md).',
  )
  await ui.unmount()
})

test('a code block and a web address are left alone', async ($, on) => {
  host(on, [])
  const text = '```\ncat docs/notes.md\n```\n[x](https://example.com/README.md) and `docs`'
  const ui = await mount($, text)
  expect(await ui.find({ key: 'reply' })).toBeUndefined()
  await ui.unmount()
})

test('a click opens the file in md-viewer', async ($, on) => {
  const ran: string[][] = []
  host(on, ran)
  const ui = await mount($, 'See `docs/notes.md`.')
  await ui.press({ key: 'reply', link: { href: 'file:///work/docs/notes.md' } })
  expect(ran).toEqual([['md-viewer', '/work/docs/notes.md']])
  await ui.unmount()
})

test('without md-viewer or off Linux the reply is not touched', async ($, on) => {
  host(on, [], false)
  const ui = await mount($, 'See `docs/notes.md`.')
  expect(await ui.find({ key: 'reply' })).toBeUndefined()
  await ui.unmount()
})
