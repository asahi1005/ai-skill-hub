import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, type SkillOrganization } from './client'

export default function SkillFilters({ tags, tag, onTag }: {
  tags: string[]
  tag: string
  onTag: (tag: string) => void
}) {
  if (!tags.length) return null
  return (
    <div className="catalog-filters">
      <label>功能分類 <select value={tag} onChange={event => onTag(event.currentTarget.value)}>
        <option value="">所有分類</option>
        {tags.map(name => <option key={name.toLowerCase()} value={name.toLowerCase()}>{name}</option>)}
      </select></label>
    </div>
  )
}

export function SkillOrganizationForm({ skillId, data, onSaved }: {
  skillId: number
  data: SkillOrganization
  onSaved: (data: SkillOrganization) => void
}) {
  const [tags, setTags] = useState(data.tags.join(', '))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')

  useEffect(() => setTags(data.tags.join(', ')), [data])

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError('')
    setMessage('')
    setBusy(true)
    try {
      const labels = tags.split(/[,，]/u).map(value => value.trim()).filter(Boolean)
      const saved = await desktop.classify(skillId, { ...data, tags: labels })
      onSaved(saved)
      setMessage('已儲存分類。')
    } catch (error) {
      setError(desktopError(error, '無法儲存功能分類。'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="deployment" aria-labelledby="classification-title">
      <h5 id="classification-title">功能分類</h5>
      <form className="classification-form" onSubmit={event => void save(event)}>
        <label className="github-field">功能標籤（逗號分隔）
          <input value={tags} disabled={busy} placeholder="例如 文件整理、程式開發" onChange={event => {
            setTags(event.currentTarget.value)
            setMessage('')
          }} />
        </label>
        <div className="deployment-actions">
          <button className="button outline" type="submit" disabled={busy || tags === data.tags.join(', ')}>儲存分類</button>
        </div>
      </form>
      {message && <p className="notice" role="status">{message}</p>}
      {error && <p className="issues" role="alert">{error}</p>}
    </section>
  )
}
