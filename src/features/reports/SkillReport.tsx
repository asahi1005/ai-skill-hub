import { useState } from 'react'
import { desktop, desktopError, platformNames, type Platform, type RiskCategory, type SkillRiskReport } from '../skills/client'
import SecurityDiffPanel from '../skills/SecurityDiffPanel'
import { ruleLabels } from '../skills/StaticScanPanel'

const targets: Platform[] = ['codex', 'claude-code', 'gemini-cli']
const categories: Record<RiskCategory, string> = {
  credentials: '憑證',
  'prompt-injection': '提示注入',
  execution: '程式執行',
  network: '網路存取',
  'file-write': '變更檔案',
  'file-read': '讀取檔案',
  'other-tools': '其他工具',
}
const priorities: Record<SkillRiskReport['risk']['level'], string> = {
  'no-findings': '沒有符合規則的線索',
  low: '低審查優先度',
  review: '建議人工核對',
  high: '優先人工審查',
}

export default function SkillReport({ skillId }: { skillId: number }) {
  const [target, setTarget] = useState<Platform>('codex')
  const [report, setReport] = useState<SkillRiskReport>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  async function generate() {
    setBusy(true)
    setReport(undefined)
    setError('')
    try {
      setReport(await desktop.skillReport(skillId, target))
    } catch (error) {
      setError(desktopError(error, '無法產生風險報告。'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="deployment risk-report" aria-labelledby="risk-report-title">
      <h5 id="risk-report-title">Skill 風險報告</h5>
      <div className="target-form">
        <label>報告平台
          <select value={target} disabled={busy} onChange={event => {
            setTarget(event.target.value as Platform)
            setReport(undefined)
            setError('')
          }}>
            {targets.map(platform => <option key={platform} value={platform}>{platformNames[platform]}</option>)}
          </select>
        </label>
        <button type="button" className="button outline" disabled={busy} onClick={() => void generate()}>產生風險報告</button>
      </div>
      {busy && <p role="status">正在產生風險報告…</p>}
      {error && <p className="issues" role="alert">{error}</p>}
      {report && <ReportDetails report={report} />}
    </section>
  )
}

function ReportDetails({ report }: { report: SkillRiskReport }) {
  const { risk, compatibility, previousVersion } = report
  return (
    <>
      <p role="status"><strong>{risk.score}／100 · {priorities[risk.level]}</strong></p>
      <p>{report.name} · 版本 {report.version} · {report.source === 'github' ? 'GitHub 來源' : '本機來源'}</p>
      {report.commit && <p className="path">儲存的來源提交　{report.commit}</p>}
      <p>已檢查 {risk.files} 個檔案，{risk.textScanned} 個完成文字比對。</p>
      <p className="notice">分數反映靜態線索的審查優先度。各類只計最高分，總分上限 100。</p>
      {risk.contributions.length > 0 && (
        <ul aria-label="分數來源">
          {risk.contributions.map(row => <li key={row.category}>{categories[row.category]} · {row.points} 分</li>)}
        </ul>
      )}
      {risk.findings.length > 0 && (
        <ul className="backup-list" aria-label="風險線索">
          {risk.findings.map(finding => (
            <li key={`${finding.path}:${finding.rule}`}>
              <div>
                <strong>{ruleLabels[finding.rule]}</strong>
                <span className="path">{finding.path}{finding.line !== null && ` · 第 ${finding.line} 行`}</span>
              </div>
            </li>
          ))}
        </ul>
      )}
      {risk.findingCount > risk.findings.length && <p>已找到 {risk.findingCount} 項線索，優先顯示 {risk.findings.length} 項。</p>}
      <section aria-label="平台相容性摘要">
        <h5>{platformNames[report.target]} 相容性摘要</h5>
        <p>{compatibility.canExport ? '可匯出此格式。' : '先處理標記項目，再匯出到此平台。'}</p>
        {compatibility.issues.length > 0 && (
          <ul className="backup-list" aria-label="報告中的相容性線索">
            {compatibility.issues.map(issue => (
              <li key={`${issue.path}:${issue.message}`}>
                <div>
                  <strong>{issue.blocksExport ? '匯出前須處理' : '建議核對'}</strong>
                  <span>{issue.message}</span>
                  <span className="path">{issue.path}</span>
                </div>
              </li>
            ))}
          </ul>
        )}
        {compatibility.changes.length > 0 && (
          <ul aria-label="報告中的轉換項目">{compatibility.changes.map(change => <li key={change}>{change}</li>)}</ul>
        )}
      </section>
      {previousVersion ? (
        <SecurityDiffPanel title={`前一版本差異 · 版本 ${previousVersion.version} → ${report.version}`} diff={previousVersion.diff} />
      ) : <p>目前沒有更早的版本可供比較。</p>}
    </>
  )
}
