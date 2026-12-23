# Building Chartizer

Every app needs Rust ([rustup](https://rustup.rs)): the core is compiled into each of them. CI builds all five
(`.github/workflows/`: `apple.yml`, `linux.yml`, `windows.yml`, `android.yml`, plus `core.yml` for the core's tests on
Linux and Windows, `rules.yml` for the repository's rules, and `chart-compare.yml`, run by hand, to compare two builds' charts). Linux, Windows and
Android upload downloadable builds and screenshots; the Mac and iPhone jobs build unsigned and upload the iOS
screenshots.

From the repository root, `./build.sh <app>` builds one app and `./clean.sh <app>` removes its build output. Each app's
folder has its own `build.sh` and `clean.sh` (`apps/apple` also `build-ios.sh`), which run that platform's usual tools,
the same commands as CI, and say what is missing when this machine can't build it:

```sh
./build.sh mac [--install]   # Mac app (apps/apple/build.sh)
./build.sh ios [sim]         # iPhone / iPad app (apps/apple/build-ios.sh)
./build.sh linux [--check|--install]   # Linux app (apps/linux/build.sh); --check: cargo check only, also on a Mac
./build.sh windows           # Windows app, on Windows from Git Bash (apps/windows/build.sh)
./build.sh android           # Android app (apps/android/build.sh)
./clean.sh mac|ios|apple|linux|windows|android|core|all   # removes that build output inside the project, prints the space freed
```

`./build.sh` and `./clean.sh` with no argument print their usage. `./clean.sh` removes only regenerable output inside
the repository (never the installed app, your settings or anything tracked by git); `core` is `core/target`, `all`
is every app, the core and `dist`.

Automatic cleanup keeps build caches from filling the disk: `scripts/auto-clean.sh` (Mac and the Linux VM, every two
hours) and `scripts/auto-clean.ps1` (the Windows VM, daily) clear a checkout's build output after 3 days without a
build, its debug builds once `core/target` passes 4 GB, and on the Mac stale DerivedData, test simulators, unused
simulator runtimes, old Homebrew downloads and the stopped emulator's snapshots. The VMs TRIM their disks, so their
disk files on the Mac shrink too. A Mac or Linux run that meets a build waits up to 90 minutes for a gap. `--dry-run` shows what a run would remove. Set it up with
`scripts/auto-clean-install.sh mac|linux|windows|all` (`remove` takes the Mac's jobs away). Claude's scratch clones and
target folders under `/private/tmp` are covered too.

The same install sets up `scripts/idle-vms.sh`, which shuts down a test VM nobody has used for an hour: each one holds
6 GB or more of the Mac's 16. It looks at the VM's CPU use, SSH connections and running builds, checks and apps
first; `touch ~/.config/chartizer-vms/keep-running` keeps the VMs up. Run one VM at a time, and not beside the iOS
Simulator. An idle Gradle daemon ends after 10 minutes (`apps/android/gradle.properties`).

## Mac and iPhone

The Swift package is `apps/apple`; the scripts run from the repository root. The Mac app runs on macOS 14+ (Apple
silicon); building it needs the macOS 26 SDK or later (Xcode 26+, or its Command Line Tools; Xcode and
`brew install xcodegen` for the iPhone app, see [iPhone and iPad](#iphone-and-ipad)) and rustup with the Apple targets
(the core is linked in as a static library):

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
```

```sh
./build.sh mac          # builds dist/Chartizer.app (builds the Rust core first: scripts/build-rust-core.sh)
./build.sh mac --install   # builds and moves it to /Applications/Chartizer.app (refused while Chartizer runs); no copy left in dist
CHARTIZER_DIST=/tmp/out ./build.sh mac   # the same as the first, into /tmp/out/Chartizer.app (./build.sh ios takes it too)
./clean.sh apple        # removes apps/apple/.build, apps/apple/build, the generated iOS project, the Apple Rust targets' output and the apps in dist (not /Applications)
open dist/Chartizer.app
```

A local build is signed ad hoc, so to the Keychain every build is a new app and macOS asks again before it hands over
the saved broker keys. `--install` signs the installed copy with an "Apple Development" certificate when the Mac has
one (Xcode → Settings → Accounts: add an Apple ID, a free one does, then Manage Certificates → + → Apple Development),
and one "Always Allow" lasts: the Keychain trusts the certificate's Team ID, which every build keeps. Without a Team ID
it still asks after each update: an item's partition list names the code hash of the build that saved it and of each
build allowed since, so a self-signed certificate ("Chartizer Local Signing", Keychain Access → Certificate Assistant →
Create a Certificate: Self-Signed Root, Code Signing) only keeps the access list's trust, not the partition's. Another
identity with `CHARTIZER_SIGN_IDENTITY`. A key saved under another signature is saved again once by the first build
that reads it (Keychain.remake), so it takes the new one. The certificate and its key stay in the keychain, never in
the repository.

`swift build --package-path apps/apple` / `swift test --package-path apps/apple` need
`apps/apple/build/rust/ChartizerFFI.xcframework` (made by `scripts/build-rust-core.sh macos` or `./build.sh mac`) and stop
with a message saying so when it is missing. The Swift code is the shell (views, windows, menus, platform services)
over the core.

## Linux

Needs GTK 4.12+ and libadwaita 1.5+ (Ubuntu 24.04 or newer, as in CI) and Rust:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev     # or your distribution's GTK 4 and libadwaita packages
./build.sh linux    # apps/linux/target/release/chartizer, and core/target/release/chartizer-mcp (the AI-control bridge, shipped beside the app)
./build.sh linux --install   # the same, then into your account's launcher with its icon (~/.local, or PREFIX=<dir>); --uninstall removes it
```

It runs `cargo build --release` in `apps/linux`, then `cargo build --release -p chartizer-mcp` in `core`.

CI also packages an AppImage and a tarball (`linux.yml`).

## Windows

Needs Windows 10 (2004) or later, Visual Studio 2022 or its Build Tools (MSBuild, the .NET 8 SDK) and Rust; the Windows
App SDK and Win2D come from NuGet (`/restore`):

```sh
./build.sh windows    # from Git Bash: apps/windows/Chartizer/bin/app/Chartizer.exe
```

It runs `cargo build --release -p chartizer-ffi -p chartizer-mcp` in `core` (chartizer_ffi.dll, chartizer-mcp.exe),
then `msbuild Chartizer.csproj -restore -p:Configuration=Release -p:Platform=x64 -p:RuntimeIdentifier=win-x64` in
`apps/windows/Chartizer` (MSBuild from PATH, or found through Visual Studio's vswhere).

The app is unpackaged and self-contained, with only the parts of .NET and the Windows App SDK it uses; CI uploads it as a zip (`windows.yml`). Windows draws flag emoji as two
letters, so the app bundles the flags it can show as small images (`Assets/Flags`, [THIRD_PARTY.md](../THIRD_PARTY.md)).

## Android

Needs JDK 17, the Android SDK and NDK (`ANDROID_NDK_HOME`), Gradle (CI uses 8.11.1; there is no wrapper) and
`cargo install cargo-ndk`, with the Rust target `aarch64-linux-android`
(`rustup target add …`):

```sh
./build.sh android    # apps/android/app/build/outputs/apk/release/app-release.apk
```

It is a release build with only the code it uses (R8), signed with the building computer's debug key, for 64-bit ARM.
For an Intel computer's emulator: `ANDROID_ABIS=x86_64 ./build.sh android` (Rust target `x86_64-linux-android`).

It runs `cargo ndk -t arm64-v8a -P 28 -o ../apps/android/app/src/main/jniLibs build --release -p chartizer-ffi`
in `core`, then `gradle --no-daemon assembleRelease` in `apps/android` (`ANDROID_HOME` and `ANDROID_NDK_HOME`, or
Android Studio's default SDK folder).

## Checks

Run `scripts/install-hooks.sh` once after cloning. The hooks enforce the definition of done (CLAUDE.md):
a commit that changes the UI of some platforms but not all five needs a `Parity: …` line saying where else it lands
(or the docs/parity.md exception), one that adds ten lines or more to the apps needs a `Logic: …` line naming the core
functions behind them, and `scripts/check-dod.sh` must pass before a commit or push. It runs
`scripts/check-app-logic.py`: all logic goes in the core, so a line in an app that looks like some (text, formatting,
requests, calculations, prices, dates, sorting, lists, rules, defaults) fails unless `scripts/app-logic-allowed.txt` has
it with a reason. It sees signs, not meaning: state kept in an app or an odd calculation is for the review and the
`Logic:` line. Tests: `cargo test --workspace` in `core/`,
`CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple` (without the data folder
some tests reach the real Keychain); `scripts/ios-smoke.sh` checks a fresh iOS install on a throwaway simulator
(first-run defaults the same as the Mac, every tab opens) and `scripts/ios-ui-tests.sh` runs the iOS gesture tests.

## iPhone and iPad

The iOS app (iOS 17+, iPhone and iPad) shares the Mac app's Swift code for data, charts, financials, options and
futures curves (`apps/apple/Sources/ChartizerCore`) and the same Rust core, with a tab bar: **Watchlists**, **Chart**,
**Search**, **Settings**. From a chart, the buttons at the top open the futures curve, the options chain, financials or
the portfolio, when the symbol has them; the sliders button has undo and redo, indicators, chart type, grid and
layouts, chart style, compare, portfolios and invert, and the buttons on the chart switch percent, log, extended
hours and auto scale. Pinch to zoom, drag to pan, long-press a watchlist row for more, swipe to remove. Settings and
watchlists are saved on the device. There is no AI control on the iPhone (nor on Android): a phone app gets no new
way in.

Build (needs Xcode 26 or later with the iOS platform, `brew install xcodegen`, and rustup with the iOS targets: see
above; the Xcode project builds the Rust core in a build phase):

```sh
./build.sh ios          # unsigned dist/Chartizer-iOS.ipa, for sideloading
./build.sh ios sim      # dist/Chartizer-iOS-sim.app for the simulator
```

Install on your phone, either way:

- **Xcode** (simplest): run `./build.sh ios` once (it generates `apps/apple/ios/ChartizerMobile.xcodeproj`), open that project,
  select the ChartizerMobile target → Signing & Capabilities → Team: your Apple ID (a free "Personal Team" works),
  plug in the phone, pick it as the destination and press Run. On the phone, turn on Settings → Privacy & Security →
  Developer Mode, and trust your developer profile under Settings → General → VPN & Device Management.
- **Sideloadly, AltStore or SideStore**: open `dist/Chartizer-iOS.ipa` in one of them and sign it with your Apple ID.

With a free Apple ID the app's signature lasts 7 days; run it from Xcode again (or refresh in AltStore/SideStore) to
renew it. Your watchlists and settings stay on the phone.
