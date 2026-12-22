<a id="readme-top"></a>

[![Stars][stars-shield]][stars-url]
[![Forks][forks-shield]][forks-url]
[![Issues][issues-shield]][issues-url]
[![License][license-shield]][license-url]

<br />
<div align="center">
  <h3 align="center">Jimmy Bot 開源版</h3>

  <p align="center">
    適用於廢土伺服器的免費 Bot
    <br />
    <a href="https://github.com/jimmy20180130/jimmybot-public/issues/new?labels=bug">回報問題</a>
    &middot;
    <a href="https://github.com/jimmy20180130/jimmybot-public/issues/new?labels=enhancement">許願新功能</a>
  </p>
</div>

<details>
  <summary>目錄</summary>
  <ol>
    <li>
      <a href="#關於">關於</a>
      <ul>
        <li><a href="#使用的工具">使用的工具</a></li>
      </ul>
    </li>
    <li>
      <a href="#開始使用">開始使用</a>
      <ul>
        <li><a href="#需要準備">需要準備</a></li>
        <li><a href="#安裝">安裝</a></li>
      </ul>
    </li>
    <li><a href="#使用方式">使用方式</a></li>
    <li><a href="#從原始碼執行">從原始碼執行</a></li>
    <li><a href="#參與貢獻">參與貢獻</a></li>
    <li><a href="#授權">授權</a></li>
    <li><a href="#聯絡">聯絡</a></li>
    <li><a href="#致謝">致謝</a></li>
  </ol>
</details>

## 關於

![對賭機台][product-screenshot]

這個 repo 有兩隻機器人，都可以免費使用:

| 機器人 | 做什麼 | 說明 |
|---|---|---|
| [對賭機器人](bots/bet) | 玩家 `/pay` 下注，自動開獎，自動派彩; Discord 上查紀錄，改設定，發身份組福利 | [bots/bet/README.md](bots/bet/README.md) |
| [掛機機器人](bots/afk) | 多隻帳號一起掛機，自動吃東西，自動重生，只接受白名單的 TPA | [bots/afk/README.md](bots/afk/README.md) |

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

### 使用的工具

* [![Bun][Bun-shield]][Bun-url]
* [![Rust][Rust-shield]][Rust-url]
* [Mineflayer](https://github.com/PrismarineJS/mineflayer)
* [discord.js](https://discord.js.org/)

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 開始使用

### 需要準備

* 一台一直開著的 Windows 電腦
* 一個 Minecraft 正版帳號給機器人用，建議用小號
* 對賭機器人: 一個你有管理權限的 Discord 伺服器

### 安裝

1. 到 [Releases](https://github.com/jimmy20180130/jimmybot-public/releases) 找到要用的機器人的最新版本: `bet-v` 開頭是對賭機器人，`afk-v` 開頭是掛機機器人
2. 下載 `mcf-bet-bot.exe` 或 `mcf-afk.exe`，放進一個新資料夾

想確認檔案是這個 repo 建置的，可以用 [GitHub CLI](https://cli.github.com) 檢查:

```sh
gh attestation verify mcf-bet-bot.exe --repo jimmy20180130/jimmybot-public
```

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 使用方式

雙擊執行檔。第一次啟動會跑設定選單，照著填完就會在同一個資料夾產生 `config.toml`。有新版本時，啟動時會問要不要更新。

每個設定和指令的說明: [對賭機器人](bots/bet/README.md)，[掛機機器人](bots/afk/README.md)。

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 從原始碼執行

對賭機器人需要 [Bun](https://bun.sh)，掛機機器人需要 [Rust](https://rustup.rs) (安裝時請一併勾選 Visual Studio C++ Build Tools)。

```sh
git clone https://github.com/jimmy20180130/jimmybot-public.git
cd jimmybot-public
bun install
bun start
```

建置執行檔:

```powershell
bun bots/bet/build.js
powershell -ExecutionPolicy Bypass -File bots/afk/build.ps1
```

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 參與貢獻

有問題或想要新功能，請開 [Issue](https://github.com/jimmy20180130/jimmybot-public/issues)。

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 授權

以 GPL-3.0 授權釋出，見 [LICENSE](LICENSE)。

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 聯絡

jimmy20180130: [GitHub Issues](https://github.com/jimmy20180130/jimmybot-public/issues)

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 致謝

* [Mineflayer](https://github.com/PrismarineJS/mineflayer)
* [discord.js](https://discord.js.org/)
* [Best-README-Template](https://github.com/othneildrew/Best-README-Template)

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

[stars-shield]: https://img.shields.io/github/stars/jimmy20180130/jimmybot-public.svg?style=for-the-badge
[stars-url]: https://github.com/jimmy20180130/jimmybot-public/stargazers
[forks-shield]: https://img.shields.io/github/forks/jimmy20180130/jimmybot-public.svg?style=for-the-badge
[forks-url]: https://github.com/jimmy20180130/jimmybot-public/network/members
[issues-shield]: https://img.shields.io/github/issues/jimmy20180130/jimmybot-public.svg?style=for-the-badge
[issues-url]: https://github.com/jimmy20180130/jimmybot-public/issues
[license-shield]: https://img.shields.io/github/license/jimmy20180130/jimmybot-public.svg?style=for-the-badge
[license-url]: https://github.com/jimmy20180130/jimmybot-public/blob/main/LICENSE
[product-screenshot]: bots/bet/docs/machine.png
[Bun-shield]: https://img.shields.io/badge/Bun-000000?style=for-the-badge&logo=bun&logoColor=white
[Bun-url]: https://bun.sh/
[Rust-shield]: https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white
[Rust-url]: https://www.rust-lang.org/
