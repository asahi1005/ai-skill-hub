import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { pathToFileURL } from 'node:url'
import { scanInstalledSkills } from './installedSkills.mjs'

const host = '127.0.0.1'
const port = 4174

export function createLocalServer(html, scan = scanInstalledSkills) {
  const page = html.replace('</head>', '<meta name="skill-hub-local-scan" content="enabled"></head>')
  const server = createServer(async (request, response) => {
    const authority = `${host}:${server.address().port}`
    const sameHost = request.headers.host === authority
    response.setHeader('Cache-Control', 'no-store')
    response.setHeader('X-Content-Type-Options', 'nosniff')
    response.setHeader('Cross-Origin-Resource-Policy', 'same-origin')
    response.setHeader('Content-Security-Policy', "default-src 'none'; connect-src 'self' https://raw.githubusercontent.com; script-src 'unsafe-inline'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'")
    if (!sameHost) {
      response.writeHead(403).end()
      return
    }
    if (request.method === 'GET' && request.url === '/') {
      response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(page)
      return
    }
    if (request.url !== '/api/installed-skills') {
      response.writeHead(404).end()
      return
    }
    if (request.method !== 'POST') {
      response.writeHead(405, { Allow: 'POST' }).end()
      return
    }
    if (request.headers.origin !== `http://${authority}`
        || request.headers['sec-fetch-site'] !== 'same-origin'
        || request.headers['x-skill-hub-scan'] !== 'allow-once') {
      response.writeHead(403).end()
      return
    }
    try {
      const result = await scan()
      response.writeHead(200, { 'Content-Type': 'application/json; charset=utf-8' }).end(JSON.stringify(result))
    } catch {
      response.writeHead(500).end()
    }
  })
  return server
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const html = await readFile(new URL('../dist-offline/index.html', import.meta.url), 'utf8')
    createLocalServer(html).listen(port, host, () => console.log(`AI Skill Hub http://${host}:${port}/`))
  } catch (error) {
    console.error(error.code === 'ENOENT' ? '請先執行 pnpm build:offline。' : error.message)
    process.exitCode = 1
  }
}
