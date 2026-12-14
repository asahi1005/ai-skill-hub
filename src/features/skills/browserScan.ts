import { isMap, parseDocument } from 'yaml'

export interface Skill {
  path: string
  name: string
  description: string
  compatibility: string
  source: string
  issues: string[]
  platforms?: string[]
}

const maxFileBytes = 1024 * 1024

export function parseSkill(path: string, source: string, expectedDirectory?: string | null): Skill {
  const [filename, parent] = path.split('/').reverse()
  const directory = expectedDirectory === undefined ? parent : expectedDirectory
  const skill: Skill = {
    path,
    name: directory ?? filename,
    description: '',
    compatibility: '',
    source,
    issues: filename === 'SKILL.md' ? [] : ['檔名應為 SKILL.md。'],
  }

  const lines = source.replace(/^\uFEFF/, '').split(/\r?\n/)
  const closing = lines.findIndex((line, index) => index > 0 && /^---[ \t]*$/.test(line))
  if (!/^---[ \t]*$/.test(lines[0]) || closing < 0) {
    skill.issues.push('找不到完整的 YAML 前置資料。')
    return skill
  }

  const document = parseDocument(lines.slice(1, closing).join('\n'))
  if (document.errors.length || !isMap(document.contents)) {
    skill.issues.push('YAML 前置資料無法解析為欄位。')
    return skill
  }

  const name = document.get('name')
  const description = document.get('description')
  const compatibility = document.get('compatibility')
  if (typeof name !== 'string' || !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(name) || name.length > 64) {
    skill.issues.push('name 須為 1–64 個小寫英數或單一連字號，且以英數開頭和結尾。')
  } else {
    skill.name = name
    if (directory && directory !== name) skill.issues.push('name 與上層資料夾名稱不符。')
  }

  if (typeof description !== 'string' || !description.trim() || description.length > 1024) {
    skill.issues.push('description 須為 1–1024 個字元的文字。')
  } else {
    skill.description = description.trim()
  }

  if (document.has('compatibility')) {
    if (typeof compatibility !== 'string' || !compatibility.trim() || compatibility.length > 500) {
      skill.issues.push('compatibility 須為 1–500 個字元的文字。')
    } else {
      skill.compatibility = compatibility.trim()
    }
  }

  return skill
}

export async function scanSkillFiles(files: Iterable<File>): Promise<Skill[]> {
  const skills: Skill[] = []
  for (const file of files) {
    if (file.name.toUpperCase() !== 'SKILL.MD') continue
    const path = file.webkitRelativePath || file.name
    try {
      if (file.size > maxFileBytes) throw new Error('檔案超過 1 MiB，已略過其內容。')
      skills.push(parseSkill(path, await file.text()))
    } catch (error) {
      skills.push({
        path,
        name: path.split('/').at(-2) ?? file.name,
        description: '',
        compatibility: '',
        source: '',
        issues: [file.size > maxFileBytes && error instanceof Error ? error.message : '無法讀取檔案。'],
      })
    }
  }
  return skills.sort((left, right) => left.name.localeCompare(right.name) || left.path.localeCompare(right.path))
}
