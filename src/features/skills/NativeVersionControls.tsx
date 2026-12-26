import { useRef, useState } from 'react'
import { desktop, desktopError } from './client'
import type { SecurityDiff, UpdateCheck, VersionHistory } from './client'
import SecurityDiffPanel from './SecurityDiffPanel'

interface Props {
  skillId: number
  canCheckUpdate: boolean
  onChanged: () => void
}

export default function NativeVersionControls({ skillId, canCheckUpdate, onChanged }: Props) {
  const [history, setHistory] = useState<VersionHistory>()
  const [update, setUpdate] = useState<UpdateCheck>()
  const [comparison, setComparison] = useState<{ base: number; target: number; diff: SecurityDiff }>()
  const [pending, setPending] = useState<number>()
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const confirm = useRef<HTMLDialogElement>(null)

  async function perform(task: () => Promise<void>, fallback: string) {
    if (busy) return
    setBusy(true)
    setNotice('')
    setError('')
    try { await task() } catch (error) { setError(desktopError(error, fallback)) } finally { setBusy(false) }
  }

  function check() {
    setUpdate(undefined)
    void perform(async () => { setUpdate(await desktop.checkUpdate(skillId)) }, '無法檢查 GitHub 更新。')
  }

  function compare(base: number, target: number) {
    setComparison(undefined)
    void perform(async () => {
      setComparison({ base, target, diff: await desktop.versionDiff(skillId, base, target) })
    }, '無法比較匯入庫版本。')
  }

  function changeVersion(change: () => Promise<VersionHistory>, message: string) {
    void perform(async () => {
      setHistory(await change())
      setComparison(undefined)
      setUpdate(undefined)
      setNotice(message)
      onChanged()
    }, '無法切換匯入庫版本。')
  }

  return (
    <section className="deployment" aria-labelledby="versions-title">
      <h5 id="versions-title">匯入庫版本</h5>
      <div className="deployment-actions">
        <button type="button" className="button outline" disabled={busy} onClick={() => void perform(async () => {
          setHistory(await desktop.history(skillId))
          setComparison(undefined)
        }, '無法讀取版本歷史。')}>查看版本歷史</button>
        {canCheckUpdate && <button type="button" className="button outline" disabled={busy} onClick={check}>檢查 GitHub 更新</button>}
      </div>
      {busy && <p role="status">處理中…</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {notice && <p className="notice" role="status">{notice}</p>}
      {update?.status === 'current' && <p className="notice" role="status">匯入庫已是 GitHub 來源的目前版本。</p>}
      {update?.status === 'available' && (
        <div className="source-code">
          <h5>GitHub 更新預覽</h5>
          {update.currentCommit && <p className="path">目前提交　{update.currentCommit}</p>}
          <p className="path">來源提交　{update.commit}</p>
          <p>已核對來源提交中的 {update.fileCount} 個套件檔案。</p>
          <SecurityDiffPanel title="GitHub 更新安全差異" diff={update.diff} />
          <pre tabIndex={0}><code>{update.source}</code></pre>
          <button type="button" className="button primary import-action" disabled={busy} onClick={() => changeVersion(
            () => desktop.applyUpdate(update.previewId), '已套用 GitHub 更新到匯入庫。',
          )}>套用到匯入庫</button>
        </div>
      )}
      {history && (history.versions.length > 0 ? (
        <ul className="backup-list version-list" aria-label="版本歷史">
          {history.versions.map(version => (
            <li key={version.id}>
              <div>
                <strong>版本 {version.id}</strong>
                {version.id === history.activeId && <>　<span className="status">目前版本</span></>}
                <time dateTime={new Date(version.createdAt * 1000).toISOString()}>{new Date(version.createdAt * 1000).toLocaleString()}</time>
                <span>{version.fileCount} 個套件檔案</span>
                {version.commit && <span className="path" title={version.commit}>{version.commit.slice(0, 12)}</span>}
              </div>
              {version.id !== history.activeId && (
                <div className="deployment-actions">
                  {history.activeId !== null && (
                    <button type="button" className="button outline" disabled={busy} onClick={() => {
                      if (history.activeId !== null) compare(history.activeId, version.id)
                    }}>比較此版本</button>
                  )}
                  <button type="button" className="button outline" disabled={busy} onClick={() => { setPending(version.id); confirm.current?.showModal() }}>回退此版本</button>
                </div>
              )}
            </li>
          ))}
        </ul>
      ) : <p>尚無已儲存套件版本。</p>)}
      {comparison && (
        <SecurityDiffPanel title={`安全差異 · 版本 ${comparison.base} → ${comparison.target}`} diff={comparison.diff} />
      )}
      <dialog ref={confirm} className="panel permission-dialog" aria-labelledby="rollback-title">
        <h2 id="rollback-title">回退匯入庫版本？</h2>
        <p>選用版本 {pending}，並保留其他已儲存版本。</p>
        <div className="dialog-actions">
          <button type="button" className="button outline" onClick={() => confirm.current?.close()}>取消</button>
          <button type="button" className="button primary" onClick={() => {
            confirm.current?.close()
            if (pending !== undefined && history) changeVersion(() => desktop.rollback(skillId, history.activeId, pending), '已回退匯入庫版本。')
          }}>確認回退</button>
        </div>
      </dialog>
    </section>
  )
}
