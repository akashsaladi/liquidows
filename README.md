<div align="center">

<a href="https://github.com/akashsaladi/liquidows/releases/latest/download/liquidows.exe"><img src="https://img.shields.io/badge/Download_for_Windows_11-liquidows.exe-0A9E8F?style=for-the-badge" height="44" alt="Download Liquidows for Windows 11"></a>

[What is new](https://github.com/akashsaladi/liquidows/releases/latest)

<img src="docs/images/logo.png" width="112" alt="Liquidows logo: a glass drop cut into four by a wave and a line">

# Liquidows

**A Liquid Glass shell for Windows 11: bar, Start, search, panels and a Control Center in one Rust program**

[![Rust](https://img.shields.io/badge/Rust-1.90%2B-B7410E?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Windows](https://img.shields.io/badge/Windows-11%20x64-0078D4)](https://www.microsoft.com/windows)
[![License](https://img.shields.io/badge/License-GPL--3.0-green)](LICENSE)

[Overview](#overview) •
[Results](#key-results) •
[How it works](#how-it-works) •
[Quick start](#quick-start) •
[Usage](#usage) •
[Project structure](#project-structure)

<img src="docs/images/control-center.png" width="30%" alt="Control Center made of clear glass tiles">&nbsp;&nbsp;
<img src="docs/images/home-black.png" width="29%" alt="Home panel in the Black theme">&nbsp;&nbsp;
<img src="docs/images/start-black.png" width="33%" alt="Start in the Black theme">

<br><br>
<img src="docs/images/setup.png" width="92%" alt="The Setup: dock at the bottom, pill in the middle at the top, the rest in the corners">

</div>

---

## Table of contents

- [Overview](#overview)
- [Key results](#key-results)
- [How it works](#how-it-works)
- [Quick start](#quick-start)
- [Usage](#usage)
- [Project structure](#project-structure)
- [Output files](#output-files)
- [Documentation](#documentation)
- [Troubleshooting](#troubleshooting)
- [Maintainer](#maintainer)
- [License](#license)

---

## Overview

Liquidows takes the place of the Windows taskbar, Start menu, Alt+Tab and quick settings. It is one native program with
no browser engine and no account, and the taskbar comes back when you quit it.

- **Control Center:** glass tiles in the right corner next to the bar for Wi-Fi, Bluetooth, music, focus, background programs, brightness, volume, microphone, screenshots, power and more. It pours out of the block you click and flows back into it.
- **Bar and pill:** apps, weather, memory, processor and network as glass islands. The pill in the middle shows music, timers, notifications and calls, and opens into the home panel. While it does, Windows shows no banners of its own.
- **Start, search and clipboard:** apps, files, settings and sums, and a searchable list of what you copied, pictures included.
- **Any side:** the bar can be at the bottom, top, left or right, or taken apart as a *Setup*: a dock below, the pill in the middle above, the rest in the corners.
- **Themes:** Glass, Black (semi or full glass), Dark, Light, or the same as Windows, in 16 languages.

> **State:** early. So far it has been tried on one laptop only. `liquidows --try` starts it next to the normal taskbar and changes nothing.

---

## Key results

Measured on a Ryzen 5 3550H laptop, one 1920×1080 screen at 125 %, Windows 11 build 26300, December 2026:

| | |
|---|---:|
| Private memory at rest, Glass and Black themes | 70–85 MB |
| Private memory at rest, other themes | about 48 MB |
| Processor at rest, Glass and Black themes | under 1 % of one core |
| Watcher process that brings the taskbar back | 2 MB |
| Control Center, from the click to the first picture | 0.05–0.09 s |
| While it moves | 60 pictures a second on a 60 Hz screen |
| Program file | 4.6 MB, nothing beside it |

Memory goes up to about 115 MB while panels are open and comes down again when they close. About 15 MB of it keep the Control Center ready, so that it opens at once.

---

## How it works

```mermaid
flowchart LR
    A["Windows events<br/>keys, windows, sound, network"] --> B["platform"]
    B --> C["core<br/>decides, no Windows code"]
    C --> D["shell<br/>state and views"]
    D --> E["compose<br/>glass panels"]
    D --> F["control<br/>Control Center"]
```

1. **Sleep until something happens.** The program waits for messages, and slow work runs on other threads.
2. **Decide.** `core` holds the settings, search and parsers. It has no Windows code, so it is covered by unit tests.
3. **Draw.** Panels are painted once and then moved by the Windows compositor.
4. **Bend the light.** The Control Center has its own window and one shader that refracts the screen behind each tile and lets the tiles melt together.

---

## Quick start

### Download

1. Get `liquidows.exe` from the [latest release](https://github.com/akashsaladi/liquidows/releases/latest). It needs Windows 11, x64, and nothing else.
2. Try it beside your taskbar with `.\liquidows.exe --try`, or start it without `--try` to replace the taskbar.
3. `.\liquidows.exe --install` copies it to your programs, with a shortcut.

The file is not signed, so Windows may warn before the first start. Its SHA-256 sum is in `SHA256SUMS.txt` beside it.

To build it yourself instead:

### Prerequisites

- Windows 11, x64. It does not run on macOS or Linux.
- [Rust](https://rustup.rs) 1.90 or newer
- Visual Studio C++ build tools

### 1. Clone the repository

```powershell
git clone https://github.com/akashsaladi/liquidows.git
cd liquidows
```

### 2. Build

```powershell
cargo build --release
```

### 3. Try it beside your taskbar

```powershell
target\release\liquidows.exe --try
```

Nothing is hidden and no keys are taken. Start it without `--try` when you want it to replace the taskbar.

---

## Usage

| Command | What it does |
|---|---|
| `liquidows` | Starts it, or opens the settings of the running copy |
| `liquidows --try` | Starts beside the Windows taskbar |
| `liquidows --control` | Opens or closes the Control Center |
| `liquidows --quit` | Ends it and brings the taskbar back |
| `liquidows --restore` | Brings the taskbar back if anything went wrong |
| `liquidows --install` | Copies it to your programs, with a shortcut |
| `liquidows --uninstall` | Removes that copy |

| Keys | |
|---|---|
| <kbd>Win</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>A</kbd> | Control Center |
| <kbd>Win</kbd>+<kbd>N</kbd> | Notifications |
| <kbd>Win</kbd>+<kbd>V</kbd> | What you copied |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | Windows |

**Changing the look:** *Settings → Appearance*, or in `%LOCALAPPDATA%\Liquidows\config.toml`:

```toml
[look]
theme = "glass"   # glass, black, dark, light or auto
black = "semi"    # in the black theme: semi (bar and Control Center) or full glass
tint = 0.34       # dark and light theme: lower is clearer

[bar]
edge = "setup"    # bottom, top, left, right or setup
edge_light = true # the light where the pointer brings the bar back
```

---

## Project structure

```
liquidows/
├── crates/
│   ├── control/    ← Control Center: window, drops, shader
│   ├── compose/    ← glass, text and springs on the Windows compositor
│   ├── motion/     ← springs that can be interrupted
│   ├── shapes/     ← colours, palettes, rectangles
│   ├── core/       ← settings, search, parsers and languages, with tests
│   ├── platform/   ← windows, sound, media, network, taskbar
│   └── shell/      ← the program itself
├── docs/           ← user guide and design notes
├── CHANGELOG.md
├── LICENSE
└── NOTICE
```

---

## Output files

Everything is kept in `%LOCALAPPDATA%\Liquidows`:

| File | What it contains |
|---|---|
| `config.toml` | Settings |
| `todos.json`, `events.json`, `stash.json` | To-dos, events and what you copied |
| `apps.json`, `icons.bin` | Your apps and their icons, so that Start does not have to ask Windows each time |
| `crash.txt` | The last crash, if there was one. It is not sent anywhere |

---

## Documentation

| Document | Who it is for |
|---|---|
| [`docs/GUIDE.md`](docs/GUIDE.md) | Users: every feature, all keys, privacy, known limits |
| [`docs/DESIGN.md`](docs/DESIGN.md) | Developers: how the parts work and why |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Anyone who wants to change or translate it |

---

## Troubleshooting

| Problem | Fix |
|---|---|
| The Windows taskbar is missing | Run `liquidows --restore` |
| The Control Center, or everything in the Glass and Black themes, is missing from a screenshot | That is on purpose: the glass has to see the screen without itself. The other themes keep the bar and panels in the picture |
| Windows warns about the file | The program is not signed yet |
| It ended by itself | Open an issue and add `crash.txt` |

---

## Maintainer

| Name | GitHub |
|---|---|
| **Harsha Siva Akash Saladi** | [@akashsaladi](https://github.com/akashsaladi) |

---

## License

Distributed under the [GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` are also available under MIT or
Apache-2.0. Copyright notices are in [NOTICE](NOTICE). Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Liquidows is an independent project, not affiliated with or endorsed by Microsoft or Apple.
