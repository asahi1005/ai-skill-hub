# AI Skill Hub

本機優先的跨平台 Skill 管理工具。Windows V1.0 聚焦在偵測、匯入、分類、情境設定和可還原的移除。網頁預覽也可選取本機檔案、檢查格式與保存預覽。

## 測試所選資料夾

完成 `pnpm build:offline` 後，可直接用 Edge 或 Chrome 開啟 `dist-offline/index.html`。也可執行 `pnpm start`，開啟 `http://127.0.0.1:4174/`。

在 Codex 安裝 [skill-hub](skills/skill-hub/SKILL.md) 後，可在本專案的工作區呼叫 `$skill-hub`，開啟或啟動本機介面。

首頁從空白開始。按「選取 Skill 資料夾」，在系統視窗選擇資料夾或貼上路徑。瀏覽器會解析所選資料夾及子資料夾中的 SKILL.md，顯示 Skill 名稱、描述、相對路徑、格式提示及原文。

展開左側「管理工具」中的「其他來源」，可用「開啟單檔」選擇一份 SKILL.md。手動選取由瀏覽器唯讀處理，「關閉來源」或重新整理會回到空白首頁。

使用 `pnpm start` 啟動的本機版本另有「偵測常用位置」。每次都會先顯示 Codex、Claude Code 和 Gemini CLI 的候選目錄，按「允許掃描」才會由本機服務唯讀掃描，按「取消」會回到原畫面。結果只保留在目前頁面，所用的目錄由程式固定，並包含設定的 `CODEX_HOME`。直接開啟離線 HTML 可使用手動選取。

## 匯入 Skill

在網頁預覽開啟一份 Skill，從詳情按「加入匯入庫」。也可按「從 GitHub 匯入」並貼上公開專案、Skill 資料夾或 SKILL.md 的連結。GitHub 內容會先開成預覽，供確認後儲存。

網頁的「開啟匯入庫」會載入在同一瀏覽器設定檔、同一本機網址儲存的 SKILL.md 和來源資料。桌面版將完整套件儲存到自己的 SQLite 匯入庫。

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

### Windows 桌面版

使用鎖定的 Rust 依賴建置桌面執行檔。

```powershell
pnpm tauri build --debug --no-bundle --ci -- --locked
```

建置完成後，開啟 `src-tauri/target/debug/ai-skill-hub.exe`。正式版可從 [GitHub Releases](https://github.com/asahi1005/ai-skill-hub/releases) 下載 Windows x64 免安裝 ZIP，解壓縮後執行 `ai-skill-hub.exe`。桌面版會直接載入上次已儲存的匯入庫，初次使用可先授權偵測或輸入資料夾。

1. 按「輸入 Skill 路徑」貼上資料夾或 `SKILL.md` 的完整路徑。也可按「偵測常用位置」，確認列出的目錄後按「允許掃描」。
2. 選取 Skill，再按「加入匯入庫」。GitHub 套件可先用「從 GitHub 匯入」預覽，畫面會列出提交識別碼與檔案數。
3. 開啟匯入庫，選取 Skill、平台和範圍。按「查看目標」確認安裝位置，再安裝或管理該部署。
4. 按「跨平台同步」，選兩個以上的平台並預覽。確認後會把同一份匯入套件安裝到尚未部署的目標。各平台會各自列出結果，已有的檔案、差異與停用設定會保留。
5. 在「匯入庫版本」可查看歷史並回退到指定版本。GitHub 來源可檢查更新、預覽提交和檔案數，再套用到匯入庫。每個版本保留完整套件。平台上的部署可從「平台部署」管理。
6. 掃描本機後，可按「監控變更」並再次授權，讓目前清單隨 `SKILL.md` 新增、修改或移除而更新。可隨時停止，切換來源也會結束監控。在匯入庫選取本機套件後，可編輯 `SKILL.md` 並儲存為新版本，附件會沿用原版本。編輯操作的範圍是匯入庫。
7. 在匯入庫的「分類與依賴」設定標籤、收藏及依賴的 Skill 名稱。搜尋可比對標籤，也能以指定標籤或收藏篩選。依賴檢查會沿設定的依賴關係列出缺少項目、重名及循環，檢查範圍是匯入庫。
8. 按「情境設定」保存一組 Skill、平台和部署範圍。預覽確認後，可一起安裝缺少的 Skill。衝突與停用狀態會逐項列出，已成功套用的情境可在下次開啟時查看。
9. 在匯入庫按「靜態掃描」，可唯讀檢視當前版本中的腳本、程式附件及可能的明文憑證。結果提供檔案、行號及規則，偵測值留在本機套件內。介面會顯示文字比對涵蓋的檔案數，發現需要人工核對。[OWASP 靜態分析說明](https://community.owasp.org/Source_Code_Analysis_Tools)
10. 「靜態掃描」也會標示可能意圖覆寫既有指示或揭露內部提示的文字。權限提示區分 `SKILL.md` 的 `allowed-tools` 宣告，以及腳本中可能讀寫檔案、使用網路或執行命令的線索。掃描在本機完成，結果供人工審查，實際授權由 AI 平台控制。[OWASP 提示注入說明](https://genai.owasp.org/glossary/prompt-injection/) · [Claude Code 工具宣告規格](https://code.claude.com/docs/en/skills#pre-approve-tools-for-a-skill)
11. 桌面版從 GitHub 預覽匯入或檢查更新時，會將每個下載檔案與該提交檔案樹所列的 Git 物件識別碼比對。版本歷史的「比較此版本」會顯示從目前版本切到指定版本的檔案異動、執行屬性及安全線索增減。GitHub 更新預覽也會列出這些差異，供套用前檢視。先前已匯入的套件可比對儲存版本，來源核對會在下次下載時執行。[Git 物件格式](https://git-scm.com/docs/user-manual.html) · [GitHub 檔案樹 API](https://docs.github.com/en/rest/git/trees)
12. 匯入庫的「相容性與格式轉換」可選擇 Codex、Claude Code 或 Gemini CLI，檢查格式、平台路徑及執行環境線索。系統會顯示要調整的 YAML 欄位，並保留 Markdown 正文與附件。工具權限或執行政策無法對應時，介面會標示需人工處理的項目。確認預覽後，將完整套件另存為指定資料夾中的 ZIP，保留原版本與已安裝檔案。[Agent Skills 規格](https://agentskills.io/specification) · [Claude Code 欄位](https://code.claude.com/docs/en/skills#frontmatter-reference) · [Codex Skills](https://learn.chatgpt.com/docs/build-skills) · [Gemini CLI Skills](https://geminicli.com/docs/cli/creating-skills/)
13. 在匯入庫按「產生風險報告」，可檢視目前版本的來源提交、靜態線索、文字比對涵蓋率、選定平台的相容性，以及從前一個儲存版本到目前版本的變化。審查分數採各類線索的最高分加總，上限 100。50 分起優先人工審查，15 至 49 分建議核對。報告不執行套件，並省略比對到的內容值。[OWASP 風險評估方法](https://community.owasp.org/OWASP_Risk_Rating_Methodology)

常用操作在左側「管理工具」。偵測常用位置會保存名稱及路徑，可用「上次偵測紀錄」重新打開。已加入匯入庫的完整套件、分類和情境會在重開後保留。

選取已匯入的 Skill，展開「部署與移除」即可封存，之後可從「封存清單」恢復。要從平台移除，選擇對應平台與範圍並確認「解除安裝」。如果是原先就安裝的 Skill，先匯入其原始資料夾，解除安裝前會核對原位置的套件。解除安裝會保留備份，可在相同平台及範圍還原。

桌面程式將套件索引、附件、來源、安裝狀態與備份紀錄保存於應用程式本機資料目錄的 `catalog/skills.sqlite3`。

可用 `cargo test --locked --manifest-path src-tauri/Cargo.toml --lib` 驗證原生功能與 SQLite。建置桌面測試版後，`pnpm test:desktop` 會在隔離的暫存目錄啟動 Windows 桌面版，驗證掃描授權、附件、安裝、備份還原及重新開啟後的資料。設定 `SKILL_HUB_TEST_GITHUB_URL` 為公開 Skill 的連結可一併測試 GitHub 匯入。

原生探索模組可從明確提供的使用者目錄與工作區找出 Codex、Claude Code 和 Gemini CLI 的 Skill。每個搜尋根目錄只讀取本層與直接子資料夾的 `SKILL.md`，共用目錄會保留所有適用平台。命令偵測檢查指定的 PATH 目錄，Skill 探索只讀取文件。

桌面本機匯入可將單一 Skill 資料夾的 `SKILL.md`、檔案附件與空目錄一起保存到 SQLite。重新匯入同一來源會更新已保存的套件。每份上限為 32 MiB、2,048 個項目與 32 層，`SKILL.md` 上限為 1 MiB。匯入忽略 `.git`，遇到連結或不支援的路徑會中止。

桌面 GitHub 匯入支援公開專案首頁、`tree` 資料夾、`blob` 的 `SKILL.md` 及其 Raw 連結。專案首頁使用預設分支。資料夾內的 `SKILL.md` 和附件都來自同一個提交，SQLite 會保存來源網址與提交 SHA。匯入沿用本機的大小與路徑限制，並在遇到 Git 子模組或不完整的檔案清單時中止。分支名稱含 `/` 時可在連結中編碼為 `%2F`，也可以使用提交 SHA 指定版本。

原生安裝支援為 Codex、Claude Code 或 Gemini CLI 選擇使用者或工作區範圍。Codex 預設使用 `.agents/skills`，也可指定 Codex 主目錄。Gemini CLI 同樣會讀取 `.agents/skills`，選 Gemini CLI 安裝時則使用 `.gemini/skills`。Claude Code 使用 `.claude/skills`。[Codex 文件](https://learn.chatgpt.com/docs/build-skills) · [Claude Code 文件](https://code.claude.com/docs/en/skills) · [Gemini CLI 文件](https://geminicli.com/docs/cli/skills/)

安裝會在 Skill 目錄旁準備完整套件，再移入目標。若有同名檔案或資料夾，原內容會保留。中斷後可用同一個 Skill 和目標重試。

已由 Hub 安裝的 Skill 可以停用、重新啟用或解除安裝。停用會將 Skill 和附件移到平台 Skill 目錄旁，重新啟用時移回。解除安裝會保留一份可還原的備份，也可手動備份當前版本。備份可以還原到原目標，若已有同名檔案或資料夾，現有內容會保留。

## 架構圖

將本資料夾設為 Codex 工作區後，執行 `$arch-studio` 開啟圖表。優先度、檔案用途及直接依賴定義在 `architecture.json`。Checkfile 自動更新檔案狀態。圖上的檔案到齊代表已配置該模組的預定檔案，功能驗收以建置與測試結果為準。
