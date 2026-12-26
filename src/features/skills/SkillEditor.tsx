import { useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, type EditorDraft } from './client'

export default function SkillEditor({ skillId, onSaved }: { skillId: number; onSaved: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [draft, setDraft] = useState<EditorDraft>()
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [saved, setSaved] = useState(false)

  async function openEditor() {
    setDraft(undefined)
    setError('')
    setSaved(false)
    setBusy(true)
    dialog.current?.showModal()
    try {
      const current = await desktop.loadEditor(skillId)
      setDraft(current)
      setText(current.source)
    } catch (error) {
      setError(desktopError(error, '無法開啟編輯器。'))
    } finally {
      setBusy(false)
    }
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (busy || !draft || draft.source === text) return
    setBusy(true)
    setError('')
    try {
      await desktop.saveEditor(skillId, draft.active, text)
      dialog.current?.close()
      setSaved(true)
      onSaved()
    } catch (error) {
      setError(desktopError(error, '無法儲存 SKILL.md。'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="import-action">
      <button type="button" className="button outline" onClick={() => void openEditor()}>編輯 SKILL.md</button>
      {saved && <p role="status" className="notice">已儲存新的匯入庫版本。</p>}
      <dialog ref={dialog} className="panel permission-dialog skill-editor" aria-labelledby="editor-title" onCancel={event => { if (busy) event.preventDefault() }}>
        <form onSubmit={event => void save(event)}>
          <h2 id="editor-title">編輯匯入庫的 SKILL.md</h2>
          <p>儲存後會建立套件版本，並沿用原有附件。</p>
          {draft && <label className="github-field">SKILL.md 內容
            <textarea value={text} onChange={event => setText(event.target.value)} disabled={busy} spellCheck={false} />
          </label>}
          {error && <p className="issues" role="alert">{error}</p>}
          {busy && <p role="status">處理中…</p>}
          <div className="dialog-actions">
            <button type="button" className="button outline" disabled={busy} onClick={() => dialog.current?.close()}>取消</button>
            <button type="submit" className="button primary" disabled={busy || !draft || draft.source === text}>儲存新版本</button>
          </div>
        </form>
      </dialog>
    </div>
  )
}
