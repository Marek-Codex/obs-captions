<div align="center">

# OBS Captions

<img src="https://count.getloli.com/@marek-codex.obs-captions?theme=booru-lewd" alt="README image loads — anime counter" width="480" />

<br />

[![Latest Release](https://img.shields.io/github/v/release/Marek-Codex/obs-captions?style=flat-square&color=3CA0FF&label=Release)](https://github.com/Marek-Codex/obs-captions/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Marek-Codex/obs-captions/total?style=flat-square&color=A03CFF&label=Downloads)](https://github.com/Marek-Codex/obs-captions/releases)
[![Stars](https://img.shields.io/github/stars/Marek-Codex/obs-captions?style=flat-square&color=F0B35A&label=Stars)](https://github.com/Marek-Codex/obs-captions/stargazers)
![OBS Studio 33+](https://img.shields.io/badge/OBS%20Studio-33%2B-3CA0FF?style=flat-square&logo=obsstudio&logoColor=white)
![Rust + C++17](https://img.shields.io/badge/Rust%20%2B%20C%2B%2B17-Core-A03CFF?style=flat-square&logo=rust&logoColor=white)
![Vulkan + CPU](https://img.shields.io/badge/Inference-Vulkan%20%2B%20CPU-4ED6A7?style=flat-square)
![Windows x64](https://img.shields.io/badge/Windows-x64-07111C?style=flat-square&logo=windows&logoColor=white)
[![License: MIT](https://img.shields.io/badge/license-MIT-4ED6A7?style=flat-square)](LICENSE)
[![Twitch](https://img.shields.io/badge/Twitch-marekcodex-A03CFF?style=flat-square&logo=twitch&logoColor=white)](https://twitch.tv/marekcodex)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20Plexus%20Forge-3CA0FF?style=flat-square&logo=kofi&logoColor=white)](https://ko-fi.com/marekcodex)

</div>

Local, private, low-latency live closed captions for **OBS Studio 33+** — built in Rust + C++17 with **Parakeet TDT v3** & **Whisper** inference (auto Vulkan GPU with safe CPU fallback) by **Plexus Forge** (**MarekCodex**).

> No cloud API keys, no browser tabs, no `onnxruntime.dll` / `libcurl.dll` / `Qt6Svg.dll` DLL soup. It comes in two flavors built on the exact same engine: **Suite** if you want every lever, or **Mini** if you just want captions working in 30 seconds.

---

## Suite vs. Mini — Pick Your Edition

Both editions share the exact same DSP, Earshot neural VAD, Parakeet/Whisper engine, and downloaded models (`%APPDATA%\obs-captions\models`). Only pick **one** at a time for your live mic.

| Feature | **OBS Captions Suite** | **OBS Captions Mini** |
| :--- | :--- | :--- |
| **UI** | 6-page sidebar settings dialog | Single compact window (no tabs/sidebar) |
| **Audio sources** | Primary + dedicated Mute source + up to 3 labeled Aux sources | Microphone + optional 2nd labeled source |
| **Mute / scene safety** | 3 modes (unmuted+active, separate mute source, unmuted only) | Automatic unmuted + active in scene |
| **Backend & speed** | Auto / Vulkan GPU / CPU, Fast / Balanced / Accurate, live partials toggle | Auto Vulkan → CPU, Balanced + live partials |
| **Stream & recording CC** | Embedded CEA-608 (stream + optional `.mkv`/`.mp4` recording, delay-synced) | Embedded CEA-608 (Twitch / RTMP, delay-synced) |
| **On-screen & dock** | `Caption Overlay` source (OpenDyslexic included), legacy Text source, Preview Dock | `Caption Overlay (Mini)` source, Preview Dock |
| **Extra outputs** | YouTube Live HTTP ingest, `.srt`/`.txt` transcripts, live `.txt` (overwrite/append) | — |
| **Text & filters** | Word replacements, fuzzy custom vocabulary, capitalization (`ALL CAPS`/lower), NST tags, 5-mode profanity filter | Clean raw captions |
| **Advanced tuning** | Earshot VAD slider, Whisper no-speech threshold, CPU threads | Tuned defaults out of the box |

---

## Curated Models (Downloaded On Demand)

No giant 600 MB+ models are stuffed into the installer. Download what you want straight from the plugin UI — both editions share **`%APPDATA%\obs-captions\models`**, and you can switch or delete models anytime.

| Model | Size | Best For | Notes |
| :--- | :---: | :--- | :--- |
| **`Parakeet v3 q8` *(Default)*** | `638 MB` | Best overall (CPU & GPU) | 25 European languages · ~3.1% WER · zero silence hallucinations |
| `Parakeet v3 q4` | `339 MB` | Compact / CPU-friendly | Half the download, near-identical accuracy |
| `Whisper large-v3-turbo q5` | `547 MB` | GPU · 99 languages | Supports Whisper vocabulary prompts & English translation |
| `Whisper large-v3 q5` | `1.0 GB` | GPU · heavy accents | Highest Whisper accuracy (~1.7 GB VRAM) |
| `Whisper small.en q5` | `181 MB` | English on CPU | Low hallucination rate + prompt support |
| `Whisper small q5` | `181 MB` | Non-European languages on CPU | Japanese, Chinese, Korean, Arabic, etc. |
| `Whisper base.en q5` | `57 MB` | Tiny RAM/disk footprint | Fastest minimal option |

On startup and model load, the plugin probes Vulkan automatically, verifies actual GPU VRAM allocation before trusting the GPU path, and falls back silently to CPU if Vulkan isn't available or fails (with `vulkan-1.dll` delay-loaded).

---

## Installation

### Option A: Unified Windows Installer (Recommended)
1. Download **`obs-captions-1.1.4-windows-x64-installer.exe`** from [Releases](https://github.com/Marek-Codex/obs-captions/releases).
2. Close OBS Studio and run the installer.
   - Pick **OBS Captions Suite** or **OBS Captions Mini** during setup.
   - Automatically removes the other edition if you're switching so you never get double captions or GPU contention.
   - Checks if OBS is running, keeps `%APPDATA%\obs-captions\models` intact across upgrades/switches, and registers cleanly in Windows **Installed Apps** (leaving OBS's plugin folder clean).

### Option B: Separate Portable ZIPs
Grab whichever edition you want from [Releases](https://github.com/Marek-Codex/obs-captions/releases):
- **`obs-captions-suite-1.1.4-windows-x64.zip`**
- **`obs-captions-mini-1.1.4-windows-x64.zip`**

Close OBS Studio and extract the folder (`obs-captions-suite` or `obs-captions-mini`) into:
- **Standard Windows OBS:** `C:\ProgramData\obs-studio\plugins\` → `<plugin>\<plugin>.dll` + `data\` (no `bin\64bit\`)
- **Portable OBS (`portable_mode` / `--portable`):** `<OBS root>\plugins\` *(portable OBS ignores `ProgramData`)*

If upgrading via ZIP from an older release, delete any legacy `<plugin>\bin\64bit\` folder after extracting so OBS loads only the new flattened DLL without a legacy warning. When switching editions via ZIP, remove the opposite folder (`obs-captions-suite` or `obs-captions-mini`) — downloaded models in `%APPDATA%\obs-captions\models` are preserved. Then reopen OBS Studio.

---

## Quick 3-Step Setup

1. Open **`Tools → Captions Suite`** (or **`Tools → Captions Mini`**).
2. Pick your **Microphone** (dropdowns filter to audio-capable OBS sources only) and click **Download** on **`Parakeet v3 q8`**.
3. Click **Apply** — then optionally open **`View → Docks → Captions Preview`** or add **`Sources → + → Caption Overlay`** (includes bundled `OpenDyslexic` font).

---

## Under the Hood

- **Pure-Rust audio & control plane (`crates/captions-core`)**: stereo downmix → `80 Hz` Butterworth HPF → `7.2 kHz` anti-aliasing LPF → `16 kHz` resampler, **Earshot** neural VAD, pre-roll/onset speech segmenter with rolling `worker_busy`-gated live partials, `ureq` HTTPS model downloader, fuzzy Soundex/Levenshtein custom vocabulary matcher, 5-mode suffix-aware profanity filter, CEA-608 32-char packet wrapper, YouTube Live UTC ISO-8601 ingest client, `.srt`/`.txt` session transcripts, and in-place rolling live `.txt` writer.
- **Safe C++17 / Vulkan inference bridge (`csrc/asr_bridge.cpp` + `crates/asr-engine`)**: static `whisper.cpp` + `parakeet` + `ggml-vulkan` build with MSVC SEH guards around GPU probing/loading, VRAM-delta verification, LocalAgreement-2 partial stabilization, hallucination filtering, and `/DELAYLOAD:vulkan-1.dll`.
- **OBS 33 runtime (`crates/obs-captions-suite`)**: multistream `obs_enum_outputs` CEA-608 delivery, OBS Stream Delay sync (`obs_output_get_active_delay`), independent zero-delay recording CEA-608 pacer, and `obs_captions_caption` signals.
- **Zero extra runtime DLLs**: no `onnxruntime.dll`, no `libcurl.dll`, no `Qt6Svg.dll` (custom `QPainter` vector icons), no `VCOMP140.DLL`.

### Workspace Layout

```text
crates/
  asr-engine/          # Safe Rust wrapper over static whisper/parakeet/Vulkan bridge + sanity/partial stabilization
  captions-core/       # Pure-Rust DSP, Earshot VAD, segmenter, models, text filters, CEA-608/YT/SRT/TXT writers
  obs-captions-suite/  # OBS 33 runtime, audio capture, delay-synced outputs, JSON C ABI
csrc/                  # Static C/C++17 bridge over whisper.cpp, parakeet, and ggml-vulkan
include/               # C ABI header shared by Suite and Mini Qt shells
ui-suite/              # Full 6-page Qt6 dialog, Caption Overlay source, Preview Dock, Plexus icons/tokens
ui-mini/               # Minimal 1-window Qt6 shell reusing shared engine, overlay & dock
installer/             # Unified Suite/Mini Inno Setup 6 installer script
scripts/               # bootstrap-deps.ps1 and build.ps1
```

---

## Building & Packaging from Source

Requires Windows x64, Visual Studio 2022 Build Tools (C++ + CMake + Ninja), Rust (`x86_64-pc-windows-msvc`), and optionally the Vulkan SDK (`1.4.x`) for GPU acceleration plus [Inno Setup 6](https://jrsoftware.org/isinfo.php) for the `.exe` installer.

```powershell
# 1. Bootstrap Qt 6.11.1 & whisper.cpp v1.9.1 (plus OBS 33 headers/libs in .deps\obs\)
.\scripts\bootstrap-deps.ps1

# 2. Lint, test full workspace & build both editions
cargo fmt --all -- --check
.\scripts\test.ps1
cargo clippy --workspace -- -D warnings
.\scripts\build.ps1 -Target All -SkipTests

# 3. Package 2 portable ZIPs + 1 unified installer + SHA256SUMS.txt in dist\
.\package.ps1 -SkipBuild

# 4. Optional local install (close OBS first)
.\install.ps1 -Target Suite -SkipBuild   # or -Target Mini
```

---

## Credits & Inspiration

- Workflow inspiration (Tools menu + Preview dock + embedded OBS captions): [ratwithacompiler/OBS-captions-plugin](https://github.com/ratwithacompiler/OBS-captions-plugin)
- Speech inference: [ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp) & NVIDIA Parakeet TDT v3 GGUF (`CC BY 4.0`)
- Voice activity detection: [earshot](https://crates.io/crates/earshot)
- Bundled accessibility font: [OpenDyslexic](https://opendyslexic.org/)

---

## Stats & Star History

<div align="center">
<a href="https://star-history.com/#Marek-Codex/obs-captions&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Marek-Codex/obs-captions&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=Marek-Codex/obs-captions&type=Date" />
    <img alt="OBS Captions Star History Chart" src="https://api.star-history.com/svg?repos=Marek-Codex/obs-captions&type=Date" width="600" />
  </picture>
</a>

<br />

![Last Commit](https://img.shields.io/github/last-commit/Marek-Codex/obs-captions?style=flat-square&color=3CA0FF&label=Last%20Commit)
![Repo Size](https://img.shields.io/github/repo-size/Marek-Codex/obs-captions?style=flat-square&color=A03CFF&label=Repo%20Size)
![Commit Activity](https://img.shields.io/github/commit-activity/m/Marek-Codex/obs-captions?style=flat-square&color=4ED6A7&label=Commits%2Fmo)

</div>

> The README badges and anime counter are external images served by Shields.io and Moe Counter; the counter tracks image loads, not unique installs.

---

## Community & Support

Built by **MarekCodex** under **Plexus Forge** for the **Codex Plexus** community (*Guardians of Codex*).

- **Twitch:** [twitch.tv/marekcodex](https://twitch.tv/marekcodex)
- **Hub:** [marekcodex.tv](https://marekcodex.tv)
- **Ko-fi:** [ko-fi.com/marekcodex](https://ko-fi.com/marekcodex)

Licensed under the [MIT License](LICENSE).
