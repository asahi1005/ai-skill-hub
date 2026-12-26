import { useEffect, useRef, useState } from 'react'
import type { ChangeEvent, FormEvent } from 'react'
import { parseSkill, scanSkillFiles } from './browserScan'
import { exampleSkills } from './examples'
import { fetchGitHubManifest, GitHubImportError } from './githubImport'
import { canDetectSkills, scanAfterConsent, scanLocations } from './scanConsent'
import { canUseImportLibrary, readImportedSkills, saveImportedSkill } from './skillImports'
import { desktop, desktopError, isDesktop, platformNames, type DesktopSkill } from './client'
import NativeSkillControls from './NativeSkillControls'
import StaticScanPanel from './StaticScanPanel'
import CompatibilityPanel from './CompatibilityPanel'
import SkillReport from '../reports/SkillReport'
import NativeVersionControls from './NativeVersionControls'
import SkillEditor from './SkillEditor'
import SkillFilters, { SkillOrganizationForm } from './SkillFilters'
import ProfileSwitcher from '../profiles/ProfileSwitcher'

type Filter = 'all' | 'attention'
type LibraryView = 'source' | 'examples' | 'imports' | 'archived'

export default function SkillDashboard() {
  const native = isDesktop()
  const [skills, setSkills] = useState<DesktopSkill[]>([])
  const [origin, setOrigin] = useState<string | null>(native ? '匯入庫' : null)
  const [view, setView] = useState<LibraryView>(native ? 'imports' : 'source')
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [tagFilter, setTagFilter] = useState('')
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const [selectedPath, setSelectedPath] = useState<string>()
  const [loading, setLoading] = useState(native)
  const [notices, setNotices] = useState<string[]>([])
  const [message, setMessage] = useState('')
  const [githubUrl, setGithubUrl] = useState('')
  const [githubError, setGithubError] = useState('')
  const [localPath, setLocalPath] = useState('')
  const [localError, setLocalError] = useState('')
  const [locations, setLocations] = useState<Awaited<ReturnType<typeof desktop.locations>>>()
  const [locationError, setLocationError] = useState('')
  const [detail, setDetail] = useState<DesktopSkill>()
  const [detailError, setDetailError] = useState<{ id: number; text: string }>()
  const [watchScope, setWatchScope] = useState<{ path?: string }>()
  const [watchToken, setWatchToken] = useState<string>()
  const [historyRevision, setHistoryRevision] = useState(0)
  const [deploymentRevision, setDeploymentRevision] = useState(0)
  const folderPicker = useRef<HTMLInputElement>(null)
  const filePicker = useRef<HTMLInputElement>(null)
  const permissionDialog = useRef<HTMLDialogElement>(null)
  const githubDialog = useRef<HTMLDialogElement>(null)
  const localDialog = useRef<HTMLDialogElement>(null)
  const watchDialog = useRef<HTMLDialogElement>(null)
  const archiveDialog = useRef<HTMLDialogElement>(null)
  const [archiveItem, setArchiveItem] = useState<{ id: number; name: string }>()
  const detectionAvailable = native || canDetectSkills()
  const importsAvailable = native || canUseImportLibrary()

  const issueCount = skills.filter(skill => skill.issues.length > 0).length
  const search = query.trim().toLocaleLowerCase()
  const tagOptions = new Map(skills.flatMap(skill => (skill.organization?.tags ?? []).map(tag => [tag.toLowerCase(), tag] as const)))
  const activeTag = tagOptions.has(tagFilter) ? tagFilter : ''
  const showClassification = native && view === 'imports'
  const visible = skills.filter(skill =>
    (filter === 'all' || skill.issues.length > 0)
      && (!favoritesOnly || skill.organization?.favorite)
      && (!activeTag || skill.organization?.tags.some(tag => tag.toLowerCase() === activeTag))
      && [skill.name, skill.description, skill.path, ...(skill.platforms ?? []), ...(skill.organization?.tags ?? [])]
        .some(value => value.toLocaleLowerCase().includes(search)),
  )
  const skillKey = (skill: DesktopSkill) => skill.catalogId?.toString() ?? skill.importId ?? skill.path
  const summary = visible.find(skill => skillKey(skill) === selectedPath) ?? visible[0]
  const selectedId = summary?.catalogId
  const selected = detail && selectedId !== undefined && detail.catalogId === selectedId ? detail : summary

  useEffect(() => {
    if (!native) return
    let cancelled = false
    void desktop.library().then(items => {
      if (!cancelled) setSkills(items)
    }, error => {
      if (!cancelled) setNotices([desktopError(error, '無法開啟匯入庫。')])
    }).finally(() => {
      if (!cancelled) setLoading(false)
    })
    return () => { cancelled = true }
  }, [native])

  useEffect(() => {
    if (selectedId === undefined || view === 'archived') return
    let cancelled = false
    void desktop.skill(selectedId).then(skill => {
      if (!cancelled) { setDetail(skill); setDetailError(undefined) }
    }, error => {
      if (!cancelled) setDetailError({ id: selectedId, text: desktopError(error, '無法讀取 Skill 詳情。') })
    })
    return () => { cancelled = true }
  }, [summary, selectedId, view])

  useEffect(() => {
    if (!watchToken) return
    let cancelled = false
    let timer: ReturnType<typeof setTimeout>
    async function poll(token: string) {
      try {
        const scan = await desktop.pollWatch(token)
        if (cancelled) return
        if (scan) {
          setSkills(scan.skills)
          setNotices(scan.notices)
          setMessage('偵測到 Skill 變更，已重新整理清單。')
        }
        timer = setTimeout(() => void poll(token), 3000)
      } catch (error) {
        if (!cancelled) {
          setWatchToken(undefined)
          setNotices([desktopError(error, '監控已停止。')])
        }
      }
    }
    timer = setTimeout(() => void poll(watchToken), 3000)
    return () => {
      cancelled = true
      clearTimeout(timer)
      void desktop.stopWatch(watchToken).catch(() => {})
    }
  }, [watchToken])

  function refreshCatalogItem(id: number) {
    void desktop.skill(id).then(next => {
      setDetail(next)
      setSkills(items => items.map(skill => skill.catalogId === id ? { ...next, organization: skill.organization } : skill))
    }, error => setDetailError({ id, text: desktopError(error, '無法重新讀取 Skill 詳情。') }))
  }

  function showLibrary(next: DesktopSkill[], label: string | null, nextView: LibraryView = 'source') {
    setSkills(next)
    setOrigin(label)
    setView(nextView)
    setSelectedPath(next[0] && skillKey(next[0]))
    setQuery('')
    setFilter('all')
    setTagFilter('')
    setFavoritesOnly(false)
    setNotices([])
    setMessage('')
    setDetail(undefined)
    setDetailError(undefined)
    setWatchScope(undefined)
    setWatchToken(undefined)
  }

  async function openImports(archived = false) {
    setLoading(true)
    setNotices([])
    try {
      showLibrary(native ? await desktop.library(archived) : await readImportedSkills(),
        archived ? '封存清單' : '匯入庫', archived ? 'archived' : 'imports')
    } catch (error) {
      setNotices([desktopError(error, native ? '無法開啟匯入庫。' : '無法開啟匯入庫。請確認瀏覽器允許本機儲存。')])
    } finally {
      setLoading(false)
    }
  }

  async function openLastScan() {
    setLoading(true)
    try {
      const results = await desktop.lastScan()
      if (results) showLibrary(results, '上次偵測紀錄')
      else setMessage('尚無偵測紀錄。')
    } catch (error) {
      setNotices([desktopError(error, '無法讀取上次偵測紀錄。')])
    } finally {
      setLoading(false)
    }
  }

  async function setArchived(id: number, archived: boolean) {
    setLoading(true)
    setNotices([])
    setMessage('')
    try {
      await desktop.archive(id, archived)
      setSkills(items => items.filter(item => item.catalogId !== id))
      setDetail(undefined)
      setMessage(archived ? '已移到封存清單。' : '已恢復到匯入庫。')
    } catch (error) {
      setNotices([desktopError(error, '無法變更封存狀態。')])
    } finally {
      setLoading(false)
    }
  }

  async function storeSkill(skill: DesktopSkill) {
    setLoading(true)
    setMessage('')
    setNotices([])
    try {
      if (native) await desktop.import(skill)
      else await saveImportedSkill(skill)
      setMessage(`已將 ${skill.name} 存入匯入庫。`)
    } catch (error) {
      setNotices([desktopError(error, native ? '無法儲存 Skill。' : '無法儲存 Skill。請確認瀏覽器允許本機儲存並有可用空間。')])
    } finally {
      setLoading(false)
    }
  }

  async function previewGitHub(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setGithubError('')
    setLoading(true)
    try {
      if (native) {
        showLibrary([await desktop.previewGitHub(githubUrl)], 'GitHub 預覽')
      } else {
        const manifest = await fetchGitHubManifest(githubUrl)
        const skill = parseSkill(manifest.path, manifest.text, manifest.directory)
        showLibrary([{ ...skill, remoteUrl: manifest.url }], 'GitHub 預覽')
      }
      githubDialog.current?.close()
    } catch (error) {
      setGithubError(error instanceof GitHubImportError
        ? error.message
        : desktopError(error, '無法讀取 GitHub Skill。請確認網路及連結後再試一次。'))
    } finally {
      setLoading(false)
    }
  }

  function openDetection() {
    permissionDialog.current?.showModal()
    if (native) {
      setLocations(undefined)
      setLocationError('')
      void desktop.locations().then(setLocations, error => setLocationError(desktopError(error, '無法讀取掃描位置。')))
    }
  }

  async function allowDetection() {
    if (!permissionDialog.current?.open || loading || (native && !locations)) return
    permissionDialog.current.close()
    setLoading(true)
    setNotices([])
    try {
      if (native) {
        const result = await desktop.scan()
        showLibrary(result.skills, '常用位置偵測')
        setWatchScope({})
        setNotices(result.notices)
        if (result.detected.length) setMessage(`找到工具　${result.detected.map(platform => platformNames[platform]).join('、')}`)
      } else {
        const result = await scanAfterConsent()
        showLibrary(result.skills, '常用位置偵測')
        setNotices(result.notices)
      }
    } catch (error) {
      setNotices([desktopError(error, '本機掃描暫時無法讀取 Skill。你可以再試一次，或輸入資料夾。')])
    } finally {
      setLoading(false)
    }
  }

  function selectFolder() {
    if (native) {
      setLocalError('')
      localDialog.current?.showModal()
    } else folderPicker.current?.click()
  }

  async function openNativePath(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (loading) return
    const path = localPath.trim().replace(/^"(.*)"$/, '$1')
    if (!path) { setLocalError('請輸入路徑。'); return }
    setLoading(true)
    setLocalError('')
    try {
      const result = await desktop.scan(path)
      showLibrary(result.skills, path)
      setWatchScope({ path })
      setNotices(result.notices)
      localDialog.current?.close()
    } catch (error) {
      setLocalError(desktopError(error, '無法讀取這個路徑。'))
    } finally {
      setLoading(false)
    }
  }

  async function startWatch() {
    if (!watchScope || loading || !watchDialog.current?.open) return
    watchDialog.current.close()
    setLoading(true)
    try {
      const started = await desktop.startWatch(watchScope.path)
      setSkills(started.scan.skills)
      setNotices(started.scan.notices)
      setWatchToken(started.token)
      setMessage('已開始監控目前來源。')
    } catch (error) {
      setNotices([desktopError(error, '無法開始監控。')])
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

      {native && (
        <dialog ref={watchDialog} className="panel permission-dialog" aria-labelledby="watch-title">
          <h2 id="watch-title">允許持續監控 Skill 變更？</h2>
          <p>{origin}</p>
          <p>留在目前來源時，每 3 秒重新讀取授權範圍內的 SKILL.md 並更新清單。</p>
          <div className="dialog-actions">
            <button type="button" className="button outline" onClick={() => watchDialog.current?.close()}>取消</button>
            <button type="button" className="button primary" onClick={() => void startWatch()}>允許監控</button>
          </div>
        </dialog>
      )}

      {native && (
        <dialog ref={localDialog} className="panel permission-dialog" aria-labelledby="local-title" onCancel={event => { if (loading) event.preventDefault() }}>
          <form onSubmit={event => void openNativePath(event)}>
            <h2 id="local-title">輸入 Skill 路徑</h2>
            <p>輸入完整的資料夾或 SKILL.md 路徑。資料夾掃描包含本層與直接子資料夾。</p>
            <label className="github-field">本機路徑
              <input autoComplete="off" value={localPath} onChange={event => setLocalPath(event.target.value)} required disabled={loading} />
            </label>
            {localError && <p className="issues" role="alert">{localError}</p>}
            <div className="dialog-actions">
              <button type="button" className="button outline" disabled={loading} onClick={() => localDialog.current?.close()}>取消</button>
              <button type="submit" className="button primary" disabled={loading}>{loading ? '讀取中…' : '讀取路徑'}</button>
            </div>
          </form>
        </dialog>
      )}

      {detectionAvailable && (
        <dialog ref={permissionDialog} className="panel permission-dialog" aria-labelledby="permission-title" aria-describedby="permission-summary">
          <h2 id="permission-title">允許掃描常用的 Skill 資料夾？</h2>
          <p id="permission-summary">{native
            ? '這次掃描只讀取下列位置的 SKILL.md，並在本機保存上次的偵測清單。下次掃描仍會再詢問。'
            : '這次掃描只讀取下列位置的 SKILL.md。下次掃描會再詢問。'}</p>
          <dl className="scan-locations">
            {native && locations?.map(location => (
              <div key={location.path}>
                <dt>{location.platforms.map(platform => platformNames[platform]).join(' · ')}</dt>
                <dd>{location.path}</dd>
              </div>
            ))}
            {!native && scanLocations.map(location => (
              <div key={location.platform}>
                <dt>{location.platform}</dt>
                <dd>{location.paths}</dd>
              </div>
            ))}
          </dl>
          {native && !locations && <p role={locationError ? 'alert' : 'status'}>{locationError || '正在列出候選位置…'}</p>}
          <p>範圍包含各目錄本身與直接子資料夾，以及 Codex 的內建 .system 位置。</p>
          {native && <p>也會檢查系統路徑中是否有這三種工具。</p>}
          <div className="dialog-actions">
            <button className="button outline" onClick={() => permissionDialog.current?.close()}>取消</button>
            <button className="button primary" disabled={native && !locations} onClick={() => void allowDetection()}>允許掃描</button>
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
              <button type="submit" className="button primary" disabled={loading}>{loading ? '讀取中…' : native ? '預覽套件' : '讀取 SKILL.md'}</button>
            </div>
          </form>
        </dialog>
      )}

      {native && (
        <dialog ref={archiveDialog} className="panel permission-dialog" aria-labelledby="archive-title">
          <h2 id="archive-title">封存 Skill？</h2>
          <p>{archiveItem?.name} 會從匯入庫移到封存清單。日後可把它恢復。要從平台移除檔案，請使用「部署與移除」裡的解除安裝。</p>
          <div className="dialog-actions">
            <button type="button" className="button outline" onClick={() => archiveDialog.current?.close()}>取消</button>
            <button type="button" className="button primary" onClick={() => {
              archiveDialog.current?.close()
              if (archiveItem) void setArchived(archiveItem.id, true)
            }}>確認封存</button>
          </div>
        </dialog>
      )}

      <div className="workspace-layout">
        <aside className="workspace-sidebar" aria-label="工作區導覽">
          <details className="workspace-menu">
            <summary>管理工具</summary>
            <nav className="workspace-actions" aria-label="Skill 管理工具">
              {importsAvailable && <button className="button outline" disabled={loading} onClick={() => void openImports()} aria-current={view === 'imports' ? 'page' : undefined}>開啟匯入庫</button>}
              {detectionAvailable && <button className="button outline" disabled={loading} onClick={openDetection}>偵測常用位置</button>}
              <button className="button outline" disabled={loading} onClick={selectFolder}>{native ? '輸入 Skill 路徑' : '選取 Skill 資料夾'}</button>
              {native && (
                <>
                  <ProfileSwitcher onApplied={() => setDeploymentRevision(value => value + 1)} />
                  <button className="button outline" disabled={loading} onClick={() => void openLastScan()}>上次偵測紀錄</button>
                  <button className="button outline" disabled={loading} onClick={() => void openImports(true)} aria-current={view === 'archived' ? 'page' : undefined}>封存清單</button>
                </>
              )}
              <details className="workspace-extra">
                <summary>其他來源</summary>
                <div className="workspace-actions">
                  <button className="button outline" disabled={loading} onClick={() => showLibrary(exampleSkills, '內建範例', 'examples')}>載入範例</button>
                  {!native && <button className="button outline" disabled={loading} onClick={() => filePicker.current?.click()}>開啟單檔</button>}
                  {importsAvailable && <button className="button outline" disabled={loading} onClick={() => {
                    setGithubError('')
                    githubDialog.current?.showModal()
                  }}>從 GitHub 匯入</button>}
                </div>
              </details>
            </nav>
          </details>
        </aside>
        <main className="page">
        <section className="library-heading" aria-labelledby="library-title">
          <div>
            <h2 id="library-title">{view === 'imports' ? '我的 Skill' : view === 'archived' ? '已封存的 Skill' : 'Skill 資料庫'}</h2>
          </div>
          {origin && (view === 'source' || view === 'examples') && (
            <div className="source-info">
              <span>目前來源</span>
              <strong>{origin}</strong>
              {watchScope && (watchToken
                ? <button type="button" className="clear-source" onClick={() => { setWatchToken(undefined); setMessage('已停止監控。') }}>停止監控</button>
                : <button type="button" className="clear-source" disabled={loading} onClick={() => watchDialog.current?.showModal()}>監控變更</button>)}
              {view === 'source' && <button className="clear-source" disabled={loading} onClick={() => {
                if (native) void openImports()
                else showLibrary([], null)
              }}>關閉來源</button>}
            </div>
          )}
        </section>

        {notices.length > 0 && (
          <ul className="issues scan-notices" aria-label="掃描訊息" role="status">
            {notices.map(notice => <li key={notice}>{notice}</li>)}
          </ul>
        )}

        {message && <p className="notice" role="status">{message}</p>}

        {origin === null || (view === 'imports' && !skills.length && !loading) ? (
          <section className="panel welcome" aria-labelledby="welcome-title">
            <h3 id="welcome-title">從 Skill 資料夾開始</h3>
            <p>{native ? '偵測或輸入資料夾後，把要管理的 Skill 加入匯入庫。下次開啟時會直接載入。' : '在系統選擇器選取資料夾，或貼上資料夾路徑。只會在瀏覽器內唯讀解析所選範圍內的 SKILL.md。'}</p>
            <div className="welcome-actions">
              <button className="button primary" disabled={loading} onClick={selectFolder}>{native ? '輸入 Skill 路徑' : '選取 Skill 資料夾'}</button>
              {detectionAvailable && <button className="button outline" disabled={loading} onClick={openDetection}>偵測常用位置</button>}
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
                  <input type="search" aria-label="搜尋 Skill" placeholder={showClassification ? '搜尋名稱、描述或標籤' : '搜尋名稱、描述或路徑'} value={query} onChange={event => setQuery(event.target.value)} />
                </label>
                <div className="filters" aria-label="篩選 Skill">
                  <button aria-pressed={filter === 'all'} onClick={() => setFilter('all')}>全部 <span>{skills.length}</span></button>
                  <button aria-pressed={filter === 'attention'} onClick={() => setFilter('attention')}>需檢查 <span>{issueCount}</span></button>
                </div>
                {showClassification && <SkillFilters tags={[...tagOptions.values()].sort((a, b) => a.localeCompare(b))} tag={activeTag} onTag={setTagFilter} favorite={favoritesOnly} onFavorite={setFavoritesOnly} />}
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
                          {!!skill.organization?.tags.length && <span>{skill.organization.tags.join(' · ')}</span>}
                        </span>
                        <span className="row-arrow" aria-hidden="true">›</span>
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty" role="status">
                  {loading ? '正在讀取 Skill…'
                    : skills.length ? '沒有符合目前條件的 Skill。'
                    : view === 'archived' ? '目前沒有封存項目。'
                    : '在所選來源找不到 SKILL.md。'}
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
                  {importsAvailable && view === 'source' && (native
                    ? selected.issues.length === 0 && (selected.localFolder || selected.previewId)
                    : selected.source) && (
                    <button className="button outline import-action" disabled={loading} onClick={() => void storeSkill(selected)}>加入匯入庫</button>
                  )}
                  {selected.description && <p className="description">{selected.description}</p>}
                  {selected.compatibility && <p className="description">相容性需求　{selected.compatibility}</p>}
                  {selected.commit && <p className="path">GitHub 提交　{selected.commit}</p>}
                  {native && selected.commit && selected.previewId && <p className="notice">已核對下載檔案與來源提交的內容。</p>}
                  {selected.fileCount !== undefined && <p className="description">{selected.fileCount} 個套件檔案</p>}
                  {detailError && detailError.id === selectedId && <p className="issues" role="alert">{detailError.text}</p>}
                  {selectedId !== undefined && showClassification && summary?.organization && (
                    <SkillOrganizationForm key={`organization-${selectedId}`} skillId={selectedId} data={summary.organization} onSaved={organization => {
                      setSkills(items => items.map(skill => skill.catalogId === selectedId ? { ...skill, organization } : skill))
                    }} />
                  )}
                  {selectedId !== undefined && view === 'archived' && (
                    <button className="button primary" disabled={loading} onClick={() => void setArchived(selectedId, false)}>恢復到匯入庫</button>
                  )}
                  {selectedId !== undefined && showClassification && (
                    <div className="skill-sections">
                      <details className="skill-options">
                        <summary>部署與移除</summary>
                        <NativeSkillControls key={`deployment-${selectedId}-${deploymentRevision}`} skillId={selectedId} />
                        <button className="button outline archive-action" disabled={loading} onClick={() => {
                          setArchiveItem({ id: selectedId, name: selected.name })
                          archiveDialog.current?.showModal()
                        }}>封存 Skill</button>
                      </details>
                      <details className="skill-options">
                        <summary>版本與安全檢查</summary>
                        <NativeVersionControls
                          key={`versions-${selectedId}-${historyRevision}`}
                          skillId={selectedId}
                          canCheckUpdate={selected.path.startsWith('https://github.com/')}
                          onChanged={() => refreshCatalogItem(selectedId)}
                        />
                        {!selected.path.startsWith('https://github.com/') && selected.source && (
                          <SkillEditor key={`editor-${selectedId}`} skillId={selectedId} onSaved={() => {
                            setHistoryRevision(revision => revision + 1)
                            refreshCatalogItem(selectedId)
                          }} />
                        )}
                        <SkillReport key={`report-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />
                        <CompatibilityPanel key={`compatibility-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />
                        <StaticScanPanel key={`static-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />
                      </details>
                    </div>
                  )}
                  {selected.issues.length > 0 && (
                    <ul className="issues" aria-label="格式檢查結果">
                      {selected.issues.map(issue => <li key={issue}>{issue}</li>)}
                    </ul>
                  )}
                  {selected.source && (
                    <details className="source-code skill-options">
                      <summary>SKILL.md 原文</summary>
                      <pre tabIndex={0}><code>{selected.source}</code></pre>
                    </details>
                  )}
                </div>
              ) : <p className="empty">清單中的 Skill 會顯示在這裡。</p>}
            </section>
          </div>
        )}
        </main>
      </div>
    </div>
  )
}
