import { parseSkill } from './browserScan'

const files = [
  ['weekly-digest', [
    '---',
    'name: weekly-digest',
    'description: 將專案更新整理為可分享的週報，適合團隊例會前使用。',
    '---',
    '',
    '# 產出專案週報',
    '',
    '1. 收集本週已完成的工作和仍在進行的事項。',
    '2. 列出需要決策的問題與對應負責人。',
    '3. 以繁體中文撰寫摘要。',
  ].join('\n')],
  ['meeting-notes', [
    '---',
    'name: meeting-notes',
    'description: 將會議逐字稿整理成決議、待辦及後續追蹤項目。',
    '---',
    '',
    '# 整理會議紀錄',
    '',
    '依序整理討論重點、決議、待辦事項及負責人。',
  ].join('\n')],
  ['draft-checklist', [
    '---',
    'name: draft-checklist',
    '---',
    '',
    '# 待補資料的檢查清單範例',
    '',
    '這份 SKILL.md 缺少 description，供測試格式提示。',
  ].join('\n')],
]

export const exampleSkills = files.map(([name, source]) => parseSkill(`examples/${name}/SKILL.md`, source))
