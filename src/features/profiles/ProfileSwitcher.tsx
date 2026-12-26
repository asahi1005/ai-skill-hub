import { useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, platformNames } from '../skills/client'
import type { DesktopSkill, Platform, ProfileSelection, ProfileSkill, WorkProfile } from '../skills/client'

const targetStatus = { ready: '準備安裝', current: '已安裝同版本', installed: '已安裝', disabled: '已停用', conflict: '有衝突', blocked: '無法安裝' } as const

function emptySelection(): ProfileSelection {
  return { skillIds: [], platforms: [], scope: 'user', workspace: null }
}

function toggle<T>(items: T[], item: T, checked: boolean): T[] {
  return checked ? [...items, item] : items.filter(value => value !== item)
}

export default function ProfileSwitcher({ onApplied }: { onApplied: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [profiles, setProfiles] = useState<WorkProfile[]>([])
  const [lastApplied, setLastApplied] = useState<number | null>(null)
  const [library, setLibrary] = useState<DesktopSkill[]>([])
  const [archived, setArchived] = useState<DesktopSkill[]>([])
  const [profile, setProfile] = useState<WorkProfile>()
  const [name, setName] = useState('')
  const [selection, setSelection] = useState<ProfileSelection>(emptySelection)
  const [dirty, setDirty] = useState(true)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const [preview, setPreview] = useState<{ previewId: string; skills: ProfileSkill[] }>()
  const [result, setResult] = useState<ProfileSkill[]>()

  function resetFeedback() {
    setPreview(undefined)
    setResult(undefined)
    setError('')
    setMessage('')
  }

  function choose(next?: WorkProfile) {
    setProfile(next)
    setName(next?.name ?? '')
    setSelection(next?.selection ?? emptySelection())
    setDirty(!next)
    resetFeedback()
  }

  function change(next: ProfileSelection) {
    setSelection(next)
    setDirty(true)
    resetFeedback()
  }

  async function perform(task: () => Promise<void>, fallback: string) {
    setBusy(true)
    setError('')
    setMessage('')
    try { await task() } catch (error) { setError(desktopError(error, fallback)) } finally { setBusy(false) }
  }

  async function reload() {
    const [saved, imported, removed] = await Promise.all([desktop.profiles(), desktop.library(), desktop.library(true)])
    setProfiles(saved.profiles)
    setLastApplied(saved.lastApplied)
    setLibrary(imported)
    setArchived(removed)
    choose(saved.profiles.find(item => item.id === profile?.id) ?? saved.profiles[0])
  }

  function open() {
    dialog.current?.showModal()
    void perform(reload, '無法讀取情境設定。')
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    void perform(async () => {
      const next = await desktop.saveProfile({ id: profile?.id, revision: profile?.revision, name, selection })
      choose(next)
      setProfiles(current => [...current.filter(item => item.id !== next.id), next].sort((a, b) => a.name.localeCompare(b.name)))
      if (lastApplied === next.id) setLastApplied(null)
      setMessage('已儲存情境。')
    }, '無法儲存情境。')
  }

  function previewSelection() {
    if (!profile || dirty) return
    resetFeedback()
    void perform(async () => setPreview(await desktop.previewProfile(profile.id, profile.revision)), '無法預覽情境。')
  }

  function apply() {
    if (!preview || !profile || dirty) return
    const previewId = preview.previewId
    setResult(undefined)
    setPreview(undefined)
    void perform(async () => {
      const applied = await desktop.applyProfile(previewId)
      setResult(applied.skills)
      onApplied()
      if (applied.recorded) setLastApplied(profile.id)
      setMessage(applied.recorded ? '已套用情境。' : '已處理可部署的項目，請查看結果。')
    }, '無法套用情境。')
  }

  const rows = result ?? preview?.skills
  const canApply = preview?.skills.some(skill => skill.targets.some(target => target.status === 'ready'))
    || preview?.skills.every(skill => !skill.issue && skill.targets.length > 0 && skill.targets.every(target => target.status === 'current'))

  return (
    <>
      <button className="button subtle" type="button" onClick={open}>情境設定</button>
      <dialog ref={dialog} className="panel permission-dialog profile-dialog" aria-labelledby="profile-title" onCancel={event => { if (busy) event.preventDefault() }}>
        <h2 id="profile-title">情境設定</h2>
        <p>保存一組 Skill 和部署目標，確認預覽後可一起套用。</p>
        {lastApplied !== null && <p>上次成功套用　{profiles.find(item => item.id === lastApplied)?.name}</p>}
        <form className="classification-form" onSubmit={save}>
          <label className="profile-picker">已儲存情境
            <select value={profile?.id ?? ''} disabled={busy} onChange={event => choose(profiles.find(item => item.id === Number(event.currentTarget.value)))}>
              <option value="">新增情境</option>
              {profiles.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}
            </select>
          </label>
          <label className="github-field">情境名稱<input required maxLength={64} value={name} disabled={busy} onChange={event => { setName(event.currentTarget.value); setDirty(true); resetFeedback() }} /></label>
          <fieldset className="sync-platforms profile-platforms" disabled={busy}>
            <legend>部署平台</legend>
            {(Object.keys(platformNames) as Platform[]).map(platform => <label key={platform}>
              <input type="checkbox" checked={selection.platforms.includes(platform)} onChange={event => change({ ...selection, platforms: toggle(selection.platforms, platform, event.currentTarget.checked) })} />{platformNames[platform]}
            </label>)}
          </fieldset>
          <label className="profile-picker">部署範圍<select value={selection.scope} disabled={busy} onChange={event => change({ ...selection, scope: event.currentTarget.value as ProfileSelection['scope'] })}>
            <option value="user">使用者</option><option value="workspace">工作區</option>
          </select></label>
          {selection.scope === 'workspace' && <label className="github-field">工作區路徑<input required value={selection.workspace ?? ''} disabled={busy} onChange={event => change({ ...selection, workspace: event.currentTarget.value })} /></label>}
          <fieldset className="sync-platforms profile-skills" disabled={busy}><legend>匯入庫 Skill</legend>
            {library.flatMap(skill => {
              const id = skill.catalogId
              return id === undefined ? [] : [<label key={id} title={skill.path}>
                <input type="checkbox" checked={selection.skillIds.includes(id)} onChange={event => change({ ...selection, skillIds: toggle(selection.skillIds, id, event.currentTarget.checked) })} />{skill.name}
              </label>]
            })}
            {archived.flatMap(skill => {
              const id = skill.catalogId
              return id === undefined || !selection.skillIds.includes(id) ? [] : [<label key={id}>
                <input type="checkbox" checked onChange={() => change({ ...selection, skillIds: toggle(selection.skillIds, id, false) })} />
                {skill.name}（已封存）
              </label>]
            })}
            {library.length === 0 && <p>先匯入至少一個 Skill。</p>}
          </fieldset>
          <div className="deployment-actions">
            <button type="submit" className="button outline" disabled={busy || !dirty || !selection.skillIds.length || !selection.platforms.length}>儲存情境</button>
            <button type="button" className="button outline" disabled={busy || dirty || !profile} onClick={previewSelection}>預覽情境</button>
          </div>
        </form>
        {busy && <p role="status">處理中…</p>}
        {message && <p className="notice" role="status">{message}</p>}
        {error && <p className="issues" role="alert">{error}</p>}
        {rows && <section aria-label={result ? '情境部署結果' : '情境部署預覽'}>
          <h3>{result ? '情境部署結果' : '情境部署預覽'}</h3>
          <ul className="sync-results">
            {rows.map(skill => <li key={skill.skillId}>
              <strong>{skill.name}</strong>
              {skill.issue && <p>{skill.issue}</p>}
              {skill.targets.map(target => <div className="profile-target" key={target.platform}>
                {platformNames[target.platform]}<span className="status">{targetStatus[target.status]}</span>
                <p className="path">{target.path}</p>{target.detail && <p>{target.detail}</p>}
              </div>)}
            </li>)}
          </ul>
        </section>}
        <div className="dialog-actions">
          <button type="button" className="button outline" disabled={busy} onClick={() => dialog.current?.close()}>關閉</button>
          {preview && canApply && <button type="button" className="button primary" disabled={busy} onClick={apply}>套用情境</button>}
        </div>
      </dialog>
    </>
  )
}
