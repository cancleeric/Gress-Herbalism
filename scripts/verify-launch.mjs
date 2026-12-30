#!/usr/bin/env node
import http from 'node:http'
import { readFile } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { extname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'
import { homedir } from 'node:os'

const root = fileURLToPath(new URL('../rust/web/', import.meta.url))
const pwCandidates = [process.env.PLAYWRIGHT_PATH,
  fileURLToPath(new URL('../../boardgamegroup/node_modules/@playwright/test/index.mjs', import.meta.url)),
  join(homedir(), 'workspace/repos/boardgamegroup/node_modules/@playwright/test/index.mjs')]
const pw = pwCandidates.find(c => c && existsSync(c))
const { chromium } = await import(pw)
const types = { '.html': 'text/html', '.mjs': 'text/javascript', '.wasm': 'application/wasm' }
const server = http.createServer(async (req, res) => {
  const urlPath = req.url.split('?')[0]
  const path = normalize(join(root, urlPath === '/' ? 'index.html' : urlPath))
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
async function openAt(query, viewport = { width: 1280, height: 800 }) {
  const page = await browser.newPage({ viewport })
  const errors = []
  page.on('pageerror', e => errors.push(String(e)))
  await page.goto(base + '/' + query)
  await page.waitForFunction(() => document.title.includes('✓'), null, { timeout: 20000 })
  const snap = await page.evaluate(() => ({
    hbOn: document.querySelector('#tab-hb').classList.contains('on'),
    evOn: document.querySelector('#tab-ev').classList.contains('on'),
    status: document.querySelector('#status').textContent,
    players: document.querySelector('#players').textContent,
    log: document.querySelector('#log').textContent,
  }))
  return { page, snap, errors }
}
const hb = await openAt('?seed=7&ruleset=hb')
const hbMobile = await openAt('?seed=7&ruleset=herbalism', { width: 390, height: 844 })
check('ruleset hb/herbalism same seed same players desktop/mobile',
  hb.snap.hbOn && hbMobile.snap.hbOn && hb.snap.players === hbMobile.snap.players)
const ev = await openAt('?seed=7&ruleset=evolution')
check('ruleset evolution opens evolution tab', ev.snap.evOn && ev.snap.status !== hb.snap.status, ev.snap.status)
const demo = await openAt('?seed=7&ruleset=hb&pack=demo')
check('pack=demo plays demo steps', demo.snap.log !== hb.snap.log || demo.snap.status !== hb.snap.status)
const legacy = await openAt('?demo=ev')
check('legacy demo key rejected, still loads herbalism', legacy.snap.hbOn && legacy.errors.length === 0, legacy.errors.join(';'))
check('no page errors', [hb, hbMobile, ev, demo].every(x => x.errors.length === 0))
await hbMobile.page.screenshot({ path: process.env.SCREENSHOT ?? 'rust/evidence/gress-launch-mobile.png' })
await browser.close()
server.close()
console.log(`\n${pass} PASS / ${fail} FAIL`)
process.exit(fail ? 1 : 0)
