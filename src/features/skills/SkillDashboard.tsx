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
type LibraryView = 'source' | 'examples' | 'imports'

export default function SkillDashboard() {
  const [skills, setSkills] = useState<DesktopSkill[]>([])
  const [origin, setOrigin] = useState<string | null>(null)
  const [view, setView] = useState<LibraryView>('source')
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [tagFilter, setTagFilter] = useState('')
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const [selectedPath, setSelectedPath] = useState<string>()
  const [loading, setLoading] = useState(false)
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
  const native = isDesktop()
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
    if (selectedId === undefined) return
    let cancelled = false
    void desktop.skill(selectedId).then(skill => {
      if (!cancelled) { setDetail(skill); setDetailError(undefined) }
    }, error => {
      if (!cancelled) setDetailError({ id: selectedId, text: desktopError(error, '無法讀取 Skill 詳情。') })
    })
    return () => { cancelled = true }
  }, [summary, selectedId])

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

  async function openImports() {
    setLoading(true)
    setNotices([])
    try {
      showLibrary(native ? await desktop.library() : await readImportedSkills(), '匯入庫', 'imports')
    } catch (error) {
      setNotices([desktopError(error, native ? '無法開啟匯入庫。' : '無法開啟匯入庫。請確認瀏覽器允許本機儲存。')])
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
        <div className="topbar-actions">
          {native && <ProfileSwitcher onApplied={() => setDeploymentRevision(value => value + 1)} />}
          <button className="button subtle" disabled={loading} onClick={() => showLibrary(exampleSkills, '內建範例', 'examples')}>載入範例</button>
          {!native && <button className="button subtle" disabled={loading} onClick={() => filePicker.current?.click()}>開啟單檔</button>}
          {importsAvailable && (
            <>
              <button className="button subtle" disabled={loading} onClick={() => {
                setGithubError('')
                githubDialog.current?.showModal()
              }}>從 GitHub 匯入</button>
              <button className="button subtle" disabled={loading} onClick={() => void openImports()}>開啟匯入庫</button>
            </>
          )}
          {origin && <button className="button primary" disabled={loading} onClick={selectFolder}>{native ? '輸入 Skill 路徑' : '選取 Skill 資料夾'}</button>}
          {origin && detectionAvailable && <button className="button subtle" disabled={loading} onClick={openDetection}>偵測常用位置</button>}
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
          <p id="permission-summary">這次掃描只讀取下列位置的 SKILL.md，結果只保留在目前頁面。下次掃描會再詢問。</p>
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
              {watchScope && (watchToken
                ? <button type="button" className="clear-source" onClick={() => { setWatchToken(undefined); setMessage('已停止監控。') }}>停止監控</button>
                : <button type="button" className="clear-source" disabled={loading} onClick={() => watchDialog.current?.showModal()}>監控變更</button>)}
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
            <p>{native ? '輸入 Skill 資料夾路徑，或在授權後偵測常用位置。' : '在系統選擇器選取資料夾，或貼上資料夾路徑。只會在瀏覽器內唯讀解析所選範圍內的 SKILL.md。'}</p>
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
                  {importsAvailable && view === 'source' && selected.source && (!native || selected.localFolder || selected.previewId) && (
                    <button className="button outline import-action" disabled={loading} onClick={() => void storeSkill(selected)}>加入匯入庫</button>
                  )}
                  {selected.description && <p className="description">{selected.description}</p>}
                  {selected.compatibility && <p className="description">相容性需求　{selected.compatibility}</p>}
                  {selected.commit && <p className="path">GitHub 提交　{selected.commit}</p>}
                  {native && selected.commit && selected.previewId && <p className="notice">已核對下載檔案與來源提交的內容。</p>}
                  {selected.fileCount !== undefined && <p className="description">{selected.fileCount} 個套件檔案</p>}
                  {detailError && detailError.id === selectedId && <p className="issues" role="alert">{detailError.text}</p>}
                  {selectedId !== undefined && summary?.organization && (
                    <SkillOrganizationForm key={`organization-${selectedId}`} skillId={selectedId} data={summary.organization} onSaved={organization => {
                      setSkills(items => items.map(skill => skill.catalogId === selectedId ? { ...skill, organization } : skill))
                    }} />
                  )}
                  {selectedId !== undefined && (
                    <NativeVersionControls
                      key={`versions-${selectedId}-${historyRevision}`}
                      skillId={selectedId}
                      canCheckUpdate={selected.path.startsWith('https://github.com/')}
                      onChanged={() => refreshCatalogItem(selectedId)}
                    />
                  )}
                  {selectedId !== undefined && !selected.path.startsWith('https://github.com/') && selected.source && (
                    <SkillEditor key={`editor-${selectedId}`} skillId={selectedId} onSaved={() => {
                      setHistoryRevision(revision => revision + 1)
                      refreshCatalogItem(selectedId)
                    }} />
                  )}
                  {selectedId !== undefined && <NativeSkillControls key={`deployment-${selectedId}-${deploymentRevision}`} skillId={selectedId} />}
                  {selectedId !== undefined && <SkillReport key={`report-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />}
                  {selectedId !== undefined && <CompatibilityPanel key={`compatibility-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />}
                  {selectedId !== undefined && <StaticScanPanel key={`static-${selectedId}-${selected.activeVersionId ?? ''}`} skillId={selectedId} />}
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
