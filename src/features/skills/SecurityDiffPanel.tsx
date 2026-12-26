import type { SecurityDiff } from './client'
import { ruleLabels } from './StaticScanPanel'

const labels = { added: '新增', removed: '移除', modified: '變更' }

export default function SecurityDiffPanel({ diff, title }: { diff: SecurityDiff; title: string }) {
  return (
    <section className="version-diff" aria-label={title}>
      <h5>{title}</h5>
      <p role="status">{diff.fileCount} 個檔案有變化，{diff.findingCount} 項安全線索有增減。</p>
      {diff.files.length > 0 && (
        <ul className="backup-list" aria-label="檔案異動">
          {diff.files.map(file => (
            <li key={file.path}>
              <div><strong>{labels[file.change]}</strong> <span className="path">{file.path}</span>
                {file.executableChanged && <span>執行屬性已變更</span>}
              </div>
            </li>
          ))}
        </ul>
      )}
      {diff.findings.length > 0 && (
        <ul className="backup-list" aria-label="安全線索異動">
          {diff.findings.map(({ change, finding }) => (
            <li key={`${change}:${finding.rule}:${finding.path}`}>
              <div>
                <strong>{labels[change]}線索 · {ruleLabels[finding.rule]}</strong>
                <span className="path">{finding.path}{finding.line !== null && ` · 第 ${finding.line} 行`}</span>
              </div>
            </li>
          ))}
        </ul>
      )}
      {diff.fileCount > diff.files.length && <p>顯示前 {diff.files.length} 個變更檔案。</p>}
      {diff.findingCount > diff.findings.length && <p>顯示前 {diff.findings.length} 項線索異動。</p>}
    </section>
  )
}
