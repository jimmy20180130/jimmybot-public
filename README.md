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
* 對賭機器人: [Bun](https://bun.sh) 和一個你有管理權限的 Discord 伺服器
  ```powershell
  powershell -c "irm bun.sh/install.ps1 | iex"
  ```
* 掛機機器人: [Rust](https://rustup.rs) nightly (安裝 Rust 時請一併勾選 Visual Studio C++ Build Tools)
  ```powershell
  rustup toolchain install nightly --component rust-src
  ```

### 安裝

1. 下載原始碼
   ```sh
   git clone https://github.com/jimmy20180130/jimmybot-public.git
   cd jimmybot-public
   ```
2. 對賭機器人: 安裝套件
   ```sh
   bun install
   ```
3. 掛機機器人: 建置執行檔
   ```powershell
   powershell -ExecutionPolicy Bypass -File bots/afk/build.ps1
   ```

<p align="right">(<a href="#readme-top">回到頂端</a>)</p>

## 使用方式

對賭機器人: 第一次啟動會跑設定選單，照著填完就會產生 `bots/bet/config.toml` (資料庫在 `bots/bet/data/`)。Discord 機器人，機台和每個設定的意思都在 [bots/bet/README.md](bots/bet/README.md)。

```sh
bun start
```

掛機機器人: 把做好的 `bots/afk/target/x86_64-pc-windows-msvc/release/mcf-afk.exe` 複製到一個新資料夾，雙擊啟動。第一次啟動一樣會跑設定選單，每個步驟和視窗裡的指令都在 [bots/afk/README.md](bots/afk/README.md)。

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
