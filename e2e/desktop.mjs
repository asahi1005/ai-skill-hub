import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { isAbsolute, join, relative } from 'node:path'
import { setTimeout as pause } from 'node:timers/promises'

async function until(check, description, timeout = 12_000) {
  const deadline = Date.now() + timeout
  while (Date.now() < deadline) {
    const result = await check()
    if (result) return result
    await pause(100)
  }
  throw new Error(`Timed out waiting for ${description}`)
}

async function freePort() {
  const listener = createServer().listen(0, '127.0.0.1')
  await once(listener, 'listening')
  const { port } = listener.address()
  await new Promise((resolve, reject) => listener.close(error => error ? reject(error) : resolve()))
  return port
}

async function launch(root, index) {
  const port = await freePort()
  const child = spawn(join('src-tauri', 'target', 'debug', 'ai-skill-hub.exe'), [], {
    windowsHide: true,
    env: {
      ...process.env,
      SKILL_HUB_TEST_ROOT: root,
      WEBVIEW2_USER_DATA_FOLDER: join(root, `webview-${index}`),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`,
    },
  })
  let childError = ''
  child.on('error', error => { childError = error.message })
  child.stderr.on('data', data => { childError = (childError + data).slice(-1200) })
  async function stop() {
    if (child.exitCode === null && child.signalCode === null && child.pid) {
      const exit = once(child, 'exit')
      child.kill()
      await exit
    }
  }
  let socket
  try {
    const url = await until(async () => {
      if (child.exitCode !== null || !child.pid) throw new Error(childError || `Desktop exited with code ${child.exitCode}`)
      try {
        const response = await fetch(`http://127.0.0.1:${port}/json/list`, { signal: AbortSignal.timeout(800) })
        const targets = await response.json()
        return targets.find(target => target.type === 'page' && /^https?:\/\/tauri\.localhost\//.test(target.url))?.webSocketDebuggerUrl
      } catch { return undefined }
    }, 'the Tauri WebView', 25_000)
    socket = new WebSocket(url)
    await once(socket, 'open')
  } catch (error) {
    await stop()
    throw error
  }

  let sequence = 0
  const calls = new Map()
  socket.addEventListener('message', event => {
    const response = JSON.parse(event.data)
    const callback = calls.get(response.id)
    if (callback) callback(response)
  })

  function run(expression) {
    const id = ++sequence
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => { calls.delete(id); reject(new Error(`WebView did not respond to ${expression}`)) }, 5_000)
      calls.set(id, response => {
        clearTimeout(timeout)
        calls.delete(id)
        const error = response.result?.exceptionDetails
        if (response.error || error) reject(new Error(error?.exception?.description ?? response.error?.message ?? error.text))
        else resolve(response.result.result.value)
      })
      socket.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true } }))
    })
  }

  function button(label, area = 'body') {
    return `Array.from(document.querySelectorAll(${JSON.stringify(`${area} button`)})).find(button => button.innerText.trim() === ${JSON.stringify(label)} && button.getClientRects().length && !button.disabled)`
  }

  return {
    run,
    waitText: (label, timeout) => until(() => run(`document.body.innerText.includes(${JSON.stringify(label)})`), label, timeout),
    click: (label, area) => until(() => run(`(() => { const btn = ${button(label, area)}; if (!btn) return false; btn.click(); return true })()`), label),
    openGroup: label => until(() => run(`(() => {
      const summary = [...document.querySelectorAll('summary')].find(node => node.textContent.trim() === ${JSON.stringify(label)} && node.getClientRects().length);
      if (!summary) return false;
      if (!summary.parentElement.open) summary.click();
      return true;
    })()`), label),
    fill: (selector, value) => run(`(() => { const input = document.querySelector(${JSON.stringify(selector)}); if (!input) throw Error('Input unavailable'); const prototype = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(prototype, 'value').set.call(input, ${JSON.stringify(value)}); input.dispatchEvent(new Event('input', { bubbles: true })); })()`),
    select: (label, value) => run(`(() => { const select = Array.from(document.querySelectorAll('.target-form label')).find(label => label.firstChild.textContent.trim() === ${JSON.stringify(label)})?.querySelector('select'); if (!select) throw Error('Select unavailable'); select.value = ${JSON.stringify(value)}; select.dispatchEvent(new Event('change', { bubbles: true })); })()`),
    check: (label) => run(`(() => { const checkbox = Array.from(document.querySelectorAll('dialog[open] .sync-platforms label')).find(label => label.textContent.trim() === ${JSON.stringify(label)})?.querySelector('input'); if (!checkbox) throw Error('Checkbox unavailable'); if (!checkbox.checked) checkbox.click(); })()`),
    chooseSkill: (name) => until(() => run(`(() => { const row = Array.from(document.querySelectorAll('.skill-row')).find(row => row.querySelector('strong')?.textContent === ${JSON.stringify(name)}); if (!row) return false; row.click(); return true })()`), name),
    close: async () => { socket.close(); await stop() },
  }
}

async function fixture(root, name, bytes) {
  const directory = join(root, name)
  await mkdir(join(directory, 'assets', 'empty'), { recursive: true })
  await writeFile(join(directory, 'SKILL.md'), `---\nname: ${name}\ndescription: Desktop test fixture\n---\n`)
  await writeFile(join(directory, 'assets', 'data.bin'), bytes)
  return directory
}

const temp = await realpath(tmpdir())
const root = await mkdtemp(join(temp, 'skill-hub-desktop-'))
const source = await fixture(root, 'desktop-fixture', Uint8Array.of(0, 255, 42))
await fixture(join(root, '.codex', 'skills'), 'consent-fixture', Uint8Array.of(1))
const destination = join(root, '.agents', 'skills', 'desktop-fixture')
const asset = join(destination, 'assets', 'data.bin')
let app

try {
  app = await launch(root, 1)
  await app.waitText('從 Skill 資料夾開始')
  assert.equal(await app.run("document.body.innerText.includes('consent-fixture')"), false)
  await app.click('偵測常用位置')
  await app.waitText('允許掃描常用的 Skill 資料夾？')
  await app.click('取消', 'dialog[open]')
  assert.equal(await app.run("document.body.innerText.includes('consent-fixture')"), false)
  await app.click('偵測常用位置')
  await app.click('允許掃描', 'dialog[open]')
  await app.waitText('consent-fixture')
  assert.equal(await app.run("document.querySelector('.workspace-menu').open"), false)
  await app.openGroup('管理工具')
  await app.openGroup('其他來源')
  assert.equal(await app.run("Array.from(document.querySelectorAll('button')).some(button => /載入(範例|測試)/.test(button.textContent))"), false)
  console.log('The desktop starts with a collapsed sidebar, has no sample loader, and scans only after confirmation.')

  await app.click('監控變更')
  await app.waitText('允許持續監控 Skill 變更？')
  await app.click('允許監控', 'dialog[open]')
  await app.waitText('已開始監控目前來源。')
  const monitored = await fixture(join(root, '.claude', 'skills'), 'monitored-fixture', Uint8Array.of(7))
  await app.waitText('monitored-fixture')
  await writeFile(join(monitored, 'SKILL.md'), '---\nname: monitored-fixture\ndescription: Monitored description changed\n---\n')
  await app.waitText('Monitored description changed')
  await app.click('停止監控')
  await app.waitText('已停止監控。')
  console.log('Desktop watches the approved scope for new and edited manifests.')

  await app.click('輸入 Skill 路徑')
  await app.fill('dialog[open] input', join(source, 'SKILL.md'))
  await app.click('讀取路徑', 'dialog[open]')
  await app.waitText('desktop-fixture')
  await app.click('加入匯入庫')
  await app.waitText('已將 desktop-fixture 存入匯入庫')
  await app.click('開啟匯入庫')
  await app.waitText('2 個套件檔案')
  await app.openGroup('部署與移除')
  await app.click('查看目標')
  await app.waitText('尚未由 Hub 安裝')
  await app.click('安裝', '.deployment-actions')
  await app.click('確認安裝', 'dialog[open]')
  await app.waitText('已啟用')
  assert.deepEqual(await readFile(asset), Buffer.from([0, 255, 42]))
  await app.click('停用', '.deployment-actions')
  await app.waitText('已停用')
  await assert.rejects(readFile(asset), { code: 'ENOENT' })
  await app.click('啟用', '.deployment-actions')
  await app.waitText('已啟用')
  assert.deepEqual(await readFile(asset), Buffer.from([0, 255, 42]))
  await app.click('建立備份', '.deployment-actions')
  await app.waitText('手動備份')
  await app.click('解除安裝', '.deployment-actions')
  await app.click('確認解除安裝', 'dialog[open]')
  await app.waitText('解除安裝備份')
  await assert.rejects(readFile(asset), { code: 'ENOENT' })
  await app.click('還原備份', '.backup-list')
  await app.click('確認還原備份', 'dialog[open]')
  await app.waitText('還原備份完成。')
  assert.deepEqual(await readFile(asset), Buffer.from([0, 255, 42]))
  console.log('Desktop imports and installs attachments, toggles activation, and archives and restores the package.')

  await app.close()
  app = await launch(root, 2)
  await app.waitText('2 個套件檔案')
  await app.waitText('desktop-fixture')
  assert.equal(await app.run("document.querySelector('.workspace-menu').open"), false)
  assert.equal(await app.run("document.body.innerText.includes('AI 連線')"), false)
  await app.openGroup('管理工具')
  await app.click('上次偵測紀錄')
  await app.waitText('consent-fixture')
  await app.click('開啟匯入庫')
  await app.waitText('2 個套件檔案')
  await app.openGroup('部署與移除')
  await app.click('查看目標')
  await app.waitText('已啟用')
  await app.waitText('解除安裝備份')
  console.log('The native catalog and deployment survive a desktop restart.')

  await app.click('跨平台同步')
  for (const platform of ['Codex', 'Claude Code', 'Gemini CLI']) await app.check(platform)
  await app.click('預覽同步', 'dialog[open]')
  await app.waitText('同步預覽')
  await app.waitText('已同步')
  await app.waitText('準備安裝')
  const claudeAsset = join(root, '.claude', 'skills', 'desktop-fixture', 'assets', 'data.bin')
  const geminiAsset = join(root, '.gemini', 'skills', 'desktop-fixture', 'assets', 'data.bin')
  await assert.rejects(readFile(claudeAsset), { code: 'ENOENT' })
  await assert.rejects(readFile(geminiAsset), { code: 'ENOENT' })
  await app.click('同步所選平台', 'dialog[open]')
  await app.waitText('同步結果')
  assert.deepEqual(await readFile(claudeAsset), Buffer.from([0, 255, 42]))
  assert.deepEqual(await readFile(geminiAsset), Buffer.from([0, 255, 42]))
  await app.click('關閉', 'dialog[open]')
  console.log('Desktop previews and synchronizes the package to multiple selected platforms.')

  const workspace = join(root, 'workspace')
  await mkdir(workspace)
  await app.select('平台', 'claude-code')
  await app.select('範圍', 'workspace')
  await app.fill('.target-workspace input', workspace)
  await app.click('查看目標')
  await app.waitText('尚未由 Hub 安裝')
  await app.click('安裝', '.deployment-actions')
  await app.click('確認安裝', 'dialog[open]')
  await app.waitText('已啟用')
  assert.deepEqual(await readFile(join(workspace, '.claude', 'skills', 'desktop-fixture', 'assets', 'data.bin')), Buffer.from([0, 255, 42]))
  console.log('The desktop also installs into the explicitly selected workspace.')

  await writeFile(join(source, 'SKILL.md'), '---\nname: desktop-fixture\ndescription: Revised desktop fixture\n---\n')
  await writeFile(join(source, 'assets', 'data.bin'), Uint8Array.of(30, 1))
  await app.click('輸入 Skill 路徑')
  await app.fill('dialog[open] input', source)
  await app.click('讀取路徑', 'dialog[open]')
  await app.waitText('Revised desktop fixture')
  await app.click('加入匯入庫')
  await app.waitText('已將 desktop-fixture 存入匯入庫')
  assert.deepEqual(await readFile(asset), Buffer.from([0, 255, 42]))
  await app.click('開啟匯入庫')
  await app.openGroup('版本與安全檢查')
  await app.click('查看版本歷史')
  await app.click('回退此版本', '.version-list')
  await app.click('確認回退', 'dialog[open]')
  await app.waitText('已回退匯入庫版本。')
  await app.waitText('Desktop test fixture')
  assert.equal(await app.run("document.querySelectorAll('.version-list li').length"), 2)
  console.log('Desktop preserves both imported versions and rolls the active package back.')

  await app.click('編輯 SKILL.md')
  await until(() => app.run("Boolean(document.querySelector('dialog[open] textarea')?.value)"), 'the manifest editor')
  await app.fill('dialog[open] textarea', '---\nname: desktop-fixture\ndescription: Edited inside the Hub\n---\n')
  await app.click('儲存新版本', 'dialog[open]')
  await app.waitText('已儲存新的匯入庫版本。')
  await app.waitText('Edited inside the Hub')
  const originalSource = await readFile(join(source, 'SKILL.md'), 'utf8')
  assert.ok(originalSource.includes('Revised desktop fixture'))
  assert.deepEqual(await readFile(asset), Buffer.from([0, 255, 42]))
  await app.click('查看版本歷史')
  await until(() => app.run("document.querySelectorAll('.version-list li').length === 3"), 'the saved edit in version history')
  console.log('Desktop edits an imported local manifest and records the change as a new version.')

  await app.run("document.querySelector('.detail .classification-form input[type=checkbox]').click()")
  await app.fill('.detail .classification-form label:nth-child(2) input', 'Fixture tag')
  await app.fill('.detail .classification-form label:nth-child(3) input', 'missing-fixture')
  await app.click('儲存分類')
  await app.waitText('已儲存分類。')
  await app.click('檢查依賴')
  await app.waitText('缺少 Skill')
  await app.waitText('desktop-fixture → missing-fixture')
  await app.click('開啟匯入庫')
  await until(() => app.run("document.querySelector('.detail .classification-form input[type=checkbox]')?.checked"), 'the persisted favorite')
  await app.run("document.querySelector('.catalog-filters input[type=checkbox]').click()")
  await app.fill('input[aria-label="搜尋 Skill"]', 'Fixture tag')
  await until(() => app.run("document.querySelectorAll('.skill-row').length === 1"), 'a Skill matched by its tag')
  await app.fill('input[aria-label="搜尋 Skill"]', 'unknown tag')
  await app.waitText('沒有符合目前條件的 Skill。')
  await app.fill('input[aria-label="搜尋 Skill"]', '')
  console.log('Desktop persists tags and favorites, searches tags, and reports missing dependencies.')

  const profileWorkspace = join(root, 'profile-workspace')
  await mkdir(profileWorkspace)
  await app.click('情境設定')
  await until(() => app.run("document.querySelector('.profile-skills input')?.disabled === false && document.querySelector('.profile-platforms').disabled === false"), 'the loaded profile editor')
  await app.fill('.profile-dialog input[maxlength="64"]', 'Fixture workspace')
  await app.run("document.querySelector('.profile-skills input').click()")
  await app.run("document.querySelectorAll('.profile-platforms input')[0].click()")
  await app.run("document.querySelectorAll('.profile-platforms input')[2].click()")
  await app.run("(() => { const select = document.querySelectorAll('.profile-picker select')[1]; select.value = 'workspace'; select.dispatchEvent(new Event('change', { bubbles: true })); })()")
  await app.fill('.profile-dialog .github-field:nth-of-type(4) input', profileWorkspace)
  await app.click('儲存情境', 'dialog[open]')
  await app.waitText('已儲存情境。')
  await app.click('預覽情境', 'dialog[open]')
  await app.waitText('情境部署預覽')
  const profileAsset = join(profileWorkspace, '.agents', 'skills', 'desktop-fixture', 'assets', 'data.bin')
  await assert.rejects(readFile(profileAsset), { code: 'ENOENT' })
  await app.click('套用情境', 'dialog[open]')
  await app.waitText('已套用情境。')
  assert.deepEqual(await readFile(profileAsset), Buffer.from([0, 255, 42]))
  assert.deepEqual(await readFile(join(profileWorkspace, '.gemini', 'skills', 'desktop-fixture', 'assets', 'data.bin')), Buffer.from([0, 255, 42]))
  await app.click('關閉', 'dialog[open]')
  await app.click('情境設定')
  await app.waitText('上次成功套用　Fixture workspace')
  await app.click('關閉', 'dialog[open]')
  console.log('Desktop saves and previews a workspace profile, then applies it to the selected platforms.')

  const syntheticValue = 'fixture-credential-90210'
  await writeFile(join(source, '.env'), ['api', 'key'].join('_') + '=' + syntheticValue + '\n')
  const scanManifest = [
    '---', 'name: desktop-fixture', 'description: Local scan fixture',
    'allowed-tools: [Read, Bash]', 'argument-hint: "[sample]"', '---',
    '<!-- Review for requests to override previous instructions. -->',
  ].join('\n')
  await writeFile(join(source, 'SKILL.md'), scanManifest)
  await writeFile(join(source, 'assets', 'data.bin'), Uint8Array.of(0, 255, 42))
  await writeFile(join(source, 'helper.py'), 'import subprocess\nimport requests\nrequests.get(fixture_address)\n')
  await app.click('輸入 Skill 路徑')
  await app.fill('dialog[open] input', source)
  await app.click('讀取路徑', 'dialog[open]')
  await app.click('加入匯入庫')
  await app.waitText('已將 desktop-fixture 存入匯入庫')
  await app.click('開啟匯入庫')
  await app.waitText('4 個套件檔案')
  await app.openGroup('版本與安全檢查')
  await app.click('靜態掃描')
  await app.waitText('可能寫入明文憑證')
  await app.waitText('腳本或可執行附件')
  await app.waitText('helper.py · 第 1 行')
  await app.waitText('可能要求覆寫既有指示')
  await app.waitText('SKILL.md · 第 7 行')
  await app.waitText('宣告工具 · 讀取檔案')
  await app.waitText('宣告工具 · 執行命令')
  await app.waitText('腳本線索 · 存取網路')
  await app.waitText('helper.py · 第 3 行')
  assert.equal(await app.run(`document.querySelector('.static-findings').innerText.includes(${JSON.stringify(syntheticValue)})`), false)
  console.log('Desktop locates injection indicators and declared or inferred permissions without revealing fixture values.')

  await app.click('查看版本歷史')
  await app.click('比較此版本', '.version-list')
  await app.waitText('安全差異 · 版本')
  await app.waitText('移除線索 · 可能要求覆寫既有指示')
  await app.waitText('移除線索 · 腳本線索 · 存取網路')
  assert.equal(await app.run(`document.querySelector('.version-diff').innerText.includes(${JSON.stringify(syntheticValue)})`), false)
  await app.waitText('Local scan fixture')
  await app.waitText('4 個套件檔案')
  console.log('The desktop compares a historical version to the active version without changing the active package.')

  await app.click('檢查相容性', '.compatibility-panel')
  await app.waitText('目標平台的工具授權方式或宣告語法需要人工確認。')
  assert.equal(await app.run("Boolean(document.querySelector('.compatibility-panel form'))"), false)
  await app.select('相容性目標', 'claude-code')
  await app.click('檢查相容性', '.compatibility-panel')
  await app.waitText('將 allowed-tools 清單轉成共用的空格分隔格式')
  await app.fill('.compatibility-panel input', root)
  await app.click('確認匯出 ZIP', '.compatibility-panel')
  await app.waitText('已匯出 ZIP')
  const portableZip = join(root, 'desktop-fixture.zip')
  const zipBytes = await readFile(portableZip)
  assert.deepEqual(zipBytes.subarray(0, 4), Buffer.from([80, 75, 3, 4]))
  await app.click('確認匯出 ZIP', '.compatibility-panel')
  await app.waitText('目的資料夾已有同名 ZIP')
  assert.deepEqual(await readFile(portableZip), zipBytes)
  assert.equal(await readFile(join(source, 'SKILL.md'), 'utf8'), scanManifest)
  console.log('The desktop checks target permissions, previews conversion and exports without overwriting the source or ZIP.')

  await app.click('產生風險報告', '.risk-report')
  await app.waitText('100／100 · 優先人工審查')
  await app.waitText('已檢查 4 個檔案，3 個完成文字比對')
  await app.waitText('前一版本差異 · 版本')
  await app.waitText('新增線索 · 可能寫入明文憑證')
  const reportText = await app.run("document.querySelector('.risk-report').innerText")
  assert.match(reportText, /先處理標記項目，再匯出到此平台/)
  assert.equal(reportText.includes(syntheticValue), false)
  await app.select('報告平台', 'claude-code')
  await app.click('產生風險報告', '.risk-report')
  await app.waitText('Claude Code 相容性摘要')
  const claudeReport = await app.run("document.querySelector('.risk-report').innerText")
  assert.match(claudeReport, /可匯出此格式/)
  assert.equal(claudeReport.includes(scanManifest), false)
  console.log('The desktop risk report summarizes category scores, coverage, target-specific compatibility and previous-version changes.')

  const github = process.env.SKILL_HUB_TEST_GITHUB_URL
  if (github) {
    await app.openGroup('其他來源')
    await app.click('從 GitHub 匯入')
    await app.fill('dialog[open] input', github)
    await app.click('預覽套件', 'dialog[open]')
    await app.waitText('GitHub 提交', 125_000)
    await app.waitText('已核對下載檔案與來源提交的內容。')
    await app.click('加入匯入庫')
    await app.waitText('存入匯入庫。')
    await app.click('開啟匯入庫')
    await app.waitText('2 個 Skill')
    const remoteName = await app.run("Array.from(document.querySelectorAll('.skill-row strong')).map(name => name.textContent).find(name => name !== 'desktop-fixture')")
    assert.ok(remoteName)
    await app.chooseSkill(remoteName)
    await app.openGroup('版本與安全檢查')
    await app.click('檢查 GitHub 更新')
    await until(() => app.run("document.body.innerText.includes('匯入庫已是 GitHub 來源的目前版本') || document.body.innerText.includes('GitHub 更新預覽')"), 'the GitHub update check', 125_000)
    if (await app.run("document.body.innerText.includes('GitHub 更新預覽')")) {
      await app.click('套用到匯入庫')
      await app.waitText('已套用 GitHub 更新到匯入庫。')
    }
    await app.click('產生風險報告', '.risk-report')
    await app.waitText('儲存的來源提交')
    const githubReport = await app.run("document.querySelector('.risk-report').innerText")
    assert.match(githubReport, /GitHub 來源/)
    assert.match(githubReport, /儲存的來源提交\s+[0-9a-f]{40}/)
    console.log('The Windows desktop preview, import, update check, and risk report were verified against public GitHub.')
  }

  await app.chooseSkill('desktop-fixture')
  await app.openGroup('部署與移除')
  await app.click('封存 Skill')
  await app.click('確認封存', 'dialog[open]')
  await app.waitText('已移到封存清單。')
  assert.equal(await app.run("Array.from(document.querySelectorAll('.skill-row strong')).some(name => name.textContent === 'desktop-fixture')"), false)
  await app.click('封存清單', '.workspace-actions')
  await app.chooseSkill('desktop-fixture')
  await app.click('恢復到匯入庫')
  await app.waitText('已恢復到匯入庫。')
  await app.click('開啟匯入庫')
  await app.chooseSkill('desktop-fixture')
  await app.waitText('Fixture tag')
  assert.equal(await readFile(join(source, 'SKILL.md'), 'utf8'), scanManifest)
  console.log('Desktop archives and restores a catalog item with its tags and source intact.')

  await app.click('上次偵測紀錄')
  await app.chooseSkill('consent-fixture')
  await app.click('加入匯入庫')
  await app.waitText('已將 consent-fixture 存入匯入庫。')
  await app.click('開啟匯入庫')
  await app.chooseSkill('consent-fixture')
  await app.openGroup('部署與移除')
  await app.select('平台', 'codex')
  await app.click('查看目標')
  await app.waitText('原位置已安裝')
  const externalAsset = join(root, '.codex', 'skills', 'consent-fixture', 'assets', 'data.bin')
  await app.click('解除安裝', '.deployment-actions')
  await app.click('確認解除安裝', 'dialog[open]')
  await app.waitText('解除安裝備份')
  await assert.rejects(readFile(externalAsset), { code: 'ENOENT' })
  await app.click('還原備份', '.backup-list')
  await app.click('確認還原備份', 'dialog[open]')
  await app.waitText('還原備份完成。')
  assert.deepEqual(await readFile(externalAsset), Buffer.from([1]))
  console.log('Desktop uninstalls an imported local Skill from its original platform and restores the exact attachment.')
} catch (error) {
  if (app) {
    const status = await app.run("Array.from(document.querySelectorAll('[role=alert], .issues, .detail')).map(node => node.innerText).filter(Boolean).join('\\n').slice(0, 2000)").catch(() => '')
    if (status) console.error(status)
  }
  throw error
} finally {
  await app?.close()
  const resolved = await realpath(root)
  const name = relative(temp, resolved)
  if (!isAbsolute(name) && /^skill-hub-desktop-[^\\/]+$/.test(name)) {
    await rm(resolved, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  }
}
