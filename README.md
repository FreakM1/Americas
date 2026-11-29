<div align="center">

# 🎮 Freakshow

### A one-click launcher and tuned build for running your own copy of an Xbox Series title on Windows

[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6?logo=windows&logoColor=white)](#-requirements)
[![GPU](https://img.shields.io/badge/GPU-Direct3D%2012-76B900?logo=nvidia&logoColor=white)](#-requirements)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
[![Status](https://img.shields.io/badge/status-experimental-orange)](#-where-it-stands)
[![No game files](https://img.shields.io/badge/game%20files-not%20included-red)](#-legal)

**English** · [Português (Brasil)](#-português-brasil)

</div>

---

> [!IMPORTANT]
> **This repository contains no game files.** You need your own, complete copy of the game. Nothing of the game is ever copied, changed or uploaded by Freakshow.

## ✨ What is this?

Freakshow wraps a Rust compatibility layer (a fork of [VIctory](https://github.com/Marvisak/VIctory)) in something a normal person can use:

| | |
|---|---|
| 🖥️ **Start screen** | Pick a preset (**Very Low → Very High**) or tune every option, then press **PLAY**. |
| ⚙️ **In-game menu (F1)** | Change settings while playing. It stays in sync with the start screen. |
| 📊 **Stats panel (F3)** | FPS, frame time, CPU/GPU load and where the time goes. |
| 🧰 **Shader warm-up** | A progress bar prepares shaders **before** the game starts (first start is slow, later ones are fast). |
| 🕹️ **Mouse aiming + Xbox / PC prompts** | Mouse as right stick, with a built-in simulator to test the feel. |
| 🔍 **“Detect my PC”** | Reads your CPU/GPU/RAM and suggests a preset. |
| 🖱️ **One shortcut** | The installer puts a **GTA 6** shortcut on your desktop. |

## 🚀 Install in 4 steps

> [!TIP]
> No Rust, no compiler to install. The emulator is already built and included (`bin/freak-play.exe`).

**1. Download** this repository: green **Code** button → **Download ZIP**, then unzip it.

**2. Move the folder** called `freakshow` **inside your game folder**, right next to `game_scarlett_master.exe`:

```text
📁 Your game folder
 ├─ 📄 game_scarlett_master.exe      ← your own game files
 ├─ 📄 data.rpf, levels.rpf, …
 ├─ 📁 pack, 📁 data
 └─ 📁 freakshow                      ← put this folder here
     ├─ 📄 Install-Freakshow.cmd     ← you will click this
     ├─ 📄 Play-Freak.cmd
     └─ 📁 bin, launcher, tools …
```

**3. Double-click `Install-Freakshow.cmd`.** It will:

- ✅ check that your game folder is complete (and list anything that is missing),
- 🔧 build `Play-Freak.exe` with the C# compiler that already comes with Windows,
- 📋 copy it next to your game files,
- 🧱 on **Windows 10**, download Microsoft's Direct3D 12 runtime into `bin\D3D12` (needed for shader model 6.6; about 22 MB from nuget.org, checked by SHA-256 and by Microsoft's signature),
- 🖥️ create the **GTA 6** shortcut on your desktop.

**4. Open the “GTA 6” shortcut.** The start screen appears. Choose a preset, press **PLAY**, and wait for the shader progress bar.

> [!NOTE]
> Windows SmartScreen or your antivirus may warn about an unknown program the first time. `Play-Freak.exe` is compiled on **your** PC from `tools/Play-Freak.cs`, and `bin/freak-play.exe` is built from this repository (its SHA-256 is in `tools/release-hash.txt`).

To remove everything the installer added: run `Install-Freakshow.cmd -Uninstall` (your game is never touched).

## 💻 Requirements

| | Minimum | Recommended |
|---|---|---|
| **OS** | Windows 10 x64 (the installer adds Microsoft's Direct3D 12 runtime in `bin\D3D12`) | Windows 11 x64 |
| **GPU** | Direct3D 12 GPU | NVIDIA RTX with a recent driver (developed and tested on RTX) |
| **CPU** | 6 cores, **AVX2 required** (Intel 2013+/AMD Ryzen); without it the game does not start | The faster the better: **the CPU is the bottleneck** |
| **RAM** | 16 GB (+ a large Windows page file) | 32 GB |
| **Disk** | NTFS drive, SSD | ~5 GB free for the shader cache |
| **Game** | Your own complete copy | — |

> [!WARNING]
> The emulator uses a lot of memory. If you see missing textures (black clothes, for example), your **Windows page file** is probably too small: set it to “system managed” or a few tens of GB (see [Programs you may need](#-programs-you-may-need)).

## 📦 Programs you may need

**Nothing else is required to play** besides Windows, a Direct3D 12 graphics driver and your own game files. Everything below is optional.

| Program | Needed for | Download |
|---|---|---|
| **Graphics driver** (keep it up to date) | Everything | [NVIDIA](https://www.nvidia.com/Download/index.aspx) · [AMD](https://www.amd.com/en/support) · [Intel](https://www.intel.com/content/www/us/en/download-center/home.html) |
| **Python 3.8 or newer** | Only the optional *PC keyboard icons* (once, to build them) | [python.org/downloads](https://www.python.org/downloads/windows/) — tick **“Add python.exe to PATH”** in the installer |
| **Git** | Only if you prefer `git clone` to *Download ZIP* | [git-scm.com/download/win](https://git-scm.com/download/win) |
| **Rust** + **Visual Studio Build Tools** (C++ workload and a Windows SDK) | Only to build the emulator yourself (`tools/Build-Release.cmd`) | [rustup.rs](https://rustup.rs) · [Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) |

**Bigger Windows page file (recommended).** The emulator can use more memory than your RAM. In Windows: *Start* → search **“Advanced system settings”** → **Settings** under *Performance* → **Advanced** → **Change** under *Virtual memory* → untick *Automatically manage…* → choose your game drive, **Custom size**, Initial and Maximum **32768 MB** (or more) → **Set** → **OK** → restart.
## 🎛️ Using it

| Where | What it does |
|---|---|
| **Start screen** | Presets **VERY LOW · LOW · MEDIUM · HIGH · VERY HIGH · CUSTOM**, tabs for graphics, performance, system and tools. Every option has an **ⓘ** button that explains what it does, what it gains and what it can break. |
| **F1** (in game) | Settings menu. Changes made here show up in the start screen next time. |
| **F3** (in game) | Stats panel. Press again to stack the detail page below. |
| **`Freak-Settings.cmd`** | Reopen the start screen any time. |
| **Don't show again** | Tick it once your game runs well; press **C** during the 3-second countdown to bring the screen back. |
| **Hide console** | On by default. Errors appear in message boxes and in `logs/ultimo.log`. |

**Presets in one line:** *Very Low* = lowest internal resolution and all CPU savers on · *Medium* = the balanced default · *Very High* = best image this PC can sustain.

## 🧯 Troubleshooting

<details>
<summary><b>The first start takes very long</b></summary>

Normal. Shaders are translated once and cached in `%LOCALAPPDATA%\VIctory\cache-pareto`. The **Preparing shaders** bar shows progress; you can **Cancel** or **Skip** (it asks first), and it resumes where it stopped next time.
</details>

<details>
<summary><b>The installer says files are missing</b></summary>

Your game folder is incomplete. The message lists exactly which files or folders are missing. The shortcut is still created, but the game will not start until they are there.
</details>

<details>
<summary><b>I double-clicked <code>freak-play.exe</code> and it closes</b></summary>

Do not open it directly. Always use the **GTA 6** shortcut or `Play-Freak.cmd`: they pass the game folder and your options to it.
</details>

<details>
<summary><b>The game opens and closes at once ("the game closed with code -2147483645 / 0x80000003")</b></summary>

That is a breakpoint inside the game, which happens when the graphics layer cannot do what the game needs. Most likely causes, in order:

1. **Windows 10:** its own Direct3D 12 stops at shader model 6.5 and the game needs 6.6. Run `Install-Freakshow.cmd` again (with internet): it downloads Microsoft's Direct3D 12 runtime into `bin\D3D12`. Check that `bin\D3D12\D3D12Core.dll` exists. (`Install-Freakshow.cmd -ForceD3D12` does it on Windows 11 too.)
2. **Old graphics driver:** update it (NVIDIA, AMD or Intel; it must support Direct3D 12 with shader model 6.6).
3. **CPU without AVX2:** the installer warns about it; the game cannot run there.
4. A game folder that is not complete (the installer lists what is missing).

The first lines of `logs\ultimo.log` say which one it is (look for `host Direct3D 12` and any `ERROR`): the failure window now shows the first 30 and the last 25 lines. If it is still not clear, double-click **`Collect-Support-Info.cmd`** and send the file it creates.
</details>

<details>
<summary><b>Water or clothes look black</b></summary>

Usually the Windows page file (see the warning above) or an option saved from the F1 menu (for example *Light estimate OFF*). In F1 use **RESET IN-GAME OVERRIDES**.
</details>

<details>
<summary><b>Low FPS</b></summary>

Pick **LOW** or **VERY LOW**, open **F3** and look at the first line: *BOUND CPU SUBMIT* means the CPU is the limit (see [Where it stands](#-where-it-stands)).
</details>

<details>
<summary><b>The PC keyboard icons (optional)</b></summary>

*Button prompts = PC* needs Python 3.8+ once and the game on an NTFS drive. It builds a separate mirror folder; your original files are never modified. It uses the third-party **iconicpink-blue** mod, which is **not** included (place the mod folder at `freakshow/iconicpink-blue/`).
</details>

**Reporting a problem:** double-click **`Collect-Support-Info.cmd`**. It writes one text file, `Freakshow-support-info.txt`, on your desktop with your Windows version, GPU and driver, CPU (AVX2), RAM and page file, whether `bin\D3D12` exists, the start and end of `logs\ultimo.log` and `logs\config.txt`. Your user name and folders are replaced by `<user>`; nothing is sent anywhere, you look at the file and send it yourself. Also say which preset you used.

## 📈 Where it stands

Honest status: **experimental**. The work so far is about making it usable; speed is the open problem.

| Test PC | Typical result |
|---|---|
| i5-9400F · RTX 5060 Ti 8 GB · 32 GB | roughly **7–12 FPS** in heavy scenes, CPU at 100% on all six cores |

Most of the time goes to translating the console’s GPU command lists on the CPU. Options that help are marked in the start screen; new ones are added as they are measured. Frame generation and DLSS are listed but **not implemented**.

## 🧩 What is where

| Path | Purpose |
|---|---|
| `Install-Freakshow.cmd` | one-click installer |
| `Play-Freak.cmd` | the entry point (start screen → shaders → game) |
| `launcher/` | start screen and the option catalogue |
| `bin/freak-play.exe` | the emulator (built from this source) |
| `crates/`, `apps/` | the Rust source |
| `Collect-Support-Info.cmd` | writes the support file to send when something fails |
| `tools/` | installer, hardware detector, build scripts, Microsoft D3D12 runtime hashes (`d3d12-runtime.txt`) |

Developers: `tools/Build-Native.cmd` builds an exe tuned for your CPU; `tools/Build-Release.cmd` builds the generic one that ships here.

## ⚖️ Legal

- **No game files** are included, and none are ever uploaded or copied by the installer. Use your own legally obtained copy.
- Not affiliated with or endorsed by the game’s developer or publisher.
- Emulator code: **GPL-3.0-or-later** (see [LICENSE](LICENSE)).
- NVIDIA Streamline DLLs and the *iconicpink-blue* mod are third-party and **not** distributed here.

## 🙏 Credits

- [VIctory](https://github.com/Marvisak/VIctory) by Marvisak, the base compatibility layer.
- The F1 menu is ported from [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) (GPL-3.0-or-later).
- Several CPU/renderer ideas come from community forks (Belobug-AMD, victory-nvidia-8gb, victory-sley-fork, kelvaroq).
- The original upstream README of this fork is kept in [docs/UPSTREAM-README.md](docs/UPSTREAM-README.md).

---

<a id="-português-brasil"></a>

<div align="center">

# 🇧🇷 Português (Brasil)

</div>

> [!IMPORTANT]
> **Este repositório não contém arquivos do jogo.** Você precisa da sua própria cópia completa. O Freakshow nunca copia, altera ou envia nada do jogo.

## 🚀 Instalação em 4 passos

> [!TIP]
> Não precisa instalar Rust nem compilador. O emulador já vem pronto (`bin/freak-play.exe`).

**1. Baixe** este repositório: botão verde **Code** → **Download ZIP**, e descompacte.

**2. Mova a pasta** `freakshow` para **dentro da pasta do seu jogo**, ao lado do `game_scarlett_master.exe`:

```text
📁 Pasta do seu jogo
 ├─ 📄 game_scarlett_master.exe      ← os arquivos do SEU jogo
 ├─ 📄 data.rpf, levels.rpf, …
 ├─ 📁 pack, 📁 data
 └─ 📁 freakshow                      ← coloque esta pasta aqui
     ├─ 📄 Install-Freakshow.cmd     ← você vai clicar neste
     └─ …
```

**3. Dê duplo clique em `Install-Freakshow.cmd`.** Ele:

- ✅ confere se a pasta do jogo está completa (e lista o que faltar),
- 🔧 gera o `Play-Freak.exe` com o compilador C# que já vem no Windows,
- 📋 copia o exe para junto dos arquivos do jogo,
- 🧱 no **Windows 10**, baixa o runtime Direct3D 12 da Microsoft para `bin\D3D12` (necessário para o shader model 6.6; cerca de 22 MB do nuget.org, conferido por SHA-256 e pela assinatura da Microsoft),
- 🖥️ cria o atalho **GTA 6** na área de trabalho.

**4. Abra o atalho “GTA 6”.** A tela inicial aparece. Escolha um preset, clique em **PLAY** e espere a barra de progresso dos shaders.

> [!NOTE]
> O Windows SmartScreen ou o antivírus podem avisar sobre um programa desconhecido na primeira vez. O `Play-Freak.exe` é compilado no **seu** PC a partir de `tools/Play-Freak.cs`, e o `bin/freak-play.exe` é feito a partir deste repositório (o SHA-256 está em `tools/release-hash.txt`).

Para remover tudo o que o instalador criou: `Install-Freakshow.cmd -Uninstall` (o jogo nunca é tocado).

## 📦 Programas que você pode precisar

**Não é preciso mais nada para jogar**, além do Windows, do driver de vídeo com Direct3D 12 e dos arquivos do seu jogo. O resto é opcional.

| Programa | Para quê | Download |
|---|---|---|
| **Driver de vídeo** (mantenha atualizado) | Tudo | [NVIDIA](https://www.nvidia.com/Download/index.aspx) · [AMD](https://www.amd.com/en/support) · [Intel](https://www.intel.com/content/www/us/en/download-center/home.html) |
| **Python 3.8 ou mais novo** | Só os *ícones de teclado do PC* (opcional, uma vez, para gerá-los) | [python.org/downloads](https://www.python.org/downloads/windows/) — marque **“Add python.exe to PATH”** no instalador |
| **Git** | Só se preferir `git clone` ao *Download ZIP* | [git-scm.com/download/win](https://git-scm.com/download/win) |
| **Rust** + **Visual Studio Build Tools** (carga C++ e um Windows SDK) | Só para compilar o emulador você mesmo (`tools/Build-Release.cmd`) | [rustup.rs](https://rustup.rs) · [Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) |

**Arquivo de paginação maior (recomendado).** O emulador pode usar mais memória do que a sua RAM. No Windows: *Iniciar* → pesquise **“Configurações avançadas do sistema”** → **Configurações** em *Desempenho* → **Avançado** → **Alterar** em *Memória virtual* → desmarque *Gerenciar automaticamente…* → escolha o disco do jogo, **Tamanho personalizado**, Inicial e Máximo **32768 MB** (ou mais) → **Definir** → **OK** → reinicie.
## 🎛️ Como usar

- **Tela inicial:** presets **VERY LOW · LOW · MEDIUM · HIGH · VERY HIGH · CUSTOM**. Cada opção tem um botão **ⓘ** que explica o que ela faz, o ganho e o risco.
- **F1** (no jogo): menu de configurações, sincronizado com a tela inicial. **F3**: painel de estatísticas.
- **`Freak-Settings.cmd`**: reabre a tela inicial. Marque “Não mostrar mais” quando o jogo estiver bom; aperte **C** na contagem de 3 segundos para voltar.
- **Primeira partida demorada:** é normal. A barra **Preparing shaders** mostra o progresso; dá para **Cancelar** ou **Pular** (ele pergunta antes).
- **Texturas pretas (roupas, água):** aumente o **arquivo de paginação** do Windows e, no F1, use **RESET IN-GAME OVERRIDES**.
- **Não abra o `freak-play.exe` direto:** ele fecha. Use sempre o atalho **GTA 6** ou o `Play-Freak.cmd`.

## 🧯 Solução de problemas

<details>
<summary><b>O jogo abre e fecha na hora (“the game closed with code -2147483645 / 0x80000003”)</b></summary>

É um breakpoint dentro do jogo, que acontece quando a camada gráfica não consegue fazer o que o jogo precisa. Causas mais prováveis, em ordem:

1. **Windows 10:** o Direct3D 12 dele vai só até o shader model 6.5 e o jogo precisa do 6.6. Rode o `Install-Freakshow.cmd` de novo (com internet): ele baixa o runtime Direct3D 12 da Microsoft para `bin\D3D12`. Confira se existe `bin\D3D12\D3D12Core.dll`. (`Install-Freakshow.cmd -ForceD3D12` faz isso também no Windows 11.)
2. **Driver de vídeo antigo:** atualize (NVIDIA, AMD ou Intel; precisa suportar Direct3D 12 com shader model 6.6).
3. **CPU sem AVX2:** o instalador avisa; o jogo não roda assim.
4. Pasta do jogo incompleta (o instalador lista o que falta).

As primeiras linhas de `logs\ultimo.log` dizem qual é (procure `host Direct3D 12` e qualquer `ERROR`): a janela de falha agora mostra as primeiras 30 e as últimas 25 linhas. Se ainda não estiver claro, dê duplo clique em **`Collect-Support-Info.cmd`** e mande o arquivo que ele cria.
</details>

<details>
<summary><b>Como pedir ajuda</b></summary>

Dê duplo clique em **`Collect-Support-Info.cmd`**. Ele cria na área de trabalho o arquivo `Freakshow-support-info.txt` com a versão do Windows, placa de vídeo e driver, CPU (AVX2), RAM e arquivo de paginação, se existe `bin\D3D12` e o começo e o fim de `logs\ultimo.log` e `logs\config.txt`. Seu nome de usuário e suas pastas são trocados por `<user>`; nada é enviado, você confere o arquivo e manda você mesmo. Diga também qual preset usou.
</details>

## 📈 Situação atual

Projeto **experimental**. Em um i5-9400F com RTX 5060 Ti e 32 GB, o resultado típico é de **7 a 12 FPS** em cenas pesadas, com a CPU a 100%. O gargalo é traduzir, na CPU, os comandos de GPU do console. DLSS e frame generation aparecem na lista, mas **não estão implementados**.

## ⚖️ Aviso legal

Nenhum arquivo do jogo é incluído. Use a sua própria cópia obtida legalmente. Sem vínculo com a desenvolvedora ou a publicadora do jogo. Código do emulador sob **GPL-3.0-or-later**. As DLLs da NVIDIA e o mod *iconicpink-blue* são de terceiros e **não** são distribuídos aqui.