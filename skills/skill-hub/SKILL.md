---
name: skill-hub
description: 啟動並開啟本機 AI Skill Hub，讓使用者從 Codex 檢視、掃描或匯入 Skill。適用於使用者呼叫 $skill-hub 或要求開啟 AI Skill Hub。
---

# AI Skill Hub

1. 從目前工作區或直屬的 `ai-skill-hub` 資料夾找出同時包含 `package.json`（名稱為 `ai-skill-hub`）和 `local/server.mjs` 的專案。如果兩處都沒有，就請使用者提供專案路徑。
2. 從桌面主機以有限時間請求 `http://127.0.0.1:4174/`。既有服務須回傳 HTTP 200，頁面須包含 `AI Skill Hub` 標題及 `skill-hub-local-scan` 標記。若連接埠被其他服務占用，回報衝突。
3. 若服務未執行，先在專案內準備依賴 `pnpm install --frozen-lockfile`（依賴尚未安裝時），執行 `pnpm build:offline`，再用 `pnpm start` 啟動。保留服務程序並重做 HTTP 檢查。
4. 優先使用同一網址的既有 Codex 分頁。需要新分頁時，用 `open_in_codex` 在右側開啟已驗證的網址。若目前無面板工具，提供本機連結。

開啟 Hub 後，由使用者選擇資料夾或在畫面上批准掃描。從 GitHub 匯入時保留先預覽、再由使用者決定是否儲存的流程。
