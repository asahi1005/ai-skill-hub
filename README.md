# AI Skill Hub

本機優先的跨平台 AI Skill 管理工具。P0 測試版可從本機資料夾找出 SKILL.md，搜尋清單，並查看中繼資料、基本格式檢查與原文。

## 測試所選資料夾

完成 `pnpm build:offline` 後，可直接用 Edge 或 Chrome 開啟 `dist-offline/index.html`。也可執行 `pnpm start`，開啟 `http://127.0.0.1:4174/`。

在 Codex 安裝 [skill-hub](skills/skill-hub/SKILL.md) 後，可在本專案的工作區呼叫 `$skill-hub`，開啟或啟動本機介面。

首頁從空白開始。按「選取 Skill 資料夾」，在系統視窗選擇資料夾或貼上路徑。瀏覽器會解析所選資料夾及子資料夾中的 SKILL.md，顯示 Skill 名稱、描述、相對路徑、格式提示及原文。

也可用「開啟單檔」選擇一份 SKILL.md，或用「載入範例」查看內建範例。手動選取由瀏覽器唯讀處理，「清除結果」或重新整理會回到空白首頁。

使用 `pnpm start` 啟動的本機版本另有「偵測常用位置」。每次都會先顯示 Codex、Claude Code 和 Gemini CLI 的候選目錄，按「允許掃描」才會由本機服務唯讀掃描，按「取消」會回到原畫面。結果只保留在目前頁面，所用的目錄由程式固定，並包含設定的 `CODEX_HOME`。直接開啟離線 HTML 可使用手動選取。

## 匯入 Skill

在本機測試版開啟一份 Skill，從詳情按「加入匯入庫」。也可按「從 GitHub 匯入」並貼上公開專案、Skill 資料夾或 SKILL.md 的連結。專案首頁會嘗試讀取預設分支根目錄的 SKILL.md。GitHub 內容會先開成預覽，供確認後儲存。

「開啟匯入庫」會載入在同一瀏覽器設定檔、同一本機網址儲存的快照。相同來源和內容會合併，且清除目前畫面不會刪除已匯入的項目。這一階段保存 SKILL.md 和來源資料，完整 Skill 附件及平台安裝安排在後續開發。

## 開發

準備 Node.js 22.12 以上及 pnpm。Windows 桌面開發還需要 Rust、Microsoft C++ Build Tools 及 WebView2。詳見 [Tauri 2 開發環境](https://v2.tauri.app/start/prerequisites/)。

```powershell
pnpm install
pnpm dev
pnpm test
pnpm build
pnpm build:offline
```

`pnpm dev` 在 `http://127.0.0.1:1420` 啟動網頁預覽。執行桌面版時，先停止網頁預覽，再執行 `pnpm tauri dev`，由 Tauri 啟動 Vite。

### Windows 桌面測試版

使用鎖定的 Rust 依賴建置桌面執行檔。

```powershell
pnpm tauri build --debug --no-bundle --ci -- --locked
```

建置完成後，開啟 `src-tauri/target/debug/ai-skill-hub.exe`。首頁顯示「Skill 資料庫」，按「載入範例」可確認清單和詳情能正常顯示。

桌面程式啟動時會在應用程式的本機資料目錄初始化 `catalog/skills.sqlite3`。SQLite 目前提供原生索引、部署紀錄與設定的儲存介面。匯入庫畫面目前仍使用既有的瀏覽器儲存。

可用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib` 驗證 SQLite 遷移與持久性。

原生探索模組可從明確提供的使用者目錄與工作區找出 Codex、Claude Code 和 Gemini CLI 的 Skill。每個搜尋根目錄只讀取本層與直接子資料夾的 `SKILL.md`，共用目錄會保留所有適用平台。命令偵測檢查指定的 PATH 目錄，Skill 探索只讀取文件。

原生本機匯入可將單一 Skill 資料夾的 `SKILL.md`、檔案附件與空目錄一起保存到 SQLite。重新匯入同一來源會以單筆交易更新內容。每份上限為 32 MiB、2,048 個項目與 32 層，`SKILL.md` 上限為 1 MiB。匯入忽略 `.git`，遇到連結或不支援的路徑會中止。桌面畫面的選取與匯入操作會在 IPC 階段接上這項功能。

原生 GitHub 匯入支援公開專案首頁、`tree` 資料夾、`blob` 的 `SKILL.md` 及其 Raw 連結。專案首頁使用預設分支。資料夾內的 `SKILL.md` 和附件都來自同一個提交，SQLite 會保存來源網址與提交 SHA。匯入沿用本機的大小與路徑限制，並在遇到 Git 子模組或不完整的檔案清單時中止。分支名稱含 `/` 時可在連結中編碼為 `%2F`，也可以使用提交 SHA 指定版本。桌面匯入介面會在 IPC 階段接上原生功能。

原生安裝支援為 Codex、Claude Code 或 Gemini CLI 選擇使用者或工作區範圍。Codex 預設使用 `.agents/skills`，也可指定 Codex 主目錄。Gemini CLI 同樣會讀取 `.agents/skills`，選 Gemini CLI 安裝時則使用 `.gemini/skills`。Claude Code 使用 `.claude/skills`。[Codex 文件](https://learn.chatgpt.com/docs/build-skills) · [Claude Code 文件](https://code.claude.com/docs/en/skills) · [Gemini CLI 文件](https://geminicli.com/docs/cli/skills/)

安裝會在 Skill 目錄旁準備完整套件，再移入目標。若有同名檔案或資料夾，原內容會保留。中斷後可用同一個 Skill 和目標重試。可執行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib core::installation` 在隔離目錄驗證。桌面安裝按鈕會在第 8 步接上。

已由 Hub 安裝的 Skill 可以停用、重新啟用或解除安裝。停用會將 Skill 和附件移到平台 Skill 目錄旁，重新啟用時移回。解除安裝會保留一份可還原的備份，也可手動備份當前版本。備份可以還原到原目標，若已有同名檔案或資料夾，現有內容會保留。可執行 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib core::lifecycle` 驗證。桌面操作介面會在第 8 步接上。

## 架構圖

將本資料夾設為 Codex 工作區後，執行 `$arch-studio` 開啟圖表。優先度、檔案用途及直接依賴定義在 `architecture.json`。Checkfile 自動更新檔案狀態。圖上的檔案到齊代表已配置該模組的預定檔案，功能驗收以建置與測試結果為準。
