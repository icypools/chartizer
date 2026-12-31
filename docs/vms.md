# Local Linux and Windows VMs

`scripts/validate-local.sh` checks the Linux and Windows apps in two UTM virtual machines on the owner's Mac: it copies
the working tree in over SSH, builds, runs `scripts/linux-checks.sh` / `scripts/windows-checks.ps1` (the
running app through AI control, screenshots) and brings the evidence back to `validate-out/`. Both are ARM64; CI has the x86_64 builds.

| VM | System | SSH host |
|---|---|---|
| Chartizer Linux (Ubuntu 24.04) | Ubuntu 24.04 LTS, GNOME, 4 cores, 6 GB (a release build runs out of memory with 4), 40 GB disk | `chartizer-linux` |
| Chartizer Windows (11 ARM) | Windows 11 Pro, not activated, 4 cores, 6 GB, 64 GB disk | `chartizer-win` |

Both sign in the account `dev` by themselves. The SSH hosts are in the Mac's `~/.ssh/config`; the Windows password is in
`~/.config/chartizer-vms/`, outside the repository. Run one VM at a time, and not beside the iOS Simulator (memory).

## Using them

- `scripts/validate-local.sh linux` or `windows` (`--quick`: builds and tests only) starts a stopped VM with `utmctl` and
  stops it again.
- UTM out of sight is slowed by macOS (App Nap), its VMs to a third of their speed: an app that starts in 2.5 s takes 5
  to 8. The script opens UTM without App Nap; when UTM is already open with it, the script says so: quit UTM first, or
  open it with `open -g -a UTM --args -NSAppSleepDisabled YES`.
- Linux by hand: `ssh chartizer-linux`, then in a clone `./build.sh linux` and `scripts/linux-checks.sh [app|shots]`.
  On the VM's desktop: `XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-0 apps/linux/target/release/chartizer &`.
- Windows by hand: `ssh chartizer-win`, then `cmd /c scripts\windows-checks\build-arm64.cmd` (a plain `bash -l` puts Git's
  `link` ahead of MSVC's and the core fails to link). The checks need the desktop session, which SSH doesn't have:
  `powershell -File scripts\windows-checks\run-interactive.ps1 [app|shots|all]`.
- The Linux checks keep their settings in a scratch folder, the Windows checks in the `dev` account's
  `%APPDATA%\Chartizer`, whose own files are put aside meanwhile.
- Without an open UTM window, Windows draws app windows blank in desktop captures. The app's own pictures are fine, and
  each desktop capture has a `.txt` beside it with what the windows hold.

## Rebuilding one

UTM keeps the VMs in `~/Library/Containers/com.utmapp.UTM/Data/Documents/`. Delete the VM in UTM, then:

- **Ubuntu:** `noble-server-cloudimg-arm64.img` with a cloud-init seed disc (label `cidata`, attached as SCSI: a USB CD
  isn't seen early enough). Once it is set up, `sudo touch /etc/cloud/cloud-init.disabled` and detach the disc: UTM
  doesn't start a VM whose disc file is gone. Packages: build-essential, pkg-config, libgtk-4-dev, libadwaita-1-dev,
  CI's fonts, xvfb, dbus-x11, imagemagick, openbox, xdotool, ubuntu-desktop-minimal, qemu-guest-agent, spice-vdagent,
  avahi-daemon, rustup. Release upgrades off, to stay with CI's version.
- **Windows:** the Windows 11 Arm64 ISO with an `Autounattend.xml` disc built from UTM's guest tools ISO (it has the
  drivers; display `virtio-ramfb`, disk NVMe). "Press any key to boot from CD" needs a key through the QEMU monitor
  (`-monitor tcp:127.0.0.1:45454,server,nowait`, `sendkey ret`). Then: the guest tools, Win32-OpenSSH (reinstall its MSI
  if SSH stops answering after a Windows update), Git for Windows, Rust (aarch64-pc-windows-msvc), LLVM's clang, the .NET
  9 SDK, PowerShell 7, and Visual Studio 2022 Build Tools with C++ ARM64, the Windows 11 SDK 10.0.26100, the UWP build
  tools and MSBuild, whose `Bin\arm64` goes on the machine PATH.
