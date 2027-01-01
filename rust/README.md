# rust/ — 本草＋演化論 Rust 四層化（v0.1.5，repo v1.0.287）

Rust 翻寫 workspace，已併入原 repo `cancleeric/Gress-Herbalism` 的 `develop`
（Wang 放行；原 CRA/Firebase 版保留不刪，main／master／生產未動）。
平台註冊 live 由 boardgamegroup 另一線處理，本目錄提供可 stage 靜態包
`web/`（`index.html`＋`gress_wasm.wasm`）。分析、規則範圍見
`docs/ANALYSIS-PLAN.md`。

演化論已先拆獨立遊戲層：兩款各自 crate／game_id／記錄／上傳佇列。

- `crates/herbalism-core`（game_id `herbalism`）：14 牌（紅2黃3綠4藍5）、
  2 蓋牌、問牌三式（含向已退出者問）、問後預測、猜牌＋跟猜結算
  （+3／±1、下限 0）、只剩一人強制猜、首達 7 分；單人＋3 Bot。
- `crates/evolution-core`（game_id `evolution`）：84 張雙面卡、演化／
  食物供給（骰依人數）／進食／滅絕抽牌四階段、19 性狀（肉食攻擊與
  偽裝/水生/巨化/穴居/敏捷/斷尾/擬態/毒液防禦、腐食、脂肪、冬眠、
  寄生蟲、掠奪、踐踏、溝通/合作連鎖、共生）、最後一回合計分
  （生物+2、性狀+1、加成額外分、平手比棄牌）；單人＋2 Bot。
  84 張官方逐卡配對未驗證，staging 確定性組牌，不宣稱官方配牌。
- 兩 core 依賴 boardgame-core v0.2.83 現行版（rev `df9d557`，boardgamegroup #131 切片）：
  `Rng`、`Deck/Die`、`GameSession/GameRecord`（終局 validate）、
  `SaveSnapshot`。
- `crates/gress-wasm`：WASM 薄殼，JS 只送命令、讀 JSON 投影。
- `web/`：單畫面分頁兩款（桌機＋手機），終局入上傳佇列
  （localStorage `<game_id>-upload-queue`，同源 POST `/api/v1/records`、
  離線保留、400 死信），排行榜 GET fail-closed 未連線明標。
  重建 wasm：`cargo build -p gress-wasm --target wasm32-unknown-unknown
  --release` 後複製 `gress_wasm.wasm` 到 `web/`。
- `evidence/`：headless chromium 實際操作截圖（兩款 × 桌機/手機，
  `?demo=hb|ev` 固定 seed 操作問牌/預測、創造生物/跳過後 Bot 補位）。

測試：`cargo test`（15 項：本草 8、演化論 7，含全 Bot 整場打完＋
GameRecord validate 往返）。

未做明標：Firebase/連線對戰/Supabase、平台註冊 live（另一線）、
颶風引擎 GPU、官方逐卡配牌、真人完整局／iPhone 實機。
