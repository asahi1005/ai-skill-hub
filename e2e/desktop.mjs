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
    selectTag: value => run(`(() => { const select = document.querySelector('.catalog-filters select'); if (!select) throw new Error('Classification selector unavailable'); select.value = ${JSON.stringify(value)}; select.dispatchEvent(new Event('change', { bubbles: true })); })()`),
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
const installedRoot = join(root, '.codex', 'skills')
const installed = await fixture(installedRoot, 'consent-fixture', Uint8Array.of(1))
const installedAsset = join(installed, 'assets', 'data.bin')
let app

try {
  app = await launch(root, 1)
  await app.waitText('從 Skill 資料夾開始')
  assert.equal(await app.run("document.querySelector('.workspace-menu').open"), false)
  assert.equal(await app.run("document.body.innerText.includes('consent-fixture')"), false)
  await app.click('偵測常用位置')
  await app.waitText('允許掃描常用的 Skill 資料夾？')
  await app.click('取消', 'dialog[open]')
  assert.equal(await app.run("document.body.innerText.includes('consent-fixture')"), false)
  await app.click('偵測常用位置')
  await app.click('允許掃描', 'dialog[open]')
  await app.chooseSkill('consent-fixture')
  await app.openGroup('管理工具')
  assert.equal(await app.run("Array.from(document.querySelectorAll('button')).some(button => /情境設定|AI 連線|載入範例/.test(button.textContent))"), false)

  assert.equal(await app.run("document.querySelector('.detail .path').textContent"), join(installed, 'SKILL.md'))
  await app.click('加入使用庫')
  await app.waitText('已將 consent-fixture 存入使用庫。')
  await app.waitText('我的使用庫')
  await app.fill('.classification-form input', '文件整理，程式開發')
  await app.click('儲存分類')
  await app.waitText('已儲存分類。')
  await app.waitText('文件整理')
  await app.waitText('程式開發')
  assert.equal(await app.run("document.querySelector('.detail').innerText.includes('檢查依賴')"), false)

  await app.click('輸入 Skill 路徑', '.workspace-actions')
  await app.fill('dialog[open] input', source)
  await app.click('讀取路徑', 'dialog[open]')
  await app.chooseSkill('desktop-fixture')
  await app.click('加入使用庫')
  await app.waitText('已將 desktop-fixture 存入使用庫。')
  assert.equal(await app.run("document.querySelector('.skill-row[aria-current=true] strong').textContent"), 'desktop-fixture')
  await app.fill('.classification-form input', '報表')
  await app.click('儲存分類')
  await app.waitText('已儲存分類。')
  await app.selectTag('文件整理')
  assert.equal(await app.run("Array.from(document.querySelectorAll('.skill-row strong')).map(node => node.textContent).join(',')"), 'consent-fixture')
  await app.selectTag('')
  await app.fill('input[aria-label="搜尋 Skill"]', '報表')
  assert.equal(await app.run("Array.from(document.querySelectorAll('.skill-row strong')).map(node => node.textContent).join(',')"), 'desktop-fixture')
  console.log('Desktop imports both detected and manually selected Skills and filters custom categories.')

  await app.close()
  app = await launch(root, 2)
  await app.waitText('我的使用庫')
  await app.waitText('2 個 Skill')
  await app.waitText('程式開發')
  await app.waitText('報表')
  assert.equal(await app.run("document.querySelector('.workspace-menu').open"), false)
  await app.openGroup('管理工具')
  await app.click('上次偵測紀錄')
  await app.waitText('上次偵測紀錄')
  await app.chooseSkill('consent-fixture')
  await app.click('使用庫', '.workspace-actions')
  await app.chooseSkill('desktop-fixture')
  await app.click('從使用庫移除')
  await app.click('取消', 'dialog[open]')
  await app.chooseSkill('desktop-fixture')
  await app.click('從使用庫移除')
  await app.click('確認移除', 'dialog[open]')
  await app.waitText('已移到封存清單。')
  assert.equal(await app.run("Array.from(document.querySelectorAll('.skill-row strong')).some(name => name.textContent === 'desktop-fixture')"), false)
  assert.deepEqual(await readFile(join(source, 'assets', 'data.bin')), Buffer.from([0, 255, 42]))
  await app.click('封存清單', '.workspace-actions')
  await app.chooseSkill('desktop-fixture')
  await app.click('恢復到使用庫')
  await app.waitText('已恢復到使用庫。')
  await app.click('使用庫', '.workspace-actions')
  await app.chooseSkill('desktop-fixture')
  await app.waitText('報表')
  console.log('The library, scan history and categories survive a restart and archive recovery.')

  await app.chooseSkill('consent-fixture')
  await app.openGroup('平台檔案移除與還原')
  await app.click('查找平台檔案')
  await app.waitText('原位置已安裝')
  assert.equal(await app.run("document.querySelector('details[open] .deployment .path').textContent"), installed)
  await app.click('移除平台檔案')
  await app.click('取消', 'dialog[open]')
  assert.deepEqual(await readFile(installedAsset), Buffer.from([1]))
  await app.click('移除平台檔案')
  await app.click('確認移除平台檔案', 'dialog[open]')
  await app.waitText('移除備份')
  await assert.rejects(readFile(installedAsset), { code: 'ENOENT' })
  await app.click('還原備份', '.backup-list')
  await app.click('確認還原備份', 'dialog[open]')
  await app.waitText('還原備份完成。')
  assert.deepEqual(await readFile(installedAsset), Buffer.from([1]))
  console.log('Desktop backs up a removed original Skill and restores its attachment byte for byte.')

  const github = process.env.SKILL_HUB_TEST_GITHUB_URL
  if (github) {
    await app.openGroup('其他來源')
    await app.click('從 GitHub 匯入')
    await app.fill('dialog[open] input', github)
    await app.click('預覽套件', 'dialog[open]')
    await app.waitText('GitHub 提交', 125_000)
    await app.click('加入使用庫')
    await app.waitText('3 個 Skill')
    await app.waitText('存入使用庫。')
    console.log('Desktop imports the complete package from public GitHub into the usage library.')
  }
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
