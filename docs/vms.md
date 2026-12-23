# Local Linux and Windows VMs

The Linux and Windows apps are checked on the owner's Mac (Apple Silicon) in two UTM virtual machines, before a push
to main: `scripts/validate-local.sh` copies the working tree in over SSH, builds and runs each app's checks there
(`scripts/linux-checks.sh`, `scripts/windows-checks.ps1`: AI control, screenshots, README claims), and brings the
evidence back to `validate-out/`. Both VMs are ARM64: the x86_64 builds and the release downloads stay in CI
(`.github/workflows/linux.yml`, `windows.yml`), which runs the same check scripts only when started by hand.

| VM (UTM name) | System | SSH host | Account |
|---|---|---|---|
| Chartizer Linux (Ubuntu 24.04) | Ubuntu 24.04 LTS arm64 (as CI's ubuntu-24.04), GNOME, 4 cores, 6 GB (with 4 a release build runs out of memory), 40 GB disk | `chartizer-linux` | `dev`, signs in by itself |
| Chartizer Windows (11 ARM) | Windows 11 Pro ARM64, not activated (no license: a watermark, nothing else), 4 cores, 6 GB, 64 GB disk | `chartizer-win` | `dev` (administrator), signs in by itself |

The SSH hosts are entries in `~/.ssh/config` on the Mac (the VMs' `.local` names over mDNS, key `~/.ssh/chartizer_vm`);
the Windows password is in `~/.config/chartizer-vms/windows.txt`, outside the repository.

## Using them

- Everything: `scripts/validate-local.sh` (Mac, iOS simulator, Linux VM, Windows VM, Android emulator when the SDK is
  there); one part: `scripts/validate-local.sh linux`; builds and tests only: `--quick`. A stopped VM is started with
  `utmctl` and stopped again afterwards.
- By hand: `ssh chartizer-linux`, then in a clone (`git clone -b dev https://github.com/icypools/chartizer`):
  `./build.sh linux`, `scripts/linux-checks.sh [mcp|shots|claims]`. The app on the VM's desktop:
  `XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0 apps/linux/target/release/chartizer &`.
- Windows: `ssh chartizer-win` (PowerShell), then `cmd /c scripts\windows-checks\build-arm64.cmd`, which runs
  `CHARTIZER_WINDOWS_PLATFORM=ARM64 ./build.sh windows` from a Developer environment (a plain `bash -l` puts Git's own
  `link` ahead of MSVC's and the core fails to link; x64 is the default, for CI). The checks need the desktop
  session, which SSH doesn't have: `powershell -File scripts\windows-checks\run-interactive.ps1 [shots|claims|mcp|all]`
  runs `scripts/windows-checks.ps1` there as a scheduled task and prints its log.
- The checks write each app's settings: Linux in a scratch folder (`XDG_CONFIG_HOME`), Windows in the `dev` account's
  `%APPDATA%\Chartizer` (removed again). Don't use the VMs' apps for anything you want to keep.

## What was installed

- Ubuntu (cloud image + cloud-init): build-essential, pkg-config, libgtk-4-dev, libadwaita-1-dev, the fonts CI uses,
  xvfb, dbus-x11, imagemagick, openbox, xdotool, ubuntu-desktop-minimal (GDM signs `dev` in), qemu-guest-agent,
  spice-vdagent, avahi-daemon, Rust (rustup, stable). Ubuntu's setup and upgrade pop-ups are removed and release
  upgrades are off: it stays on 24.04 to match CI.
- Windows (Microsoft's Windows 11 Arm64 ISO, unattended install with UTM's drivers): UTM guest tools, OpenSSH server
  (Win32-OpenSSH, key login for `dev`; Windows Update's own OpenSSH install replaced its service on a reboot once:
  reinstall the MSI if SSH stops answering), Git for Windows, Rust (aarch64-pc-windows-msvc), LLVM (clang: a Rust
  dependency compiles C with it on ARM64), .NET 9 SDK (it builds the net8.0 app), PowerShell 7, Visual Studio 2022
  Build Tools (C++ ARM64, Windows 11 SDK 10.0.26100, the UWP build tools for WinUI's PRI packaging, MSBuild).
  MSBuild's `Bin\arm64` folder is on the machine PATH, so `build.sh` finds it without vswhere.
  Slimmed down on 2026-12-21 from 56 to 28 GB used of its 64 GB: Visual Studio's own copy of clang, the x86 and x64
  C++ tools and libraries, most of LLVM's programs, the 10.0.22621 SDK, the UWP and .NET Native packages, the .NET 8
  SDK, x86 and x64 .NET, and Copilot, Teams, Photos, Paint and other preinstalled apps are gone, and reserved storage is
  off. An x64 build doesn't work there: CI does it. Superseded Windows updates can't be uninstalled.

## Rebuilding a VM

UTM keeps each VM in `~/Library/Containers/com.utmapp.UTM/Data/Documents/`. To start over, delete it in UTM and redo
the steps above: the Ubuntu VM from `noble-server-cloudimg-arm64.img` with a cloud-init seed disc (label `cidata`,
attached as SCSI: UTM's USB CD isn't seen early enough), the Windows VM from the ISO with an `Autounattend.xml` disc
built from UTM's guest tools ISO (drivers on it; display `virtio-ramfb`, disk NVMe; a key press at "Press any key to
boot from CD" through the QEMU monitor, `-monitor tcp:127.0.0.1:45454,server,nowait`, `sendkey ret`).

Without an open UTM window the Windows VM draws app windows blank in screen captures; the app's own pictures (`Shot`)
are fine, and each desktop capture has a `.txt` beside it with what the windows, menus and dialogs hold.
