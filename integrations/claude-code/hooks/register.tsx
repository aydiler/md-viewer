import type { Register } from 'claude-code'

const VIEWER = 'md-viewer'
// Without these the links stay Claude Code's own, which open its file pane.
const CAN_LAUNCH = '[ "$(uname -s)" = Linux ] && command -v setsid && command -v "$0"'
// $0 is the viewer, $1 the file or folder. A folder without Markdown files goes to
// the file manager. Fully detached, so the click does not wait for the window to close.
const LAUNCH = `
if [ -d "$1" ] && [ -z "$(timeout 3 find -L "$1" -maxdepth 5 -name '.?*' ! -path "$1" -prune -o -type f \\( -iname '*.md' -o -iname '*.markdown' \\) -print -quit 2>/dev/null)" ]
then set -- xdg-open "$1"
else set -- "$0" "$1"
fi
command -v "$1" >/dev/null || { echo "$1"; exit 127; }
setsid -f "$@" </dev/null >/dev/null 2>&1`

const EXT = String.raw`\.(?:md|markdown)`
const IS_MARKDOWN = /\.(?:md|markdown)$/i
// Code fences stay as they are; then a Markdown link, inline code, a bare path.
const TOKENS = new RegExp(
  [
    String.raw`(\`\`\`[\s\S]*?(?:\`\`\`|$))`,
    String.raw`\[([^\]\n]+)\]\(<?((?!https?:|mailto:|#)[^)>\n]+)>?\)`,
    '`([^`\\n]+)`',
    String.raw`(?<![\w/.~\-:\[(])((?:~|\.{1,2})?/?[\w.\-]+(?:/[\w.\-]+)*${EXT})(?![\w/])`,
  ].join('|'),
  'g',
)

/** The path a token names, or undefined where it can be neither a Markdown file nor a folder. */
const candidate = (raw: string): string | undefined => {
  const path = raw.trim().replace(new RegExp(`(${EXT})[:#].*$`, 'i'), '$1')
  if (IS_MARKDOWN.test(path)) return path
  return /^[^\s*?{}$|;&<>"']*\/[^\s*?{}$|;&<>"']*$/.test(path) ? path : undefined
}

const absolute = (path: string, cwd: string, home: string) => {
  let p = path
  if (p.startsWith('file://')) p = decodeURIComponent(p.slice(7))
  if (p.startsWith('~/')) p = `${home}/${p.slice(2)}`
  if (!p.startsWith('/')) p = `${cwd}/${p}`
  const out: string[] = []
  for (const part of p.split('/')) {
    if (part === '..') out.pop()
    else if (part !== '' && part !== '.') out.push(part)
  }
  return `/${out.join('/')}`
}

const toHref = (path: string) =>
  `file://${path.split('/').map(encodeURIComponent).join('/')}`

export const register: Register = on => {
  // A reply is drawn again on every scroll; what was once found is not looked up again.
  const found = new Set<string>()
  let canLaunch: Promise<boolean> | undefined

  on('ui.render', { component: 'AssistantMessage' }, async ($, e, next) => {
    const { text } = e.props
    if (e.surface !== 'terminal' || !/\.(md|markdown)|[`(][^`)\n]*\//i.test(text)) return next(e)

    canLaunch ??= $.process.run(['sh', '-c', CAN_LAUNCH, VIEWER]).then(
      ({ exitCode }) => exitCode === 0,
      () => false,
    )
    if (!(await canLaunch)) return next(e)

    const cwd = await $.session.cwd()
    const home = (await $.env.get('HOME')) ?? ''
    const opens = async (path: string) => {
      if (found.has(path)) return true
      const stat = await $.fs.stat(path).catch(() => undefined)
      const isOurs = path !== '/' && (stat?.kind === 'dir' || (stat?.kind === 'file' && IS_MARKDOWN.test(path)))
      if (isOurs) found.add(path)
      return isOurs
    }

    const hrefs = new Map<string, string>()
    let out = ''
    let last = 0
    for (const m of text.matchAll(TOKENS)) {
      const raw = candidate(m[3] ?? m[4] ?? m[5] ?? '')
      if (raw === undefined) continue
      const path = absolute(raw, cwd, home)
      if (!(await opens(path))) continue
      const href = toHref(path)
      hrefs.set(href, path)
      out += `${text.slice(last, m.index)}[${m[2] ?? m[4] ?? m[5]}](${href})`
      last = m.index + m[0].length
    }
    if (hrefs.size === 0) return next(e)
    out += text.slice(last)

    const { Box, Markdown, Text } = $.ui.resolve(e)
    return (
      <Box flexDirection="row">
        <Text>{e.props.isFirstOfReply ? '● ' : '  '}</Text>
        <Box flexDirection="column" flexShrink={1}>
          <Markdown
            key="reply"
            text={out}
            pressableLinks={[...hrefs.keys()]}
            onLinkPress={async link => {
              const path = hrefs.get(link.href) ?? absolute(link.href, cwd, home)
              const { exitCode, stdout } = await $.process.run(['sh', '-c', LAUNCH, VIEWER, path])
              if (exitCode !== 0) $.ui.toast(`${stdout.trim() || VIEWER} was not found on the PATH`)
            }}
          />
        </Box>
      </Box>
    )
  })
}
