# DeckCraft for Android (arm64-v8a)

An unofficial Android port of **[DeckCraft](https://github.com/storytold/deckcraft)** — the real engine
and egui interface, packaged as a NativeActivity APK for sideloading on arm64 devices.

| | |
|---|---|
| Upstream project | [`storytold/deckcraft`](https://github.com/storytold/deckcraft) — Apache-2.0 OR MIT |
| Pinned commit | `fc21937dcc043c6bff4f3e393521539db1ef3edc` (upstream version `0.21.0`, tag `v0.21.0`) |
| Android package | `ai.storyteller.deckcraft` |
| Built APK | `deckcraft-0.21.0-arm64-v8a-20261227.apk` — 75.6 MiB, arm64-v8a, signed with a local test key (2026-12-27) |
| APK sha256 | `fd37766756b7fc486dba0f75144d882b693db3039960007626c54e0c812b683b` |
| Upstream files changed | 2 tracked files (`Cargo.toml`, `Cargo.lock`), no upstream source edits — see [`patches/`](patches/) |
| New port crate | `apps/deckcraft-android/` — the shell crate plus resources |
| Fonts | [`craft-fonts`](https://github.com/storytold/craft-fonts) @ `37827adc` (embedded at build time) |

## What this repository is

This is **not a fork** of DeckCraft. It holds only the Android layer, so it stays small, readable,
and obviously separable from upstream:

```
apps/deckcraft-android/     the new shell crate — copy it into your checkout of upstream
patches/                    the diff against upstream — apply it after checking out the pin
vendor/winit/               the winit fork with the Android wheel/hover fix (see vendor/README.md)
docs/PORT-NOTES.md          what was changed and why, fix by fix, with how each one was checked
scripts/                    cross-compile environment, build and verify scripts
CHANGELOG.md                what is in the published APK
```

The Android layer is not a reimplementation. It is a shell crate that fills the same `Services`
struct the desktop and web shells fill, so the real engine and the real egui UI run unchanged.

## Build it

Prerequisites: Rust (rustup) with the `aarch64-linux-android` target, Android SDK + NDK r27, a
JDK 21, `cargo install cargo-apk --version 0.10.0`, and the
[`craft-fonts`](https://github.com/storytold/craft-fonts) checkout at the pin below (the UI is built
from it; without the fonts a release build is refused).

```bash
git clone https://github.com/storytold/deckcraft.git
cd deckcraft
git fetch --depth 1 origin fc21937dcc043c6bff4f3e393521539db1ef3edc
git checkout FETCH_HEAD                        # the exact commit this port targets
git apply /path/to/0001-deckcraft-android-port.patch
cp -r /path/to/deckcraft-android/apps/deckcraft-android apps/
cp -r /path/to/deckcraft-android/vendor .      # the patched winit the manifest points at

git clone https://github.com/storytold/craft-fonts.git ../craft-fonts
git -C ../craft-fonts checkout 37827adc41fd165f9a9234ac40f94dbad353aa69

# any keystore of your own signs an installable APK; a throwaway test key is fine for sideloading
keytool -genkeypair -keystore ks.jks -alias deckcraft -keyalg RSA -keysize 3072 -validity 10000 \
        -dname "CN=Local Test, O=Local, C=US"
# keytool prompts for the two passwords; put them in the environment for cargo-apk
read -rsp "keystore password: " CARGO_APK_RELEASE_KEYSTORE_PASSWORD; echo
export CARGO_APK_RELEASE_KEYSTORE="$PWD/ks.jks"
```

Then, from that checkout (the script builds the directory it is run in, not its own location):

```bash
export ANDROID_HOME=/path/to/android-sdk JAVA_HOME=/path/to/jdk-21
/path/to/deckcraft-android/scripts/build-apk-linux.sh
```

`scripts/android-env-linux.sh` is the cross-compile environment (NDK clang at API 26, the C compiler
the native dependencies need, and the JDK); `scripts/build-apk-linux.sh` sets
`CRAFT_FONTS_REQUIRED=1`, wraps the build and runs the verifier; `scripts/verify-apk-linux.sh`
checks the artifact with `aapt2`, `apksigner`, `unzip`, `llvm-nm`, `file` and `sha256sum`. The
original `scripts/android-env.sh`, `build-apk.sh` and `verify-apk.sh` remain as the Windows/MSYS
environment earlier releases were built in.

## Install

```bash
adb install -r deckcraft-0.21.0-arm64-v8a-20261227.apk
```
or copy the APK to the device and open it (installing from unknown sources must be allowed).

On first run, grant **Settings ▸ Apps ▸ DeckCraft ▸ Special access ▸ All files access** if you want
the in-app picker to reach files outside the app's own folders. Without it, Android 10+ refuses a
`read_dir` of shared storage by path, and the picker can only offer the app's own directory.

## Verification status

Everything below was checked on the machine this build was made on, on 2026-12-29. A tick means the
check was *run*, not inferred; the wording says how far it goes. The APK was **not** launched on a
device or emulator as part of this build.

| Claim | How it was checked | Result |
|---|---|---|
| `patches/…patch` applies to a clean checkout of the pin | fresh `git archive fc21937d` + port `apps/` and `vendor/` + `git apply --check` | ✅ applies cleanly |
| The port crate compiles for Android | `scripts/build-apk-linux.sh` (`cargo apk build --release -p deckcraft-android`, `CRAFT_FONTS_REQUIRED=1`, `CARGO_PROFILE_RELEASE_STRIP=symbols`) | ✅ exit 0 |
| The port crate's own tests | `cargo test -p deckcraft-android --lib` with winit's host backends enabled (see `CHANGELOG.md`) | ✅ 19 pass |
| APK is signed and is the right artifact | `apksigner verify --verbose`, `aapt2 dump badging`, `unzip -l`, `llvm-nm`, `zipalign -c -P 16 4`, sha256 | ✅ v2/v3 signatures true, `native-code: 'arm64-v8a'`, package `ai.storyteller.deckcraft`, versionName `0.21.0`, versionCode `16782592`, 16 KB aligned |
| Presentation fonts are embedded | the generated font table has 57 `CraftFont` entries; font data is present in the shipped `.so` | ✅ fonts from `craft-fonts` @ `37827adc` |
| The shipped tree matches the built tree | fresh `git archive fc21937d` tree + patch applied + port crate and `vendor/` copied in compared with the build tree | ✅ patched files, `apps/deckcraft-android/` and `vendor/` identical |
| Behaviour on real hardware | not run: no device was connected during this build | ⚠️ unverified |

**Before trusting the APK:** the source side is verified as listed above; runtime behaviour rests
only on the hand-testing that produced the fixes in [`docs/PORT-NOTES.md`](docs/PORT-NOTES.md) for
earlier releases. There is no automated device test in this repository.

## Known gaps

- **Runtime verification is hand-testing only**; this build was not launched on hardware.
- **No audio output** (`cpal` has no Android backend here) — embedded audio in a presentation is silent.
- **The system clipboard is text only.** Copy/Paste crossed the app boundary for text;
  pictures and HTML on the clipboard are still out of reach (`ClipData` carries them, but this
  port does not negotiate those formats yet).
- **All files access is a manual grant**; without it the picker offers only the app's own directory.
- **Split-screen is defended, not proven** — `config_changes` is what keeps the Activity from being
  recreated; an aggressive device that recreates it anyway will still show the blank-surface symptom.
- **Android 16 ignores the status-bar opt-out** used by theme variant A; the port ships variant B.


## The rest of this set

Every port in this set is built from the same patched upstream tree and published by
[@physicistlk](https://github.com/physicistlk). Each link goes to that port's latest
release, which carries the signed `arm64-v8a` APK:

- [cadcraft-android](https://github.com/physicistlk/cadcraft-android/releases/latest) — CadCraft 0.22.1
- [gridcraft-android](https://github.com/physicistlk/gridcraft-android/releases/latest) — GridCraft 0.20.0
- [lightcraft-android](https://github.com/physicistlk/lightcraft-android/releases/latest) — LightCraft 0.24.0
- [pdfcraft-android](https://github.com/physicistlk/pdfcraft-android/releases/latest) — PdfCraft 0.23.2
- [photocraft-android](https://github.com/physicistlk/photocraft-android/releases/latest) — PhotoCraft 0.24.6
- [vectorcraft-android](https://github.com/physicistlk/vectorcraft-android/releases/latest) — VectorCraft 0.27.0
- [wordcraft-android](https://github.com/physicistlk/wordcraft-android/releases/latest) — WordCraft 0.22.0

## Credits and licence

DeckCraft is © its authors at [`storytold/deckcraft`](https://github.com/storytold/deckcraft) and is
dual-licensed Apache-2.0 / MIT; both licence texts are kept here. The Android layer in this
repository is an unofficial modification by [@kanaaka](https://github.com/kanaaka), carrying the
same licence. Not affiliated with or endorsed by the upstream project. See
[`ATTRIBUTION.md`](ATTRIBUTION.md).


## Android 16 build (physicistlk fork)

This fork carries the Android 16 port (arm64-v8a, 16 KB page-aligned) plus the
tablet-compatibility milestones (system clipboard, open-with/share intents, flush on
suspend, back-gesture closes dialog, trackpad wheel + pen hover, stylus pressure for
PhotoCraft, PhotoCraft crash-recovery autosave).

A signed APK for the current state is attached to the
[v2026.10.30 release](https://github.com/physicistlk/deckcraft-android/releases/tag/v2026.10.30).

See the upstream `kanaaka` repository for the full port notes and verification details.

## 2026-11-27 re-port
- Upstream v0.19.1 (pinned commit 4a980c33ddf37eb64157777fcaeab6d19baa5878)
- APK: deckcraft-0.20.0-arm64-v8a-20261202.apk sha256 e401011dd95d65a9ffef0d9c6a6a6f05d63878f2bfabb3b046d71de35a26521a
