# Changelog

All notable changes to **OBS Captions (Suite & Mini)** are documented in this file.

## [1.1.2] — 2026-12-21

### Fixed
- **Lock-free SPSC audio queue & drop telemetry:** Replaced mutex-contended `AudioRingBuffer` sharing between OBS's audio thread and the capture consumer with a preallocated power-of-two `SpscAudioRing` tracking `dropped_samples` and `contention_drops` explicitly (exposed as `dropped_audio_samples` in `StatusSnapshot`).
- **Mid-sentence mute transition fix:** Moved the mute/scene-active gate check ahead of the empty-buffer early exit on a monotonic `100 ms` timer so muting mid-sentence clears the active segment, VAD state, live partial, and overlay text even when no subsequent audio arrives.
- **Reproducible test script:** Added `scripts/test.ps1` for running `asr-engine` and `captions-core` tests with MSVC build tools automatically configured.
- Added regression tests for concurrent SPSC ring streaming/overrun accounting and mid-sentence mute reset.

## [1.1.1] — 2026-12-21

### Fixed
- Prior release of OBS Captions Suite & Mini with Vulkan GPU auto-detection, Parakeet v3 / Whisper model manager, and Plexus Forge Qt6 UI.
