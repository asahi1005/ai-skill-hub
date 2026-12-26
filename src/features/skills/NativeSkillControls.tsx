import { useRef, useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, platformNames } from './client'
import type { ManageRequest, Platform, TargetRequest, TargetView } from './client'
import NativeSyncControls from './NativeSyncControls'

const actions = {
  install: '安裝',
  enable: '啟用',
  disable: '停用',
  uninstall: '解除安裝',
  backup: '建立備份',
  restore: '還原備份',
} as const

export default function NativeSkillControls({ skillId }: { skillId: number }) {
  const [platform, setPlatform] = useState<Platform>('codex')
  const [scope, setScope] = useState<TargetRequest['scope']>('user')
  const [workspace, setWorkspace] = useState('')
  const [target, setTarget] = useState<{ request: TargetRequest; view: TargetView }>()
  const [pending, setPending] = useState<ManageRequest>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')
  const confirmDialog = useRef<HTMLDialogElement>(null)

  function resetTarget() {
    setTarget(undefined)
    setError('')
    setMessage('')
  }

  async function inspect(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    resetTarget()
    setBusy(true)
    const request = { platform, scope, workspace: scope === 'workspace' ? workspace.trim() : undefined }
    try {
      setTarget({ request, view: await desktop.target(skillId, request) })
    } catch (error) {
      setError(desktopError(error, '無法讀取安裝位置。'))
    } finally {
      setBusy(false)
    }
  }

  async function manage(request: ManageRequest) {
    if (!target || busy) return
    setBusy(true)
    setError('')
    setMessage('')
    try {
      const view = await desktop.manage(skillId, target.request, request)
      setTarget({ ...target, view })
      setMessage(`${actions[request.kind]}完成。`)
    } catch (error) {
      setError(desktopError(error, `${actions[request.kind]}失敗。`))
    } finally {
      setBusy(false)
    }
  }

  function confirm(request: ManageRequest) {
    setPending(request)
    confirmDialog.current?.showModal()
  }

  const view = target?.view
  return (
    <section className="deployment" aria-labelledby="deployment-title">
      <h5 id="deployment-title">平台部署</h5>
      <form onSubmit={event => void inspect(event)} className="target-form">
        <label>平台
          <select value={platform} disabled={busy} onChange={event => { setPlatform(event.target.value as Platform); resetTarget() }}>
            {Object.entries(platformNames).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </label>
        <label>範圍
          <select value={scope} disabled={busy} onChange={event => { setScope(event.target.value as TargetRequest['scope']); resetTarget() }}>
            <option value="user">使用者</option>
            <option value="workspace">工作區</option>
          </select>
        </label>
        {scope === 'workspace' && (
          <label className="target-workspace">工作區資料夾路徑
            <input required value={workspace} disabled={busy} onChange={event => { setWorkspace(event.target.value); resetTarget() }} />
          </label>
        )}
        <button type="submit" className="button outline" disabled={busy}>查看目標</button>
      </form>
      <div className="sync-launcher">
        <NativeSyncControls skillId={skillId} scope={scope} workspace={workspace} disabled={busy} onSynced={() => {
          if (target) void desktop.target(skillId, target.request).then(view => setTarget({ ...target, view }), error => setError(desktopError(error, '無法更新部署狀態。')))
        }} />
      </div>
      {busy && <p role="status">處理中…</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {message && <p className="notice" role="status">{message}</p>}
      {view && (
        <>
          <p className="path">{view.path}</p>
          <p className="deployment-state">{view.state === 'enabled' ? '已啟用' : view.state === 'disabled' ? '已停用' : view.external ? '原位置已安裝' : '尚未由 Hub 安裝'}</p>
          <div className="deployment-actions">
            {view.external ? (
              <button className="button outline" disabled={busy} onClick={() => confirm({ kind: 'uninstall' })}>解除安裝</button>
            ) : view.state === null ? (
              <button className="button primary" disabled={busy} onClick={() => confirm({ kind: 'install' })}>安裝</button>
            ) : (
              <>
                <button className="button outline" disabled={busy} onClick={() => void manage({ kind: view.state === 'enabled' ? 'disable' : 'enable' })}>
                  {view.state === 'enabled' ? '停用' : '啟用'}
                </button>
                <button className="button outline" disabled={busy} onClick={() => void manage({ kind: 'backup' })}>建立備份</button>
                <button className="button outline" disabled={busy} onClick={() => confirm({ kind: 'uninstall' })}>解除安裝</button>
              </>
            )}
          </div>
          {view.backups.length > 0 && (
            <ul className="backup-list" aria-label="備份">
              {view.backups.map(backup => (
                <li key={backup.id}>
                  <div>
                    <strong>{backup.fromUninstall ? '解除安裝備份' : '手動備份'}</strong>
                    <time dateTime={new Date(backup.createdAt * 1000).toISOString()}>{new Date(backup.createdAt * 1000).toLocaleString()}</time>
                    <span className="path" title={backup.id}>{backup.id.slice(0, 8)}</span>
                  </div>
                  <button className="button outline" disabled={busy || view.state !== null || view.external} onClick={() => confirm({ kind: 'restore', backup: backup.id })}>還原備份</button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      <dialog ref={confirmDialog} className="panel permission-dialog" aria-labelledby="deployment-confirm">
        <h2 id="deployment-confirm">{pending && `確認${actions[pending.kind]}`}</h2>
        <p className="path">{view?.path}</p>
        {pending?.kind === 'uninstall' && <p>解除安裝會保留一份可還原的備份。</p>}
        {pending?.kind === 'restore' && <p>備份　{pending.backup.slice(0, 8)}</p>}
        <div className="dialog-actions">
          <button className="button outline" onClick={() => confirmDialog.current?.close()}>取消</button>
          <button className="button primary" onClick={() => {
            confirmDialog.current?.close()
            if (pending) void manage(pending)
          }}>{pending && `確認${actions[pending.kind]}`}</button>
        </div>
      </dialog>
    </section>
  )
}
