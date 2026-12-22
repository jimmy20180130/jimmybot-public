# 廢土掛機機器人

讓你的 Minecraft 帳號一直掛在廢土 (mcFallout) 伺服器上。它會自己吃東西，死掉自己重生，斷線自己重連，白名單裡的人傳 TPA 會自動接受。一次可以掛好幾個帳號。

## 目錄

1. [準備](#1-準備)
2. [第一次啟動](#2-第一次啟動)
3. [它會自動做的事](#3-它會自動做的事)
4. [視窗裡的指令](#4-視窗裡的指令)
5. [設定檔 (config.toml)](#5-設定檔-configtoml)
6. [常見問題](#6-常見問題)
7. [技術細節](#7-技術細節)

## 1. 準備

| 項目 | 說明 |
|---|---|
| 一台 Windows 10 / 11 電腦 | 要一直開著，關掉就不會掛機 |
| Minecraft 正版帳號 | 要掛機的帳號，可以好幾個 |

要先自己建置執行檔。裝好 [Rust](https://rustup.rs) (安裝時請一併勾選 Visual Studio C++ Build Tools) 後，在 `bots/afk` 資料夾執行:

```powershell
rustup toolchain install nightly --component rust-src
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

做好的執行檔在 `target\x86_64-pc-windows-msvc\release\mcf-afk.exe`，可以複製到任何資料夾使用。

## 2. 第一次啟動

1. 雙擊 `mcf-afk.exe`。第一次沒有設定檔，會直接進**設定選單**。
2. 在主選單輸入 `5` 進 "Minecraft 機器人"，再輸入 `a` 新增一隻 (會直接進入編輯畫面，預設伺服器 `mcfallout.net`，版本 `26.3`):
   - 輸入 `1` 填**帳號代號**: 自己取一個名字，用來記住這個帳號的登入，例如 `afk1` (必填)
   - 想改伺服器可輸入 `2`，想改 Minecraft 版本可輸入 `3` (支援 1.20 ~ 26.3)
   - 設定好後輸入兩次 `0` 回到主選單
3. 在主選單輸入 `1` 填**白名單**: 誰傳 TPA 給機器人會自動接受 (通常填你自己的遊戲 ID)。
4. 輸入 `0` 儲存並啟動，設定會存成同一個資料夾裡的 `config.toml`。
5. 第一次登入時，視窗會出現一個網址 (https://www.microsoft.com/link) 和一組代碼。用瀏覽器打開網址，輸入代碼，登入**要掛機的那個帳號**。每個帳號只要登入一次，之後會記住。

之後每次啟動，前 5 秒按任意鍵可以再進設定選單，不按就直接開始掛機。要關掉時輸入 `quit` 再按 Enter。

## 3. 它會自動做的事

| 功能 | 做什麼 | 設定名稱 |
|---|---|---|
| 自動吃東西 | 飽食度降到 16 以下，吃背包，快捷欄或副手裡的食物 | `auto_eat`，`auto_eat_threshold` |
| 自動重生 | 死掉馬上重生 | `auto_respawn` |
| 自動重連 | 斷線或被踢，5 到 60 秒後重連，一直連不上就越等越久 | `auto_reconnect` |
| 處理 TPA | 白名單的人自動接受 (`/tok`)，其他人自動拒絕 (`/tno`) | `tpa_auto_handle` |
| 被傳走自動回來 | 被 Logger 傳到別的分流時，自動回原本的分流和家 | `summon_auto_return`，`server`，`warp` |
| 定時說話 | 每隔一段時間說一句話或打一個指令 | `[[advertisement]]` |
| 隱藏洗版訊息 | 不顯示閒聊，公共頻道和系統提示 | `filter_noise` |

常用功能可在設定選單開關，進階項目 (自動重生，自動重連，飽食度門檻，定時說話，單隻機器人的分流與地標) 可在 `config.toml` 修改。

## 4. 視窗裡的指令

機器人照設定的順序編號，第一隻是 `1`。

| 輸入 | 做什麼 |
|---|---|
| `list` | 看所有機器人的狀態，位置，血量和飽食度 |
| `1: 你好` | 讓 1 號機器人說 "你好"，也可以打指令，例如 `1: /homes afk` |
| `1: status` | 看 1 號機器人的詳細狀態和錢 (綠寶石，村民錠) |
| `1: reconnect` | 讓 1 號機器人馬上重連 |
| `1: autoeat on` / `off` | 開關自動吃東西 |
| `1: physics on` / `off` | 開關物理 (關掉後機器人站著不動，不會被推走) |
| `1: noise on` / `off` | 開關隱藏洗版訊息 |
| `quit` | 讓所有機器人離線，關閉程式 |

## 5. 設定檔 (config.toml)

設定選單就能改完常用的設定。想手動改的話，每個欄位的說明都在 [config.example.toml](config.example.toml)。

```toml
[minecraft]
whitelist = ["你的遊戲ID"]   # 所有機器人共用的白名單

[[bots]]                      # 每多掛一個帳號，就多一段 [[bots]]
username = "afk1"             # 帳號代號，自己取
host = "mcfallout.net"
version = "1.21.4"
warp = "/homes afk"           # 被傳走時用來回家的指令

[[bots.advertisement]]
text = "/homes afk"
interval = 605000             # 單位是毫秒，605000 約 10 分鐘
```

## 6. 常見問題

**Q: 想多掛一個帳號?**
在設定選單的 "Minecraft 機器人" 按 `a` 新增，或在 `config.toml` 多加一段 `[[bots]]`。

**Q: 版本要填什麼?**
填你平常進廢土用的版本就好，1.20 ~ 26.3 都可以。

**Q: 物理要開嗎?**
開著時，機器人會像真的玩家一樣受重力，會被水推。只想站著掛機可以關掉，關掉後它會一直站在原地。

**Q: 不想真的連線，只想檢查設定檔有沒有寫錯?**

```powershell
mcf-afk.exe config.toml --check-config
```

## 7. 技術細節

- 純 Rust 寫成，不用 Java，不用額外安裝任何東西，只用 Windows 內建的功能
- 整個程式只有一個約 194 KB 的執行檔
- 支援 Minecraft 1.20 ~ 26.3 共 15 個協定版本，物理照原版客戶端實作
