import assert from 'node:assert/strict'
import { request } from 'node:http'
import test from 'node:test'
import { createLocalServer } from '../local/server.mjs'

test('loads the page without scanning and gates scanning on a same-origin consent request', async t => {
  const html = '<!doctype html><head></head><h1>AI Skill Hub</h1>'
  let scans = 0
  const server = createLocalServer(html, async () => {
    scans++
    return { skills: [], notices: [] }
  })
  await new Promise((resolve, reject) => {
    server.once('error', reject)
    server.listen(0, '127.0.0.1', resolve)
  })
  t.after(() => new Promise(resolve => server.close(resolve)))
  const { port } = server.address()
  const url = `http://127.0.0.1:${port}/`
  const page = await fetch(url)
  assert.equal(page.status, 200)
  assert.match(await page.text(), /name="skill-hub-local-scan"/)
  const api = url + 'api/installed-skills'
  const headers = { Origin: new URL(url).origin, 'Sec-Fetch-Site': 'same-origin' }
  assert.equal((await fetch(api)).status, 405)
  assert.equal((await fetch(api, { method: 'POST', headers })).status, 403)
  const consent = { ...headers, 'X-Skill-Hub-Scan': 'allow-once' }
  for (const testHeaders of [
    { ...consent, Origin: 'https://example.org' },
    { ...consent, 'Sec-Fetch-Site': 'same-site' },
    { 'X-Skill-Hub-Scan': 'allow-once' },
  ]) {
    assert.equal((await fetch(api, { method: 'POST', headers: testHeaders })).status, 403)
  }
  const foreignHost = await new Promise((resolve, reject) => {
    const req = request(url, { headers: { Host: 'external.test' } }, res => {
      res.resume()
      resolve(res.statusCode)
    })
    req.on('error', reject)
    req.end()
  })
  assert.equal(foreignHost, 403)
  assert.equal(scans, 0)
  const accepted = await fetch(api, { method: 'POST', headers: consent })
  assert.deepEqual(await accepted.json(), { skills: [], notices: [] })
  assert.equal(scans, 1)
})
