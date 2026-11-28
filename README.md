<p align="center">
  <img src="assets/icon/icon.png" width="96" alt="logi-tray icon" />
</p>

# logi-tray

Lightweight Windows taskbar battery widget for Logitech wireless peripherals — shows headset and mouse battery percentage directly on the taskbar without Logitech G HUB.

## Features

* **Direct USB HID reading (no G HUB required):**
  * **Mouse:** Logitech HID++ 2.0 mice over LIGHTSPEED receiver or USB cable (`0x1004` Unified Battery / `0x1000` Battery Status), with instant USB plug/unplug detection.
  * **Headset:** Logitech G435 LIGHTSPEED dongle (`046D:0ADF`), using the headset's own voltage table and live MMI charging indications.
* **Taskbar integration:** renders a crisp native Direct2D/DirectWrite widget anchored to the Windows taskbar, stays visible when the taskbar gains focus, hides automatically under fullscreen apps, and includes a system tray menu (`Refresh now`, `Start with Windows`, `Exit`).
* **Clean separation:** `src/data` (HID polling & device protocols) is decoupled from `src/ui` (Direct2D rendering & Win32 taskbar/tray windowing) via `src/model.rs`.

## Build & Test

Requires the Rust toolchain on Windows 10/11:

```powershell
cargo test
cargo build --release
```

The portable executable is built at `target\release\logi-tray.exe`.
