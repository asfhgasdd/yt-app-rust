# YouTube Desktop (`yt-rust`)

An ultra-lightweight, 100% pure-Rust desktop YouTube client built to match `youtube.com` 1:1 with minimal RAM/CPU overhead, zero VRAM when browsing, hardware-accelerated video decoding & upscaling, and a native Picture-in-Picture player.

## Features

- **1:1 Desktop YouTube UI/UX:** Home feed with infinite scroll & category chips, Shorts player with gapless auto-loop & smooth swipe transitions, Watch page with Theater / Fullscreen / Miniplayer / Playlist queue / Chapters / Comments, Channel pages (Home, Videos, Shorts, Live, Playlists, Posts, Search, About), Subscriptions, History, Watch Later, Liked Videos, and Search with autocomplete.
- **Hardware Video Decode & Upscaling (8K / 4K / 1080p Premium):** AV1, VP9, and H.264 GPU decoding via Media Foundation + D3D11 DXVA, NVIDIA RTX Video Super Resolution (VSR) & RTX HDR, Intel VSR, FidelityFX CAS, and Lanczos3 upscaling — toggleable live from the quality gear menu.
- **Gaming-Aware Hardware Optimizer:** Automatically detects active games and selects the best decode/upscale path for Intel hybrid E-cores, iGPUs, AMD chips, and X3D CPUs without hurting game FPS.
- **Picture-in-Picture:** Borderless, always-on-top native PiP window with auto-resolution scaling relative to display size, live upscaler status, seek bar, and full mouse/keyboard controls.
- **Google Sign-In & Offline Downloads:** Normal browser-based Google login, saved settings, customizable global keybinds, Discord Rich Presence (off by default), and offline downloads.

## Building from Source

```powershell
cargo build --release
```

The compiled executable is placed at `target/release/yt-rust.exe`.
