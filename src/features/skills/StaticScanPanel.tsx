import { useState } from 'react'
import { desktop, desktopError, type StaticScanReport, type StaticScanRule } from './client'

export const ruleLabels: Record<StaticScanRule, string> = {
  'program-file': '程式或安裝檔附件',
  'script-file': '腳本或可執行附件',
  'process-launch': '可能啟動其他程序',
  'dynamic-code': '可能動態執行程式碼',
  'credential-file': '可能包含憑證的檔案',
  'private-key-material': '可能包含私密金鑰',
  'credential-assignment': '可能寫入明文憑證',
  'instruction-override': '可能要求覆寫既有指示',
  'internal-disclosure': '可能要求揭露內部提示',
  'declared-file-read': '宣告工具 · 讀取檔案',
  'declared-file-write': '宣告工具 · 變更檔案',
  'declared-network': '宣告工具 · 存取網路',
  'declared-shell': '宣告工具 · 執行命令',
  'declared-other-tool': '宣告工具 · 未辨識的工具',
  'inferred-file-read': '腳本線索 · 讀取檔案',
  'inferred-file-write': '腳本線索 · 變更檔案',
  'inferred-network': '腳本線索 · 存取網路',
  'inferred-shell': '腳本線索 · 執行命令',
}

export default function StaticScanPanel({ skillId }: { skillId: number }) {
  const [report, setReport] = useState<StaticScanReport>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  async function scan() {
    setBusy(true)
    setReport(undefined)
    setError('')
    try { setReport(await desktop.staticScan(skillId)) } catch (error) { setError(desktopError(error, '無法掃描這個套件。')) } finally { setBusy(false) }
  }

  return (
    <section className="deployment" aria-labelledby="static-scan-title">
      <h5 id="static-scan-title">套件靜態檢查</h5>
      <button type="button" className="button outline" disabled={busy} onClick={() => void scan()}>靜態掃描</button>
      {busy && <p role="status">正在檢查套件…</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {report && (
        <>
          <p role="status">{report.version !== null && `版本 ${report.version} · `}檢查 {report.files} 個檔案，完成 {report.textScanned} 個檔案的文字比對。</p>
          <p className="notice">提示注入線索與推定的權限需要人工核對。工具宣告由使用的 AI 平台解讀，本功能只做本機唯讀檢查。</p>
          {report.findings.length ? (
            <ul className="backup-list static-findings" aria-label="掃描發現">
              {report.findings.map(finding => (
                <li key={`${finding.rule}:${finding.path}`}>
                  <div>
                    <strong>{ruleLabels[finding.rule]}</strong>
                    <span className="path">{finding.path}{finding.line !== null && ` · 第 ${finding.line} 行`}</span>
                  </div>
                </li>
              ))}
            </ul>
          ) : <p className="notice">本次檢查沒有符合規則的發現。</p>}
          {report.truncated && <p>顯示前 200 項發現。</p>}
        </>
      )}
    </section>
  )
}
