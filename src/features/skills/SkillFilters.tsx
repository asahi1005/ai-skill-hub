import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, type DependencyIssue, type SkillOrganization } from './client'

export default function SkillFilters({ tags, tag, onTag, favorite, onFavorite }: {
  tags: string[]
  tag: string
  onTag: (tag: string) => void
  favorite: boolean
  onFavorite: (favorite: boolean) => void
}) {
  return (
    <div className="catalog-filters">
      <label><input type="checkbox" checked={favorite} onChange={event => onFavorite(event.currentTarget.checked)} /> 只看收藏</label>
      <label>標籤 <select value={tag} onChange={event => onTag(event.currentTarget.value)}>
        <option value="">所有標籤</option>
        {tags.map(name => <option key={name.toLowerCase()} value={name.toLowerCase()}>{name}</option>)}
      </select></label>
    </div>
  )
}

const issueLabels = { missing: '缺少 Skill', ambiguous: '名稱重複', cycle: '循環依賴' } as const
const splitList = (text: string) => text.split(/[,，]/u).map(value => value.trim()).filter(Boolean)

export function SkillOrganizationForm({ skillId, data, onSaved }: {
  skillId: number
  data: SkillOrganization
  onSaved: (data: SkillOrganization) => void
}) {
  const [favorite, setFavorite] = useState(data.favorite)
  const [tags, setTags] = useState(data.tags.join(', '))
  const [requirements, setRequirements] = useState(data.requirements.join(', '))
  const [report, setReport] = useState<DependencyIssue[]>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')

  useEffect(() => {
    setFavorite(data.favorite)
    setTags(data.tags.join(', '))
    setRequirements(data.requirements.join(', '))
    setReport(undefined)
  }, [data])

  async function perform(task: () => Promise<void>) {
    setError('')
    setMessage('')
    setBusy(true)
    try { await task() } catch (error) { setError(desktopError(error, '無法更新 Skill 分類或依賴。')) } finally { setBusy(false) }
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    void perform(async () => {
      const saved = await desktop.classify(skillId, { revision: data.revision, favorite, tags: splitList(tags), requirements: splitList(requirements) })
      setTags(saved.tags.join(', '))
      setRequirements(saved.requirements.join(', '))
      setReport(undefined)
      setMessage('已儲存分類。')
      onSaved(saved)
    })
  }

  return (
    <section className="deployment" aria-labelledby="classification-title">
      <h5 id="classification-title">分類與依賴</h5>
      <form className="classification-form" onSubmit={save}>
        <label><input type="checkbox" checked={favorite} disabled={busy} onChange={event => setFavorite(event.currentTarget.checked)} /> 收藏此 Skill</label>
        <label className="github-field">標籤（逗號分隔）
          <input value={tags} disabled={busy} onChange={event => setTags(event.currentTarget.value)} />
        </label>
        <label className="github-field">依賴的 Skill 名稱（逗號分隔）
          <input value={requirements} disabled={busy} onChange={event => setRequirements(event.currentTarget.value)} />
        </label>
        <div className="deployment-actions">
          <button className="button outline" type="submit" disabled={busy}>儲存分類</button>
          <button className="button outline" type="button" disabled={busy || requirements !== data.requirements.join(', ')} onClick={() => void perform(async () => setReport(await desktop.dependencies(skillId)))}>檢查依賴</button>
        </div>
      </form>
      {message && <p className="notice" role="status">{message}</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {report && (report.length ? (
        <ul className="issues" aria-label="依賴問題">
          {report.map((issue, index) => <li key={index}>{issueLabels[issue.kind]}　{issue.path.join(' → ')}</li>)}
        </ul>
      ) : <p className="notice" role="status">匯入庫中的已設定依賴齊全。</p>)}
    </section>
  )
}
