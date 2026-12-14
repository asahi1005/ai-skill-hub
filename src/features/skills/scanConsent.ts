import { parseSkill, type Skill } from './browserScan'

export const scanLocations = [
  { platform: 'Codex', paths: '~/.codex/skills、~/.agents/skills、$CODEX_HOME/skills（若有設定）' },
  { platform: 'Claude Code', paths: '~/.claude/skills' },
  { platform: 'Gemini CLI', paths: '~/.gemini/skills、~/.agents/skills' },
]

export function canDetectSkills() {
  return document.querySelector('meta[name="skill-hub-local-scan"]')?.getAttribute('content') === 'enabled'
}

export async function scanAfterConsent(): Promise<{ skills: Skill[]; notices: string[] }> {
  const response = await fetch('/api/installed-skills', {
    method: 'POST',
    headers: { 'X-Skill-Hub-Scan': 'allow-once' },
  })
  if (!response.ok) throw new Error('本機掃描失敗')
  const result: { skills: { path: string; markdown: string; platforms: string[] }[]; notices: string[] } = await response.json()
  const skills = result.skills.map(({ path, markdown, platforms }) => ({ ...parseSkill(path, markdown), platforms }))
  skills.sort((left, right) => left.name.localeCompare(right.name) || left.path.localeCompare(right.path))
  return { skills, notices: result.notices }
}
