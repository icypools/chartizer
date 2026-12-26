# Building Chartizer

Every app compiles the Rust core in, so all need [rustup](https://rustup.rs). From the repository root:

```sh
./build.sh mac [--install]             # dist/Chartizer.app
./build.sh ios [sim]                   # dist/Chartizer-iOS.ipa (unsigned), or the simulator app
./build.sh linux [--check|--install]   # --check only type-checks, on a Mac too
./build.sh windows                     # on Windows, from Git Bash
./build.sh android
./clean.sh mac|ios|apple|linux|windows|android|core|all
```

With no argument they print their usage. Each runs that app's own `build.sh` / `clean.sh` in `apps/`, the same commands as
CI, and says what this machine is missing. `CHARTIZER_DIST=<dir>` puts the Apple builds elsewhere. `clean.sh` removes only
regenerable output inside the repository. CI's downloads for Linux, Windows and Android are on each run's page.

## Mac

Runs on macOS 14+ (Apple silicon). Building needs the macOS 26 SDK or later (Xcode 26+ or its Command Line Tools) and:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
```

`./build.sh mac --install` puts the app in `/Applications` (refused while it runs) and leaves no copy behind.

A local build is signed ad hoc, so macOS asks again after every build before it hands over saved broker keys. With an
"Apple Development" certificate (Xcode → Settings → Accounts → Manage Certificates; a free Apple ID does) `--install`
signs with it, and one "Always Allow" lasts. Another identity: `CHARTIZER_SIGN_IDENTITY`. A self-signed certificate
doesn't help: the Keychain wants a Team ID.

The Swift package (`apps/apple`) needs the core built first: `scripts/build-rust-core.sh macos`.

## iPhone and iPad

iOS 17+. Building needs Xcode 26 with the iOS platform and `brew install xcodegen`. To put it on your phone, either:

- **Xcode:** run `./build.sh ios` once, open `apps/apple/ios/ChartizerMobile.xcodeproj`, choose your team under Signing &
  Capabilities (a free Personal Team works), pick the phone and press Run. On the phone turn on Developer Mode (Settings →
  Privacy & Security) and trust your profile (General → VPN & Device Management).
- **Sideloadly, AltStore or SideStore:** open `dist/Chartizer-iOS.ipa` and sign it with your Apple ID.

A free Apple ID's signature lasts 7 days; run or refresh it again to renew. Watchlists and settings stay on the phone.

## Linux

GTK 4.12+ and libadwaita 1.5+ (Ubuntu 24.04 or newer): `sudo apt install libgtk-4-dev libadwaita-1-dev`. The build is
`apps/linux/target/release/chartizer`, with `core/target/release/chartizer-mcp` beside it for AI control. `--install` adds
it to your account's launcher (`~/.local`, or `PREFIX=<dir>`), `--uninstall` removes it.

## Windows

Windows 10 (2004) or later, Visual Studio 2022 or its Build Tools (MSBuild, the .NET 8 SDK). The build is
`apps/windows/Chartizer/bin/app/Chartizer.exe`: unpackaged and self-contained, with only the parts of .NET and the Windows
App SDK it uses.

## Android

JDK 17, the Android SDK and NDK (`ANDROID_NDK_HOME`), Gradle (8.11.1 in CI; there is no wrapper), `cargo install cargo-ndk`
and `rustup target add aarch64-linux-android`. The build is `apps/android/app/build/outputs/apk/release/app-release.apk`,
signed with this computer's debug key. For an Intel computer's emulator: `ANDROID_ABIS=x86_64 ./build.sh android`.

## Checks

Run `scripts/install-hooks.sh` once after cloning; the hooks and the lines they want in a commit message are in
`CLAUDE.md`. Tests: `cargo test --workspace` in `core/`;
`CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple` (without the data folder some
reach the real Keychain); `scripts/mac-gestures.py`, a mouse on the built Mac app; `scripts/ios-smoke.sh` and `scripts/ios-ui-tests.sh` on a throwaway simulator. What
a push to main needs, for the apps it touches: `scripts/validate-local.sh` ([dev.md](dev.md)).

## Automatic clean-up

`scripts/auto-clean-install.sh mac|linux|windows|all` sets up (`remove` takes away) a scheduled `scripts/auto-clean.sh` /
`auto-clean.ps1`, which clears a checkout's build output after 3 days without a build, debug builds once `core/target`
passes 4 GB, and on the Mac stale DerivedData, test simulators and old downloads (`--dry-run` shows what would go); and
`scripts/idle-vms.sh`, which shuts down a test VM nobody has used for an hour
(`touch ~/.config/chartizer-vms/keep-running` keeps it up).
