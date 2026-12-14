import assert from 'node:assert/strict'
import test from 'node:test'
import { fetchGitHubManifest, resolveGitHubManifest } from '../src/features/skills/githubImport.ts'

test('normalizes public GitHub repos, folders and manifests to the raw file URL', () => {
  assert.equal(resolveGitHubManifest('https://github.com/team/tools/').url,
    'https://raw.githubusercontent.com/team/tools/HEAD/SKILL.md')
  const folder = resolveGitHubManifest('https://github.com/team/tools/tree/main/notes%20skill')
  assert.equal(folder.url, 'https://raw.githubusercontent.com/team/tools/main/notes%20skill/SKILL.md')
  assert.equal(folder.directory, 'notes skill')
  assert.equal(resolveGitHubManifest('https://github.com/team/tools/blob/main/SKILL.md?plain=1#L4').directory, null)
  assert.equal(resolveGitHubManifest('https://raw.githubusercontent.com/team/tools/main/notes/SKILL.md').url,
    'https://raw.githubusercontent.com/team/tools/main/notes/SKILL.md')
})

test('rejects other origins, credentials, malformed URLs and paths to other files', () => {
  for (const input of [
    'https://github.com.example.org/team/tools',
    'http://github.com/team/tools',
    'https://user:password@github.com/team/tools',
    'https://github.com/team/tools/blob/main/script.sh',
    'https://github.com/team/tools/blob/main/%2fSKILL.md',
    'https://github.com/team/tools/blob/main/%ZZ/SKILL.md',
  ]) assert.throws(() => resolveGitHubManifest(input), /公開 GitHub/)
})

test('downloads only the bounded manifest without credentials or redirects', async () => {
  const input = 'https://github.com/team/tools/blob/main/notes/SKILL.md'
  const result = await fetchGitHubManifest(input, async (url, options) => {
    assert.equal(url, 'https://raw.githubusercontent.com/team/tools/main/notes/SKILL.md')
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    const stream = new ReadableStream({ start(controller) {
      const utf8 = new TextEncoder().encode('筆記')
      controller.enqueue(utf8.slice(0, 1))
      controller.enqueue(utf8.slice(1))
      controller.close()
    } })
    return new Response(stream)
  })
  assert.equal(result.text, '筆記')
  await assert.rejects(fetchGitHubManifest(input, async () => new Response(new Uint8Array(1024 * 1024 + 1))), /1 MiB/)
  await assert.rejects(fetchGitHubManifest(input, async () => new Response(null, { status: 404 })), /找不到/)
})
