const rawOrigin = 'https://raw.githubusercontent.com'
const maxBytes = 1024 * 1024

export class GitHubImportError extends Error {}

export function resolveGitHubManifest(input: string) {
  const invalid = () => new GitHubImportError('請貼上公開 GitHub 專案、Skill 資料夾或 SKILL.md 的連結。')
  const url = URL.parse(input.trim())
  if (!url || url.protocol !== 'https:' || url.username || url.password || url.port) throw invalid()
  let parts: string[]
  try {
    parts = url.pathname.replace(/^\/|\/$/g, '').split('/').map(decodeURIComponent)
  } catch {
    throw invalid()
  }
  if (parts.some(part => !part || part === '.' || part === '..' || /[\\/\u0000-\u001f\u007f]/u.test(part))) throw invalid()
  const [owner, repository, action, ...target] = parts
  if (!owner || !repository || !/^[\w.-]+$/.test(owner) || !/^[\w.-]+$/.test(repository)) throw invalid()

  let rawPath: string[]
  if (url.origin === rawOrigin && action && target.length) {
    rawPath = parts
  } else if (url.origin === 'https://github.com' && parts.length === 2) {
    rawPath = [owner, repository, 'HEAD', 'SKILL.md']
  } else if (url.origin === 'https://github.com' && target.length && (action === 'blob' || action === 'tree')) {
    rawPath = [owner, repository, ...target]
    if (action === 'tree') rawPath.push('SKILL.md')
    else if (target.length < 2) throw invalid()
  } else {
    throw invalid()
  }
  if (rawPath.at(-1)?.toUpperCase() !== 'SKILL.MD') throw invalid()

  return {
    url: rawOrigin + '/' + rawPath.map(encodeURIComponent).join('/'),
    path: rawPath.join('/'),
    directory: rawPath.length > 4 ? rawPath.at(-2) : null,
  }
}

export async function fetchGitHubManifest(input: string, fetchFile = fetch) {
  const manifest = resolveGitHubManifest(input)
  const response = await fetchFile(manifest.url, {
    credentials: 'omit',
    redirect: 'error',
    referrerPolicy: 'no-referrer',
    signal: AbortSignal.timeout(12_000),
  })
  if (!response.ok || !response.body) throw new GitHubImportError('找不到公開的 SKILL.md。請確認連結能直接開啟該文件。')
  if (Number(response.headers.get('content-length')) > maxBytes) {
    await response.body.cancel()
    throw new GitHubImportError('SKILL.md 超過 1 MiB，無法匯入。')
  }

  const reader = response.body.getReader()
  const decoder = new TextDecoder('utf-8')
  let size = 0
  let text = ''
  try {
    while (true) {
      const chunk = await reader.read()
      if (chunk.done) break
      size += chunk.value.byteLength
      if (size > maxBytes) {
        await reader.cancel()
        throw new GitHubImportError('SKILL.md 超過 1 MiB，無法匯入。')
      }
      text += decoder.decode(chunk.value, { stream: true })
    }
    text += decoder.decode()
  } finally {
    reader.releaseLock()
  }
  if (!text.trim()) throw new GitHubImportError('SKILL.md 是空的。')
  return { ...manifest, text }
}
