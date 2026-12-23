# Changelog

All notable changes to **OBS Captions (Suite & Mini)** are documented in this file.

## [1.1.4] — 2026-12-23

### Changed & Fixed
- **Lazy & async startup:** Removed synchronous Vulkan probe from OBS boot (`SuiteRuntime::new()`), unlocked `RUNTIME` across ASR engine loading, added a joined background startup worker (`captions_suite_start_saved_async`), and registered bundled fonts with `FR_PRIVATE` to avoid broadcasting `WM_FONTCHANGE`.
- **OBS Studio 33+ flattened packaging:** Switched Suite and Mini ZIPs/installers to the flattened layout (`obs-captions-suite\` / `obs-captions-mini\` DLL + `data\`), preserved cached caption models and Suite/Mini switching, added safe legacy `bin\64bit\` cleanup on upgrade, and documented portable OBS ZIP installs.

## [1.1.3] — 2026-12-21

### Fixed
- **Clean-checkout full-workspace tests (`scripts/test.ps1`):** Extracted `csrc/asr_bridge.cpp` into a reusable `asr_bridge` CMake static target and updated `scripts/test.ps1` to auto-configure/build native static libraries and pass explicit linker flags (including `advapi32.lib` and `/DELAYLOAD` for `obs.dll`, `obs-frontend-api.dll`, and `vulkan-1.dll`) so `cargo test --workspace` runs in one documented command in debug or release (`-Release`).
- Added `overlay_buffer_ffi_round_trip` unit test in `obs-captions-suite`.

## [1.1.2] — 2026-12-21

### Fixed
- **Lock-free SPSC audio queue & drop telemetry:** Replaced mutex-contended `AudioRingBuffer` sharing between OBS's audio thread and the capture consumer with a preallocated power-of-two `SpscAudioRing` tracking `dropped_samples` and `contention_drops` explicitly (exposed as `dropped_audio_samples` in `StatusSnapshot`).
- **Mid-sentence mute transition fix:** Moved the mute/scene-active gate check ahead of the empty-buffer early exit on a monotonic `100 ms` timer so muting mid-sentence clears the active segment, VAD state, live partial, and overlay text even when no subsequent audio arrives.
- **Reproducible test script:** Added `scripts/test.ps1` for running `asr-engine` and `captions-core` tests with MSVC build tools automatically configured.
- Added regression tests for concurrent SPSC ring streaming/overrun accounting and mid-sentence mute reset.

## [1.1.1] — 2026-12-21

### Fixed
- Prior release of OBS Captions Suite & Mini with Vulkan GPU auto-detection, Parakeet v3 / Whisper model manager, and Plexus Forge Qt6 UI.
