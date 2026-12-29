# 本草＋演化論 Rust 翻寫四層化 — 分析與計劃

日期：2026-12-30。狀態：已併入原 repo `develop`（rust v0.1.1／repo v1.0.285）；原 CRA/Firebase 版保留。

## 背景與邊界

- Wang 已核准建置翻寫；主要工作＝所有遊戲翻寫 Rust＋四層架構
  （平台 boardgamegroup ＞ 遊戲 ＞ 桌遊核心 boardgame-core ＞ 颶風遊戲引擎）。
- 原 repo `cancleeric/Gress-Herbalism`（CRA＋Firebase＋Express/Socket.io＋Supabase；
  演化論在 app 內 `/lobby/evolution`，無獨立 repo）。本批只以純文字閱讀
  README、`docs/本草/GAME_RULES.md`（v3.2）、`docs/演化論/GAME_RULES_EVOLUTION.md`
  （v1.2）作為規則來源；原 VERSION 讀得 `1.0.283`（master）。
- Wang 已放行併入原 repo：staging 內容落本 repo `rust/` workspace，
  PR 只併 `develop`（main／master／生產不動），原 CRA/Firebase 版保留不刪。

## 演化論先拆獨立遊戲層（本批核心決策）

原 app 內兩款遊戲共用 CRA/Firebase 殼；四層化後拆為兩個獨立遊戲層，
各自 game_id、記錄、存檔、上傳佇列，平台目錄各自一張卡：

| 遊戲 | crate | game_id | variant |
|---|---|---|---|
| 本草 Herbalism | `crates/herbalism-core` | `herbalism` | `4p-bots`（單人＋3 Bot；規則 3–4 人） |
| 演化論 Evolution | `crates/evolution-core` | `evolution` | `3p-bots`（單人＋2 Bot；規則 2–4 人） |

共用只剩薄殼 crate `crates/gress-wasm` 與 `web/` 單畫面（分頁切換兩款），
規則零共用、JS 零規則。

## 四層對照

| 層 | 本批落點 | 契約 |
|---|---|---|
| 平台 boardgamegroup | 只落註冊計劃（見下），不改平台碼 | 目錄卡、同源 live、記錄上傳端點 |
| 遊戲（本草／演化論） | 兩 core crate 規則＋狀態機＋Bot；wasm 薄殼；web 只投影／送命令 | 命令進、JSON 狀態投影出 |
| 桌遊核心 boardgame-core v0.2.6（rev `9bc126a`，現行 develop HEAD） | `Rng`（引擎 re-export）、`Deck/Hand/Discard/Die`、`session::GameSession/GameRecord`、`save::SaveSnapshot` | 終局產 `GameRecord`＋`validate()`；存檔 core 信封 |
| 颶風遊戲引擎 primitives | 經 boardgame-core 傳遞的 `Rng` | **未接引擎 GPU 場景／UI 系統**（明標未做） |

## 規則翻寫範圍（依上列規則文件）

### 本草（分母）
1. 14 張牌（紅2黃3綠4藍5）、2 蓋牌、4 人各 3 張、只看自己手牌
2. 問牌：選兩不同色＋目標（含已退出者）＋三式（各一張／一種全部／給一張要全部），誠實給牌、「沒有」記錄
3. 問牌後預測（可跳過，公開記錄）→ 結束回合
4. 猜牌（兩色可重複、順序無關）→ 跟猜階段（逐位決定）→ 結算：
   猜對 +3、跟對 +1、跟錯 −1（下限 0）、預測 ±1（下限 0）；
   猜錯猜者＋跟猜者退出當局、蓋牌保持隱藏
5. 只剩一人強制猜牌；跳過已退出者；當局結束→下一局（分數保留、起始玩家輪替）
6. 首達 7 分整場結束；Bot 補位（問牌／預測／猜牌／跟猜全自動）
7. GameRecord＋validate、SaveSnapshot、web 上傳佇列＋排行榜 fail-closed

### 演化論（分母）
1. 84 張雙面卡（性狀面 1–2 性狀）、每人 6 張、起始玩家
2. 演化階段：創造生物／賦予性狀（雙性狀選一、不可重複、肉食⊥腐食）／跳過，全跳過進下一階段
3. 食物供給：骰數依人數（2人 1d+2、3人 2d、4人 2d+2）紅色食物入中央
4. 進食階段：食量 1＋性狀加成；草食取紅、肉食攻擊（+2 藍、獵物滅絕、每階段一次）；
   防禦性狀（偽裝／銳目、水生、巨化、穴居、敏捷擲骰、斷尾、擬態、毒液）、
   腐食、脂肪組織、冬眠、寄生蟲（放對手 +2）、掠奪、踐踏、
   互動性狀（溝通／合作連鎖、共生代表動物限制）
5. 滅絕與抽牌：未吃飽滅絕、食物標記移除（脂肪保留）、抽存活生物數+2（無生物無手牌補 6）、起始玩家輪替
6. 牌庫抽完進行最後一回合→計分（生物 +2、性狀卡 +1、+1/+2 性狀額外分、寄生蟲算宿主、平手比棄牌數）
7. Bot 補位（演化／進食／攻擊全自動）、GameRecord＋validate、SaveSnapshot、上傳佇列

未驗證明標：84 張牌的官方逐卡性狀配對與張數分配，規則文件未列；
本批以 19 種性狀確定性組 84 張 staging 牌組，**不宣稱官方配牌**。
本草 Bot 推理為啟發式（依自己手牌剩餘量估計），非原 AI 移植。

## 未做（明標，不灌分母）
- Firebase 登錄／Firestore、Express/Socket.io 連線對戰、Supabase/PostgreSQL DB：未做
- 平台註冊（boardgamegroup 目錄卡／stage／live）：只落計劃，未改平台
- 颶風引擎 GPU 場景／真 3D：未做（web 為單畫面 DOM 投影）
- 真人完整局／iPhone 實機：未驗（headless 桌機＋手機尺寸截圖自看）

## 平台註冊計劃（移植批依序）
1. ✅ 兩 core＋wasm＋web 已併入 `Gress-Herbalism` repo `rust/` workspace，
   版號升版（rust 0.1.1／repo 1.0.285），PR 只併 `develop`。
2. boardgamegroup：目錄加 `herbalism`／`evolution` 兩卡（fail-closed，
   無同源產物不 live）、`stage-games.sh` stage 兩款 web 產物。
3. 記錄上傳走平台既有 `POST /api/v1/records`（GameRecord 原文、digest 冪等），
   排行榜 `GET /api/v1/games/<id>/leaderboard`；web 佇列已照此契約寫。
