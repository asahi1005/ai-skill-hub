import { useState } from 'react'
import type { FormEvent } from 'react'
import { desktop, desktopError, platformNames, type CompatibilityPreview, type Platform } from './client'

const targets: Platform[] = ['codex', 'claude-code', 'gemini-cli']

export default function CompatibilityPanel({ skillId }: { skillId: number }) {
  const [target, setTarget] = useState<Platform>('codex')
  const [preview, setPreview] = useState<CompatibilityPreview>()
  const [folder, setFolder] = useState('')
  const [output, setOutput] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function review() {
    setBusy(true)
    setError('')
    setOutput('')
    setPreview(undefined)
    try {
      setPreview(await desktop.compatibilityPreview(skillId, target))
    } catch (error) {
      setError(desktopError(error, '無法檢查 Skill 相容性。'))
    } finally {
      setBusy(false)
    }
  }

  async function exportZip(event: FormEvent<HTMLFormElement>, version: number) {
    event.preventDefault()
    setBusy(true)
    setError('')
    setOutput('')
    try {
      setOutput(await desktop.compatibilityExport(skillId, version, target, folder.trim()))
    } catch (error) {
      setError(desktopError(error, '無法匯出 Skill。'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="deployment compatibility-panel" aria-labelledby="compatibility-title">
      <h5 id="compatibility-title">相容性與格式轉換</h5>
      <div className="target-form">
        <label>相容性目標
          <select value={target} disabled={busy} onChange={event => {
            setTarget(event.target.value as Platform)
            setPreview(undefined)
            setOutput('')
            setError('')
          }}>
            {targets.map(platform => <option key={platform} value={platform}>{platformNames[platform]}</option>)}
          </select>
        </label>
        <button type="button" className="button outline" disabled={busy} onClick={() => void review()}>檢查相容性</button>
      </div>
      {busy && <p role="status">處理中…</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {preview && (
        <>
          <p className="notice">版本 {preview.version} · {platformNames[target]}。檢查範圍限套件格式、路徑與依賴線索。</p>
          {preview.issues.length > 0 ? (
            <ul className="backup-list" aria-label="相容性檢查結果">
              {preview.issues.map(issue => (
                <li key={`${issue.path}:${issue.message}`}>
                  <div>
                    <strong>{issue.blocksExport ? '匯出前須處理' : '建議核對'}</strong>
                    <span>{issue.message}</span>
                    <span className="path">{issue.path}</span>
                  </div>
                </li>
              ))}
            </ul>
          ) : <p>目前的檢查規則未發現格式差異。</p>}
          {preview.convertedManifest !== null && (
            <>
              {preview.changes.length > 0 && (
                <>
                  <ul aria-label="格式轉換項目">{preview.changes.map(change => <li key={change}>{change}</li>)}</ul>
                  <p>改寫 YAML 時會重新排版，原 YAML 註解不會寫入 ZIP。Markdown 正文及附件會保留。</p>
                </>
              )}
              <details className="source-code">
                <summary>預覽匯出的 SKILL.md</summary>
                <pre tabIndex={0}><code>{preview.convertedManifest}</code></pre>
              </details>
              <form className="target-form" onSubmit={event => void exportZip(event, preview.version)}>
                <label>ZIP 儲存資料夾
                  <input value={folder} disabled={busy} onChange={event => setFolder(event.target.value)} required />
                </label>
                <button className="button outline" type="submit" disabled={busy || !folder.trim()}>確認匯出 ZIP</button>
              </form>
              {output && <p className="notice" role="status">已匯出 ZIP　{output}</p>}
            </>
          )}
        </>
      )}
    </section>
  )
}
