import { useRef, useState } from 'react'
import type { ChangeEvent, FormEvent } from 'react'
import { parseSkill, scanSkillFiles } from './browserScan'
import { exampleSkills } from './examples'
import { fetchGitHubManifest, GitHubImportError } from './githubImport'
import { canDetectSkills, scanAfterConsent, scanLocations } from './scanConsent'
import { canUseImportLibrary, readImportedSkills, saveImportedSkill, type ImportableSkill } from './skillImports'

type Filter = 'all' | 'attention'
type LibraryView = 'source' | 'examples' | 'imports'

export default function SkillDashboard() {
  const [skills, setSkills] = useState<ImportableSkill[]>([])
  const [origin, setOrigin] = useState<string | null>(null)
  const [view, setView] = useState<LibraryView>('source')
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [selectedPath, setSelectedPath] = useState<string>()
  const [loading, setLoading] = useState(false)
  const [notices, setNotices] = useState<string[]>([])
  const [message, setMessage] = useState('')
  const [githubUrl, setGithubUrl] = useState('')
  const [githubError, setGithubError] = useState('')
  const folderPicker = useRef<HTMLInputElement>(null)
  const filePicker = useRef<HTMLInputElement>(null)
  const permissionDialog = useRef<HTMLDialogElement>(null)
  const githubDialog = useRef<HTMLDialogElement>(null)
  const detectionAvailable = canDetectSkills()
  const importsAvailable = canUseImportLibrary()

  const issueCount = skills.filter(skill => skill.issues.length > 0).length
  const search = query.trim().toLocaleLowerCase()
  const visible = skills.filter(skill =>
    (filter === 'all' || skill.issues.length > 0)
      && [skill.name, skill.description, skill.path, ...(skill.platforms ?? [])]
        .some(value => value.toLocaleLowerCase().includes(search)),
  )
  const skillKey = (skill: ImportableSkill) => skill.importId ?? skill.path
  const selected = visible.find(skill => skillKey(skill) === selectedPath) ?? visible[0]

  function showLibrary(next: ImportableSkill[], label: string | null, nextView: LibraryView = 'source') {
    setSkills(next)
    setOrigin(label)
    setView(nextView)
    setSelectedPath(next[0] && skillKey(next[0]))
    setQuery('')
    setFilter('all')
    setNotices([])
    setMessage('')
  }

  async function openImports() {
    setLoading(true)
    setNotices([])
    try {
      showLibrary(await readImportedSkills(), '匯入庫', 'imports')
    } catch {
      setNotices(['無法開啟匯入庫。請確認瀏覽器允許本機儲存。'])
    } finally {
      setLoading(false)
    }
  }

  async function storeSkill(skill: ImportableSkill) {
    setLoading(true)
    setMessage('')
    setNotices([])
    try {
      await saveImportedSkill(skill)
      setMessage(`已將 ${skill.name} 存入匯入庫。`)
    } catch {
      setNotices(['無法儲存 Skill。請確認瀏覽器允許本機儲存並有可用空間。'])
    } finally {
      setLoading(false)
    }
  }

  async function previewGitHub(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setGithubError('')
    setLoading(true)
    try {
      const manifest = await fetchGitHubManifest(githubUrl)
      const skill = parseSkill(manifest.path, manifest.text, manifest.directory)
      showLibrary([{ ...skill, remoteUrl: manifest.url }], 'GitHub 預覽')
      githubDialog.current?.close()
    } catch (error) {
      setGithubError(error instanceof GitHubImportError
        ? error.message
        : '無法連線讀取 GitHub 的 SKILL.md。請確認網路及連結後再試一次。')
    } finally {
      setLoading(false)
    }
  }

  async function allowDetection() {
    if (!permissionDialog.current?.open || loading) return
    permissionDialog.current.close()
    setLoading(true)
    setNotices([])
    try {
      const result = await scanAfterConsent()
      showLibrary(result.skills, '常用位置偵測')
      setNotices(result.notices)
    } catch {
      setNotices(['本機掃描服務暫時無法讀取 Skill。你可以再試一次，或選取資料夾。'])
    } finally {
      setLoading(false)
    }
  }

  async function openLocalFiles(event: ChangeEvent<HTMLInputElement>, folder: boolean) {
    const files = Array.from(event.currentTarget.files ?? [])
    event.currentTarget.value = ''
    const root = files[0]?.webkitRelativePath.split('/')[0]
    setLoading(true)
    try {
      const scanned = await scanSkillFiles(files)
      showLibrary(scanned, folder ? root || '本機資料夾' : files[0]?.name || '本機檔案')
    } finally {
      setLoading(false)
    }
  }

  return (
    <div className="workspace">
      <header className="topbar">
        <div className="identity">
          <span className="brand-mark" aria-hidden="true">✦</span>
          <h1>AI Skill Hub</h1>
        </div>
        <div className="topbar-actions">
          <button className="button subtle" disabled={loading} onClick={() => showLibrary(exampleSkills, '內建範例', 'examples')}>載入範例</button>
          <button className="button subtle" disabled={loading} onClick={() => filePicker.current?.click()}>開啟單檔</button>
          {importsAvailable && (
            <>
              <button className="button subtle" disabled={loading} onClick={() => {
                setGithubError('')
                githubDialog.current?.showModal()
              }}>從 GitHub 匯入</button>
              <button className="button subtle" disabled={loading} onClick={() => void openImports()}>開啟匯入庫</button>
            </>
          )}
          {origin && <button className="button primary" disabled={loading} onClick={() => folderPicker.current?.click()}>選取 Skill 資料夾</button>}
          {origin && detectionAvailable && <button className="button subtle" disabled={loading} onClick={() => permissionDialog.current?.showModal()}>偵測常用位置</button>}
        </div>
        <input
          ref={node => {
            folderPicker.current = node
            if (node) node.webkitdirectory = true
          }}
          type="file"
          aria-label="Skill 資料夾"
          hidden
          onChange={event => void openLocalFiles(event, true)}
        />
        <input
          ref={filePicker}
          type="file"
          accept=".md"
          aria-label="SKILL.md 檔案"
          hidden
          onChange={event => void openLocalFiles(event, false)}
        />
      </header>

      {detectionAvailable && (
        <dialog ref={permissionDialog} className="panel permission-dialog" aria-labelledby="permission-title" aria-describedby="permission-summary">
          <h2 id="permission-title">允許掃描常用的 Skill 資料夾？</h2>
          <p id="permission-summary">這次掃描只讀取下列位置的 SKILL.md，結果只保留在目前頁面。下次掃描會再詢問。</p>
          <dl className="scan-locations">
            {scanLocations.map(location => (
              <div key={location.platform}>
                <dt>{location.platform}</dt>
                <dd>{location.paths}</dd>
              </div>
            ))}
          </dl>
          <p>範圍包含各目錄本身與直接子資料夾，以及 Codex 的內建 .system 位置。</p>
          <div className="dialog-actions">
            <button className="button outline" onClick={() => permissionDialog.current?.close()}>取消</button>
            <button className="button primary" onClick={() => void allowDetection()}>允許掃描</button>
          </div>
        </dialog>
      )}

      {importsAvailable && (
        <dialog
          ref={githubDialog}
          className="panel permission-dialog"
          aria-labelledby="github-title"
          onCancel={event => { if (loading) event.preventDefault() }}
        >
          <form onSubmit={event => void previewGitHub(event)}>
            <h2 id="github-title">從 GitHub 匯入</h2>
            <p>貼上公開的專案、Skill 資料夾或 SKILL.md 連結。先查看內容，再選擇是否加入匯入庫。</p>
            <label className="github-field">
              GitHub 連結
              <input type="url" autoComplete="off" required value={githubUrl} disabled={loading} onChange={event => setGithubUrl(event.target.value)} />
            </label>
            {githubError && <p className="issues github-error" role="alert">{githubError}</p>}
            <div className="dialog-actions">
              <button type="button" className="button outline" disabled={loading} onClick={() => githubDialog.current?.close()}>取消</button>
              <button type="submit" className="button primary" disabled={loading}>{loading ? '讀取中…' : '讀取 SKILL.md'}</button>
            </div>
          </form>
        </dialog>
      )}

      <main className="page">
        <section className="library-heading" aria-labelledby="library-title">
          <div>
            <h2 id="library-title">Skill 資料庫</h2>
            {origin && <p>檢視所選來源的 Skill 名稱、中繼資料、格式問題及原文。</p>}
          </div>
          {origin && (
            <div className="source-info">
              <span>目前來源</span>
              <strong>{origin}</strong>
              <button className="clear-source" disabled={loading} onClick={() => showLibrary([], null)}>清除結果</button>
            </div>
          )}
        </section>

        {notices.length > 0 && (
          <ul className="issues scan-notices" aria-label="掃描訊息" role="status">
            {notices.map(notice => <li key={notice}>{notice}</li>)}
          </ul>
        )}

        {message && <p className="notice" role="status">{message}</p>}

        {origin === null ? (
          <section className="panel welcome" aria-labelledby="welcome-title">
            <h3 id="welcome-title">從 Skill 資料夾開始</h3>
            <p>在系統選擇器選取資料夾，或貼上資料夾路徑。只會在瀏覽器內唯讀解析所選範圍內的 SKILL.md。</p>
            <div className="welcome-actions">
              <button className="button primary" disabled={loading} onClick={() => folderPicker.current?.click()}>選取 Skill 資料夾</button>
              {detectionAvailable && <button className="button outline" disabled={loading} onClick={() => permissionDialog.current?.showModal()}>偵測常用位置</button>}
            </div>
            {loading && <p role="status">正在讀取 Skill…</p>}
          </section>
        ) : (
          <div className="library-grid">
            <section className="panel library" aria-labelledby="list-title">
              <div className="panel-header">
                <div className="panel-title">
                  <h3 id="list-title">Skill 清單</h3>
                  <span className="total" aria-live="polite">{loading ? '讀取中' : `${skills.length} 個 Skill`}</span>
                </div>
                <label className="search">
                  <span className="search-icon" aria-hidden="true" />
                  <input type="search" aria-label="搜尋 Skill" placeholder="搜尋名稱、描述或路徑" value={query} onChange={event => setQuery(event.target.value)} />
                </label>
                <div className="filters" aria-label="篩選 Skill">
                  <button aria-pressed={filter === 'all'} onClick={() => setFilter('all')}>全部 <span>{skills.length}</span></button>
                  <button aria-pressed={filter === 'attention'} onClick={() => setFilter('attention')}>需檢查 <span>{issueCount}</span></button>
                </div>
              </div>

              {visible.length ? (
                <ul className="skill-list">
                  {visible.map(skill => (
                    <li key={skillKey(skill)}>
                      <button className="skill-row" aria-current={selected && skillKey(selected) === skillKey(skill) ? 'true' : undefined} onClick={() => setSelectedPath(skillKey(skill))}>
                        <span className={skill.issues.length ? 'row-icon review' : 'row-icon'} aria-hidden="true">{skill.issues.length ? '!' : '↳'}</span>
                        <span className="row-copy">
                          <strong>{skill.name}</strong>
                          <span>{skill.description || skill.path}</span>
                          {skill.platforms && <span className="platforms">{skill.platforms.join(' · ')}</span>}
                        </span>
                        <span className="row-arrow" aria-hidden="true">›</span>
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty" role="status">
                  {skills.length && '沒有符合目前條件的 Skill。'}
                  {!skills.length && view === 'imports' && '匯入庫目前是空的。從本機或 GitHub 開啟 Skill，即可加入匯入庫。'}
                  {!skills.length && view !== 'imports' && '在所選來源找不到 SKILL.md。請選取包含 Skill 的資料夾，或直接開啟 SKILL.md。'}
                </p>
              )}
            </section>

            <section className="panel detail" aria-labelledby="detail-title">
              <div className="panel-header">
                <h3 id="detail-title">Skill 詳情</h3>
              </div>
              {selected ? (
                <div className="detail-body">
                  <div className="detail-heading">
                    <h4>{selected.name}</h4>
                    <span className={selected.issues.length ? 'status review' : 'status'}>{selected.issues.length ? '需檢查' : '基本欄位已讀取'}</span>
                  </div>
                  <p className="path">{selected.path}</p>
                  {selected.platforms && <p className="platforms detail-platforms">{selected.platforms.join(' · ')}</p>}
                  {selected.remoteUrl && <a className="remote-source" href={selected.remoteUrl} target="_blank" rel="noopener noreferrer">查看 GitHub 原文</a>}
                  {importsAvailable && view === 'source' && selected.source && (
                    <button className="button outline import-action" disabled={loading} onClick={() => void storeSkill(selected)}>加入匯入庫</button>
                  )}
                  {selected.description && <p className="description">{selected.description}</p>}
                  {selected.compatibility && <p className="description">相容性需求　{selected.compatibility}</p>}
                  {selected.issues.length > 0 && (
                    <ul className="issues" aria-label="格式檢查結果">
                      {selected.issues.map(issue => <li key={issue}>{issue}</li>)}
                    </ul>
                  )}
                  {selected.source && (
                    <div className="source-code">
                      <h5>SKILL.md 原文</h5>
                      <pre tabIndex={0}><code>{selected.source}</code></pre>
                    </div>
                  )}
                </div>
              ) : <p className="empty">清單中的 Skill 會顯示在這裡。</p>}
            </section>
          </div>
        )}
      </main>
    </div>
  )
}
