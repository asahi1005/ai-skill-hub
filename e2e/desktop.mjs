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
    fill: (selector, value) => run(`(() => { const input = document.querySelector(${JSON.stringify(selector)}); if (!input) throw Error('Input unavailable'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, ${JSON.stringify(value)}); input.dispatchEvent(new Event('input', { bubbles: true })); })()`),
    select: (label, value) => run(`(() => { const select = Array.from(document.querySelectorAll('.target-form label')).find(label => label.firstChild.textContent.trim() === ${JSON.stringify(label)})?.querySelector('select'); if (!select) throw Error('Select unavailable'); select.value = ${JSON.stringify(value)}; select.dispatchEvent(new Event('change', { bubbles: true })); })()`),
    check: (label) => run(`(() => { const checkbox = Array.from(document.querySelectorAll('dialog[open] .sync-platforms label')).find(label => label.textContent.trim() === ${JSON.stringify(label)})?.querySelector('input'); if (!checkbox) throw Error('Checkbox unavailable'); if (!checkbox.checked) checkbox.click(); })()`),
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
await fixture(join(root, '.claude', 'skills'), 'consent-fixture', Uint8Array.of(1))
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
  console.log('Desktop starts empty and scans known folders only after confirmation.')

  await app.click('輸入 Skill 路徑')
  await app.fill('dialog[open] input', join(source, 'SKILL.md'))
  await app.click('讀取路徑', 'dialog[open]')
  await app.waitText('desktop-fixture')
  await app.click('加入匯入庫')
  await app.waitText('已將 desktop-fixture 存入匯入庫')
  await app.click('開啟匯入庫')
  await app.waitText('2 個套件檔案')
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
  await app.waitText('從 Skill 資料夾開始')
  await app.click('開啟匯入庫')
  await app.waitText('2 個套件檔案')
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

  const github = process.env.SKILL_HUB_TEST_GITHUB_URL
  if (github) {
    await app.click('從 GitHub 匯入')
    await app.fill('dialog[open] input', github)
    await app.click('預覽套件', 'dialog[open]')
    await app.waitText('GitHub 提交', 125_000)
    await app.click('加入匯入庫')
    await app.waitText('存入匯入庫。')
    await app.click('開啟匯入庫')
    await app.waitText('2 個 Skill')
    assert.equal(await app.run("Array.from(document.querySelectorAll('.skill-row strong')).some(name => name.textContent !== 'desktop-fixture')"), true)
    console.log('The Windows desktop preview and import were verified against public GitHub.')
  }
} finally {
  await app?.close()
  const resolved = await realpath(root)
  const name = relative(temp, resolved)
  if (!isAbsolute(name) && /^skill-hub-desktop-[^\\/]+$/.test(name)) {
    await rm(resolved, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
  }
}
