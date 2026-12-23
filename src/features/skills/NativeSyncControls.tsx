import { useRef, useState } from 'react'
import { desktop, desktopError, platformNames } from './client'
import type { Platform, SyncPreview, SyncRequest, SyncTarget } from './client'

const status = {
  ready: '準備安裝',
  current: '已同步',
  disabled: '保留停用',
  conflict: '有差異，保留現有內容',
  blocked: '無法同步',
  installed: '已安裝',
} as const

interface Props {
  skillId: number
  scope: SyncRequest['scope']
  workspace: string
  disabled: boolean
  onSynced: () => void
}

export default function NativeSyncControls({ skillId, scope, workspace, disabled, onSynced }: Props) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [platforms, setPlatforms] = useState<Platform[]>([])
  const [preview, setPreview] = useState<SyncPreview>()
  const [result, setResult] = useState<SyncTarget[]>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  function reset() {
    setPreview(undefined)
    setResult(undefined)
    setError('')
  }

  async function requestPreview() {
    reset()
    setBusy(true)
    try {
      setPreview(await desktop.previewSync(skillId, { platforms, scope, workspace: scope === 'workspace' ? workspace.trim() : undefined }))
    } catch (error) {
      setError(desktopError(error, '無法預覽同步。'))
    } finally {
      setBusy(false)
    }
  }

  async function sync() {
    if (!preview || busy) return
    setBusy(true)
    setError('')
    try {
      setResult(await desktop.applySync(preview.previewId))
      onSynced()
    } catch (error) {
      setError(desktopError(error, '無法執行同步。'))
    } finally {
      setPreview(undefined)
      setBusy(false)
    }
  }

  const rows = result ?? preview?.targets
  return (
    <>
      <button type="button" className="button outline" disabled={disabled} onClick={() => { reset(); dialog.current?.showModal() }}>跨平台同步</button>
      <dialog ref={dialog} className="panel permission-dialog" aria-labelledby="sync-title" onCancel={event => { if (busy) event.preventDefault() }}>
        <h2 id="sync-title">跨平台同步</h2>
        <p>選擇要安裝同一份匯入套件的平台。現有檔案與停用設定會保留。</p>
        <p>{scope === 'user' ? '範圍　使用者' : `工作區　${workspace.trim() || '請先在部署區輸入工作區路徑'}`}</p>
        <fieldset className="sync-platforms" disabled={busy}>
          <legend>同步平台</legend>
          {(Object.keys(platformNames) as Platform[]).map(platform => (
            <label key={platform}>
              <input type="checkbox" checked={platforms.includes(platform)} onChange={event => {
                const checked = event.currentTarget.checked
                setPlatforms(previous => checked ? [...previous, platform] : previous.filter(value => value !== platform))
                reset()
              }} />
              {platformNames[platform]}
            </label>
          ))}
        </fieldset>
        {busy && <p role="status">處理中…</p>}
        {error && <p className="issues" role="alert">{error}</p>}
        {rows && (
          <section aria-label={result ? '同步結果' : '同步預覽'}>
            <h3>{result ? '同步結果' : '同步預覽'}</h3>
            <ul className="sync-results">
              {rows.map(row => (
                <li key={row.platform}>
                  <strong>{platformNames[row.platform]}</strong>
                  <span className="status">{status[row.status]}</span>
                  <p className="path">{row.path}</p>
                  {row.detail && <p>{row.detail}</p>}
                </li>
              ))}
            </ul>
          </section>
        )}
        <div className="dialog-actions">
          <button type="button" className="button outline" disabled={busy} onClick={() => dialog.current?.close()}>關閉</button>
          <button type="button" className="button outline" disabled={busy || platforms.length < 2} onClick={() => void requestPreview()}>預覽同步</button>
          {preview?.targets.some(row => row.status === 'ready') && (
            <button type="button" className="button primary" disabled={busy} onClick={() => void sync()}>同步所選平台</button>
          )}
        </div>
      </dialog>
    </>
  )
}
