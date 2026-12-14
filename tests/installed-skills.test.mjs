import assert from 'node:assert/strict'
import { mkdtemp, mkdir, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'
import { scanInstalledSkills } from '../local/installedSkills.mjs'

test('scans known user locations and ignores unrelated paths and directory links', async t => {
  const home = await mkdtemp(join(tmpdir(), 'ai-skill-hub-'))
  t.after(() => rm(home, { recursive: true, force: true }))
  const manifests = [
    '.agents/skills/shared/SKILL.md',
    '.codex/skills/.system/builtin/SKILL.md',
    '.codex/skills/codex/SKILL.md',
    '.claude/skills/claude/SKILL.md',
    '.gemini/skills/gemini/SKILL.md',
    'custom-codex/skills/custom/SKILL.md',
    'elsewhere/private/SKILL.md',
  ]
  for (const name of manifests) {
    const file = join(home, name)
    await mkdir(dirname(file), { recursive: true })
    await writeFile(file, name)
  }
  await symlink(join(home, 'elsewhere', 'private'), join(home, '.agents', 'skills', 'linked'), 'junction')

  const result = await scanInstalledSkills({ home, codexHome: join(home, 'custom-codex') })
  assert.equal(result.skills.length, 6)
  assert.deepEqual(result.notices, [])
  const shared = result.skills.find(skill => skill.path === '~/.agents/skills/shared/SKILL.md')
  assert.deepEqual(shared.platforms, ['Codex', 'Gemini CLI'])
  assert.equal(shared.markdown, manifests[0])
  assert(result.skills.some(skill => skill.path === '$CODEX_HOME/skills/custom/SKILL.md'))
  assert(!result.skills.some(skill => /linked|private/.test(skill.path)))
})
