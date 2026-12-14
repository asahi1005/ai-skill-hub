import { lstat, open, readdir, realpath } from 'node:fs/promises'
import { homedir } from 'node:os'
import { isAbsolute, join, relative, resolve, sep } from 'node:path'

const maxFileBytes = 1024 * 1024

function skillRoots(home, codexHome) {
  const roots = [
    { directory: join(home, '.agents', 'skills'), label: '~/.agents/skills', platforms: ['Codex', 'Gemini CLI'] },
    { directory: join(home, '.codex', 'skills'), label: '~/.codex/skills', platforms: ['Codex'] },
    { directory: join(home, '.claude', 'skills'), label: '~/.claude/skills', platforms: ['Claude Code'] },
    { directory: join(home, '.gemini', 'skills'), label: '~/.gemini/skills', platforms: ['Gemini CLI'] },
  ]
  if (codexHome && resolve(codexHome) !== resolve(home, '.codex')) {
    roots.unshift({ directory: resolve(codexHome, 'skills'), label: '$CODEX_HOME/skills', platforms: ['Codex'] })
  }
  return roots.flatMap(root => root.platforms.length === 1 && root.platforms[0] === 'Codex'
    ? [root, { ...root, directory: join(root.directory, '.system'), label: root.label + '/.system' }]
    : [root])
}

async function readManifest(file, root) {
  const actual = await realpath(file)
  const inside = relative(root, actual)
  if (isAbsolute(inside) || inside === '..' || inside.startsWith('..' + sep)) return

  const stream = await open(actual, 'r')
  try {
    const stat = await stream.stat()
    if (!stat.isFile()) return
    if (stat.size > maxFileBytes) throw new Error('Skill manifest exceeds the size limit')
    const bytes = Buffer.alloc(stat.size + 1)
    let length = 0
    while (length < bytes.length) {
      const { bytesRead } = await stream.read(bytes, length, bytes.length - length)
      if (bytesRead === 0) break
      length += bytesRead
    }
    if (length > stat.size) throw new Error('Skill manifest changed during the scan')
    return { actual, markdown: bytes.subarray(0, length).toString('utf8') }
  } finally {
    await stream.close()
  }
}

export async function scanInstalledSkills({ home = homedir(), codexHome = process.env.CODEX_HOME } = {}) {
  const skills = []
  const notices = []
  const seen = new Set()
  for (const { directory, label, platforms } of skillRoots(home, codexHome)) {
    try {
      if (!(await lstat(directory)).isDirectory()) continue
      const root = await realpath(directory)
      const entries = await readdir(root, { withFileTypes: true })
      const folders = entries.filter(entry => entry.isDirectory() && !entry.name.startsWith('.')).map(entry => entry.name)
      for (const folder of ['', ...folders]) {
        const location = folder ? join(root, folder) : root
        const displayFolder = folder ? `${label}/${folder}` : label
        try {
          const files = folder ? await readdir(location, { withFileTypes: true }) : entries
          const manifest = files.find(entry => entry.name.toUpperCase() === 'SKILL.MD' && entry.isFile())
          if (!manifest) continue
          const result = await readManifest(join(location, manifest.name), root)
          if (!result) continue
          const key = JSON.stringify([result.actual, platforms])
          if (seen.has(key)) continue
          seen.add(key)
          skills.push({ path: `${displayFolder}/${manifest.name}`, platforms, markdown: result.markdown })
        } catch {
          notices.push(`無法讀取 ${displayFolder} 的 SKILL.md。`)
        }
      }
    } catch (error) {
      if (error.code !== 'ENOENT' && error.code !== 'ENOTDIR') notices.push(`無法掃描 ${label}。`)
    }
  }
  return { skills, notices }
}
