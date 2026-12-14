import assert from 'node:assert/strict'
import test from 'node:test'
import { parseSkill, scanSkillFiles } from '../src/features/skills/browserScan.ts'

test('reads BOM, CRLF, and a multiline YAML description', () => {
  const source = ['\uFEFF---', 'name: notes', 'description: >-', '  Line one', '  Line two', '---', '# Notes'].join('\r\n')
  const skill = parseSkill('skills/notes/SKILL.md', source)
  assert.equal(skill.description, 'Line one Line two')
  assert.deepEqual(skill.issues, [])
  assert.equal(skill.source, source)
})

test('keeps invalid files visible with their path and issues', () => {
  const invalid = parseSkill('skills/draft/SKILL.md', '---\nname: other-name\ndescription: true\n---\nBody')
  assert.equal(invalid.name, 'other-name')
  assert.equal(invalid.issues.length, 2)
  assert.match(parseSkill('draft/SKILL.md', '# No YAML').issues[0], /YAML/)
  assert.match(parseSkill('draft/SKILL.md', '---\nname: [\n---').issues[0], /YAML/)
})

test('scans nested skills and ignores other files', async () => {
  const nested = new File(['---\nname: nested\ndescription: Notes\n---'], 'SKILL.md')
  Object.defineProperty(nested, 'webkitRelativePath', { value: 'library/nested/SKILL.md' })
  const ignored = new File(['irrelevant'], 'notes.md')
  const oversized = new File([new Uint8Array(1024 * 1024 + 1)], 'SKILL.md')
  const scanned = await scanSkillFiles([nested, ignored, oversized])
  assert.equal(scanned.length, 2)
  assert.equal(scanned[0].path, 'library/nested/SKILL.md')
  assert.deepEqual(scanned[0].issues, [])
  assert.match(scanned[1].issues[0], /1 MiB/)
})
