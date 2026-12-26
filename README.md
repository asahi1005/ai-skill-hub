# AI Skill Hub

在自己的電腦偵測、匯入、分類及移除 Skill。Windows 版支援查找 Codex、Claude Code 和 Gemini CLI 的本機 Skill。

## 開始使用

從 [GitHub Releases](https://github.com/asahi1005/ai-skill-hub/releases) 下載 Windows x64 免安裝 ZIP。解壓縮後執行 `ai-skill-hub.exe`，程式會載入已儲存在這台電腦上的使用庫。

1. 展開左側「管理工具」，選擇「偵測常用位置」，確認列出的資料夾再按「允許掃描」。也可直接輸入 Skill 資料夾或 `SKILL.md` 路徑。常用位置的結果可在「上次偵測紀錄」重開。
2. 選取 Skill，按「加入使用庫」。本機及公開 GitHub 匯入都會儲存完整套件。GitHub 匯入位於「其他來源」，確認預覽後再匯入。
3. 在使用庫選取 Skill，在「功能分類」輸入自訂標籤，例如 `文件整理、程式開發`，再按「儲存分類」。列表會顯示標籤，也可用標籤搜尋和篩選。
4. 要整理使用庫，按「從使用庫移除」，日後可從「封存清單」恢復。若要移除平台上的檔案，展開「平台檔案移除與還原」，選平台和範圍，查找檔案後確認移除。程式會保留可還原的備份。

桌面版把使用庫、套件附件、標籤和偵測紀錄保存到本機應用程式資料目錄的 `catalog/skills.sqlite3`。選用公開 GitHub 匯入時，附件與儲存的來源提交會逐檔核對。

## 網頁版

執行 `pnpm start`，然後開啟 `http://127.0.0.1:4174/`。網頁版可唯讀掃描授權路徑、預覽本機和 GitHub 的 `SKILL.md`，並用目前的瀏覽器設定檔儲存匯入紀錄。執行 `pnpm build:offline` 後，也能直接用瀏覽器開啟 `dist-offline/index.html` 手動選取目錄或檔案。

在 Codex 安裝 [skill-hub](skills/skill-hub/SKILL.md) 後，可於本專案工作區呼叫 `$skill-hub`。

## 開發與驗證

需要 Node.js 22.12 以上和 pnpm。建置 Windows 桌面版另需 Rust、Microsoft C++ Build Tools 及 WebView2。[Tauri 開發環境](https://v2.tauri.app/start/prerequisites/)

```powershell
pnpm install
pnpm test
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
pnpm tauri build --debug --no-bundle --ci -- --locked
pnpm test:desktop
```

桌面測試會使用隔離的暫存資料夾，驗證掃描授權、匯入、分類、重開、移除和還原。設定 `SKILL_HUB_TEST_GITHUB_URL` 為公開 Skill 連結可驗證 GitHub 匯入。
