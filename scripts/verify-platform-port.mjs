#!/usr/bin/env node
import http from 'node:http'
import { readFile } from 'node:fs/promises'
import { extname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../rust/web/', import.meta.url))
import { existsSync } from 'node:fs'
import { homedir } from 'node:os'
const pwCandidates = [process.env.PLAYWRIGHT_PATH,
  fileURLToPath(new URL('../../boardgamegroup/node_modules/@playwright/test/index.mjs', import.meta.url)),
  join(homedir(), 'workspace/repos/boardgamegroup/node_modules/@playwright/test/index.mjs')]
const pw = pwCandidates.find(c => c && existsSync(c))
const { chromium } = await import(pw)
const records = []
const types = { '.html': 'text/html', '.mjs': 'text/javascript', '.wasm': 'application/wasm' }
const server = http.createServer(async (req, res) => {
  if (req.url.startsWith('/api/v1/records') && req.method === 'POST') {
    let body = ''
    for await (const chunk of req) body += chunk
    records.push(JSON.parse(body))
    res.writeHead(201, { 'content-type': 'application/json' })
    return res.end(JSON.stringify({ ok: true, duplicate: false }))
  }
  if (req.url.includes('/leaderboard')) {
    res.writeHead(200, { 'content-type': 'application/json' })
    return res.end(JSON.stringify({ entries: records.map((r, i) => ({ rank: i + 1, display_name: 'P', best_score: 1, games: 1, wins: 1 })) }))
  }
  const path = normalize(join(root, req.url === '/' ? 'index.html' : req.url.split('?')[0]))
  try {
    const data = await readFile(path)
    res.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' })
    res.end(data)
  } catch { res.writeHead(404); res.end() }
})
await new Promise(r => server.listen(0, '127.0.0.1', r))
const base = `http://127.0.0.1:${server.address().port}`
let pass = 0, fail = 0
const check = (name, ok, extra = '') => { console.log(`${ok ? 'PASS' : 'FAIL'} ${name} ${extra}`); ok ? pass++ : fail++ }

const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 390, height: 844 } })
const errors = []
page.on('pageerror', e => errors.push(String(e)))
await page.route('**/api/v1/**', route => route.abort())
async function playUntilFinished(clickIds, maxSteps) {
  for (let i = 0; i < maxSteps; i++) {
    const finished = await page.evaluate(() =>
      document.querySelector('#status')?.textContent?.includes('整場結束')
      || document.querySelector('#controls')?.textContent?.includes('獲勝'))
    if (finished) return true
    const acted = await page.evaluate(ids => {
      for (const id of ids) {
        const el = document.getElementById(id)
        if (el && !el.disabled) { el.click(); return id }
      }
      const skip = document.querySelector('[data-p="9"]')
      if (skip) { skip.click(); return 'skip-predict' }
      return ''
    }, clickIds)
    await page.waitForTimeout(acted ? 40 : 300)
  }
  return false
}
await page.goto(base + '/')
await page.waitForFunction(() => document.title.includes('✓'), null, { timeout: 20000 })
const hbDone = await playUntilFinished(['guess', 'nofollow', 'next'], 4000)
check('herbalism full game finished', hbDone, await page.textContent('#status'))
await page.waitForTimeout(600)
const hbQueued = await page.evaluate(() => JSON.parse(localStorage.getItem('herbalism-upload-queue') || '{}'))
check('herbalism offline queued in shared port', hbQueued.entries?.length === 1, JSON.stringify(hbQueued.entries?.length))
await page.click('#tab-ev')
await page.waitForTimeout(300)
const evDone = await playUntilFinished(['pass'], 4000)
check('evolution full game finished', evDone, await page.textContent('#status'))
await page.waitForTimeout(800)
const queued = await page.evaluate(() => JSON.parse(localStorage.getItem('evolution-upload-queue') || '{}'))
check('offline full game queued in shared port', queued.entries?.length === 1, JSON.stringify(queued.entries?.length))
check('queue shape is shared port {entries,done}', Array.isArray(queued.done))
await page.unroute('**/api/v1/**')
await page.reload()
await page.waitForFunction(() => document.querySelector('#upload-status')?.textContent?.includes('已上傳'), null, { timeout: 15000 }).catch(() => {})
check('both records uploaded after reconnect', records.length === 2 && records.some(r => r.game_id === 'herbalism') && records.some(r => r.game_id === 'evolution'), records.map(r => r.game_id).join(','))
const after = await page.evaluate(() => JSON.parse(localStorage.getItem('evolution-upload-queue') || '{}'))
check('queue drained, done recorded', after.entries?.length === 0 && after.done?.length === 1)
check('no page errors', errors.length === 0, errors.join(';').slice(0, 200))
await page.screenshot({ path: process.env.SCREENSHOT ?? 'docs/proof-platform-port.png' }).catch(() => {})
await browser.close()
server.close()
console.log(`\n${pass} PASS / ${fail} FAIL`)
process.exit(fail ? 1 : 0)
