// Checks every href in dist/ against the built pages, anchors and assets.
import { readFileSync, existsSync, readdirSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

const walk = (d) =>
  readdirSync(d).flatMap((f) => {
    const x = join(d, f)
    return statSync(x).isDirectory() ? walk(x) : [x]
  })

const html = walk('dist').filter((f) => f.endsWith('.html'))
const urlOf = (f) => '/' + relative('dist', f).replace(/index\.html$/, '').replace(/\.html$/, '')
const pages = new Set(html.map(urlOf))
const anchors = new Set()
for (const f of html) {
  for (const m of readFileSync(f, 'utf8').matchAll(/id="([^"]+)"/g)) anchors.add(urlOf(f) + '#' + m[1])
}

let bad = 0
for (const f of html) {
  const from = urlOf(f)
  for (const m of readFileSync(f, 'utf8').matchAll(/href="(\/[^"]*)"/g)) {
    const href = m[1]
    if (/\.[a-z0-9]+$/i.test(href)) {
      if (!existsSync('dist' + href)) (bad++, console.log('missing asset', from, '->', href))
      continue
    }
    const [path, frag] = href.split('#')
    const target = path.endsWith('/') ? path : path + '/'
    if (!pages.has(target)) (bad++, console.log('missing page', from, '->', path))
    else if (frag && !anchors.has(target + '#' + frag)) (bad++, console.log('missing anchor', from, '->', href))
  }
}
console.log(bad ? `${bad} broken` : `all links + anchors ok, ${pages.size} pages`)
