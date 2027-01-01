# #131 切片驗證：本草＋演化論 v0.1.5（boardgamegroup #131）

玩家看得到：有。開頁標題顯示「本草＋演化論 v0.1.5 · 桌遊核心
v0.2.83 · 颶風引擎 API 1」（手機 390 首屏可見，截圖
docs/proof-131/mobile-badge.png、錄影 docs/proof-131/mobile.webm
實際切演化論分頁再回本草操作一步）。

## 本批做了什麼

- boardgame-core v0.2.6（rev 9bc126a）→ v0.2.83 現行版
  （rev df9d55754135a797a9b583efe53b4b137f4535fe），
  herbalism-core／evolution-core 兩 core 同步，Cargo.lock 同步。
- 遊戲升版 v0.1.4→v0.1.5（workspace 版號 0.1.3 一併對齊
  0.1.5、rust/VERSION 同步），wasm 重建。
- 三組版號徽章＋防漂移 scripts/verify-versions-131.mjs
  （版號／徽章／兩 core rev／引擎 API＋桌機手機實際操作）。

## 證據

- cargo test 15 passed（本草 8＋演化論 7）。
- verify-versions-131 15/15 ALL PASS（桌機 1440＋手機 390
  兩分頁切換、本草實際操作、無溢出、無頁面錯誤＋錄影）。
- verify-platform-port 8/8：本草／演化論各離線完整局入共用
  PlatformPort 佇列、重連兩筆記錄上傳、佇列排空。
- verify-launch 5/5：ruleset／seed／pack 解析。

## blocked 明標（#131 不關單）

- 原 repo Rust 2.2%（rs 82,691B／js·ts·mjs 3,631,522B，含
  CRA/Firebase 前後端未翻寫、後端耦合未拆）；呈現仍 DOM
  投影，非颶風引擎 GPU 渲染；演化論 84 張官方逐卡配對未驗證。
- iPhone 實機未驗；未公開部署；平台 MOD 包版號對齊另批。
- 只併 develop，main／master／生產未動。
