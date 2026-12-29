//! DeckCraft on Android (arm64-v8a): the real engine and egui shell, running on winit's
//! NativeActivity backend.
//!
//! # What this crate is
//!
//! A shell around the *unmodified* DeckCraft crates — `deckcraft-engine` (the presentation model,
//! the command registry, PPTX and the media codecs) and `deckcraft-ui-egui` (the ribbon, slide
//! sorter, panes, show mode and every dialog). Nothing in those crates is patched. This crate
//! supplies only what `apps/deckcraft` would normally supply: the `craft::host::Files` service,
//! the platform installation, the recovery folder, the window options and the entry point. The
//! same shape the PhotoCraft, VectorCraft, WordCraft and GridCraft ports used.
//!
//! # Why a separate crate, and not a feature on `apps/deckcraft`
//!
//! That crate cannot build for Android as written: it carries native dialogs (`rfd`), the OS
//! clipboard (`arboard`), a control server, a CPAL audio sink and an X11 event-loop preference.
//! Verified with `cargo check -p deckcraft --target aarch64-linux-android`: `arboard` stops first,
//! with `cannot find Set in module platform` — it has no Android backend at all — and `rfd` fails
//! the same way with `the trait bound FileDialog: FilePickerDialogImpl is not satisfied`.
//!
//! `deckcraft_ui_egui::Platform` is a plain struct of services and the runtime install spec, so the
//! fix is not to patch the app but to build a platform that supplies what it can and omits the rest.
//! Its `ui-egui` is Android-clean: `cargo check -p deckcraft-ui-egui
//! --target aarch64-linux-android` passes with no changes.
//!
//! # Which half of the seam this shell fills
//!
//! DeckCraft 0.21 reaches every file dialog through the host's [`craft::host::Files`] service
//! (`Platform::host`), with a ticket returned at once and the answer taken on a later frame. On
//! the desktop that service wraps `rfd::FileDialog`, which has no Android backend. This shell
//! supplies its own implementation (`src/files.rs`) over the in-app picker:
//!
//! - **Open / Insert picture / audio / video** — [`Files::pick`](craft::host::Files::pick) opens
//!   the picker and answers `Picked::Paths`, which the app reads through [`Files::read`].
//! - **Save As / Export** — the same pick answers `Picked::Saved { path, .. }`, after which the
//!   app writes the bytes through [`Files::write`] so the presentation records the path it was
//!   saved to, the title bar follows, and closing stops prompting. A `Picked::Downloaded` answer
//!   would leave the document untitled, so `browser_saves` is deliberately `false`.
//! - **Settings** — `Platform::settings` points the framework's `SettingsStore` at the app's own
//!   data directory; `config.toml` is saved by the app's own frame loop.
//!
//! # Feature notes
//!
//! - `android-native-activity` **must** be on. Without a backend feature, `android-activity` is
//!   pulled with no backend and the build fails with `file not found for module activity_impl`
//!   plus `Either "game-activity" or "native-activity" must be enabled as features`.
//! - `accesskit` **must** be off, and here it is unreachable: `ui-egui` has no eframe dependency at
//!   all, so this crate is the only eframe user in the graph and never asks for it.
//! - `NativeOptions::android_app` must be `Some(..)`: eframe hands it to
//!   `EventLoopBuilderExtAndroid::with_android_app` and returns an error without it.
//!
//! # What Android cannot do yet
//!
//! Honest gaps, not oversights:
//!
//! - **No audio.** `Platform::audio_out` stays `None` (`cpal` has no Android backend here), so
//!   inserted audio and the sound in a deck's own video play silently — the same quiet the desktop
//!   gives under `DECKCRAFT_NO_AUDIO`. Everything else about media works: the codecs are pure
//!   Rust and the frames are drawn by the engine.
//! - **Text clipboard only.** The JNI clipboard (`src/clipboard.rs`) carries plain text; pictures
//!   and HTML on the clipboard are still out of reach (`ClipData` carries them, but this port does
//!   not negotiate those formats yet).
//! - **No stylus pressure or tilt.** A pen degrades to ordinary touch.
//! - **No system title bar.** `integrated_titlebar` is left off (the desktop leaves it to macOS),
//!   so the app keeps its own title bar and ribbon, fullscreen.
//!
//! The presentation model, the renderer, the PPTX/PDF writers and the codecs are platform-neutral
//! and unaffected, and the fonts are embedded, so text works with no system font folder.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use craft::host::target::ShellInfo;
use craft::host::{AppInfo, Host};
use craft::settings::Location;
use craft::ui::runtime::InstallSpec;
use craft::ui::shell::embed;
use craft::window::policy::Frame;
use craft::window::system::SystemWindows;
use deckcraft_engine::Session;
use deckcraft_ui_egui::{Platform, SlideApp};

mod clipboard;
mod file_picker;
mod files;
mod intents;
mod modifiers;
mod touch_scroll;

/// The app's private data directory, captured in `android_main` before any service closure runs:
/// `<internal storage>/Android/data/ai.storyteller.deckcraft/files`.
///
/// `internal_data_path()` needs no runtime permission — it is the app's own sandbox — which is
/// why the settings store, the AutoRecover folder and the log land here rather than in shared
/// storage.
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The platform DeckCraft's `SlideApp::new` takes: the runtime install spec, the host's file
/// service, the settings store location and the parts Android has no equivalent for.
fn android_platform(data_dir: &Path) -> Platform {
    let install = InstallSpec::new(ShellInfo::default(), Arc::new(SystemWindows)).app_id("ai.storyteller.deckcraft");
    let host = Host::builder(AppInfo { id: "deckcraft", name: "DeckCraft", version: env!("CARGO_PKG_VERSION") })
        .files(Arc::new(files::AndroidFiles::new()))
        .i18n(deckcraft_ui_egui::i18n::host_i18n())
        .build();
    Platform {
        install,
        host,
        settings: Location::Dir(data_dir.to_path_buf()),
        intake: None,
        audio_out: None,
        control: None,
        frame: Frame::Native,
        at_exit: None,
    }
}

/// A minimal file logger, so a sideloaded APK leaves a readable trace.
///
/// `logcat` is only reachable over adb; a file in the app's own data directory can be pulled with
/// any file manager, which is what a sideloaded build needs.
struct FileLogger {
    sink: std::sync::Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if let Ok(mut guard) = self.sink.lock() {
            if let Some(f) = guard.as_mut() {
                use std::io::Write;
                let _ = writeln!(f, "[{}] {} {}", record.level(), record.target(), record.args());
            }
        }
    }
    fn flush(&self) {}
}

static LOGGER: OnceLock<FileLogger> = OnceLock::new();

fn init_logging(dir: &Path) {
    let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("deckcraft.log")) else {
        return;
    };
    let logger = LOGGER.get_or_init(|| FileLogger { sink: std::sync::Mutex::new(None) });
    if let Ok(mut guard) = logger.sink.lock() {
        *guard = Some(file);
    }
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// The Android entry point.
///
/// `android-activity` spawns a dedicated thread for this and calls it with the activity handle.
/// `#[unsafe(no_mangle)]` with the Rust ABI is the required shape (edition 2024 requires the
/// `unsafe(..)` wrapper around `no_mangle`), and it is the symbol the injected NativeActivity
/// looks for.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let data_dir = app.internal_data_path().unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = DATA_DIR.set(data_dir.clone());
    // The system clipboard goes through the same Activity handle as the rest of the
    // platform (see `clipboard`).
    clipboard::install(&app);
    intents::install(&app);
    init_logging(&data_dir);
    log::info!("DeckCraft {} starting on Android; data dir {}", env!("CARGO_PKG_VERSION"), data_dir.display());
    // The app's external files directory: always readable and writable with no permission, so the
    // picker offers it as a root and Save suggests it first (see `file_picker`).
    if let Some(ext) = app.external_data_path() {
        let _ = std::fs::create_dir_all(&ext);
        let _ = file_picker::EXT_DIR.set(ext);
    }
    // Fonts: a folder the user can drop a font file into over USB, pointed at where this app's font
    // scan looks (see `file_picker::register_fonts`).
    file_picker::register_fonts();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("DeckCraft").with_app_id("ai.storyteller.deckcraft"),
        // Required on Android: eframe hands this to
        // `EventLoopBuilderExtAndroid::with_android_app` and errors without it.
        android_app: Some(app),
        ..Default::default()
    };

    let result = eframe::run_native(
        "DeckCraft",
        options,
        Box::new(|cc| {
            // `SlideApp::new` installs the craft-ui runtime, fonts, host services and saved
            // settings on this context, exactly as the desktop shell's `app_creator` does.
            let mut app = SlideApp::new(&cc.egui_ctx, android_platform(&data_dir)).map_err(|error| std::io::Error::other(error.to_string()))?;
            // AutoRecover: unsaved presentations are written here periodically and offered back
            // after a crash, so the folder has to be somewhere the app can always write — the same
            // reason the desktop gives it a per-user folder.
            if let Some(dir) = DATA_DIR.get().map(|d| d.join("Recovery")) {
                let _ = std::fs::create_dir_all(&dir);
                app.session.recovery_dir = Some(dir);
                if let Ok(v) = app.session.execute("file.recovery.open", &serde_json::json!({}))
                    && let Some(n) = v.get("opened").and_then(|o| o.as_array()).map(Vec::len).filter(|n| *n > 0)
                {
                    app.set_status(format!("Recovered {n} unsaved presentation{} from the last session", if n == 1 { "" } else { "s" }));
                }
            }
            // The macOS switch that leaves room for the traffic lights inside the app's own title
            // bar; on Android nothing draws them, so it stays off (as on Windows and Linux).
            app.integrated_titlebar = false;
            if let Some(rs) = &cc.wgpu_render_state {
                let info = rs.adapter.get_info();
                log::info!("wgpu adapter: {info:?}");
            } else {
                log::warn!("no wgpu render state");
            }
            Ok(Box::new(Shell {
                inner: app,
                modifiers: modifiers::Tracked::default(),
                touch: touch_scroll::TouchScroll::default(),
                pending_launch: intents::launch(),
            }))
        }),
    );

    match result {
        Ok(()) => log::info!("DeckCraft exited normally"),
        Err(e) => log::error!("DeckCraft stopped: {e}"),
    }
}

/// Wraps the real app so the platform can act on the frame around it: the picker and the input the
/// Android backend does not report.
///
/// The same shape as the desktop shell (`apps/deckcraft/src/main.rs`) and the web build:
/// `SlideApp` stays untouched and the platform-specific layer hangs off the outside. Every method
/// is forwarded, so the app sees no difference.
struct Shell {
    inner: SlideApp,
    /// Modifier keys, tracked here because the platform never reports them: winit's Android
    /// backend sends no `ModifiersChanged` at all, which is why Shift+click and every Ctrl
    /// shortcut are dead without this (see `modifiers`).
    modifiers: modifiers::Tracked,
    /// Two-finger scrolling, translated from touches into wheel events (see [`touch_scroll`]).
    touch: touch_scroll::TouchScroll,
    pending_launch: Option<intents::LaunchIntent>,
}

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(launch) = self.pending_launch.take() {
            match launch {
                intents::LaunchIntent::OpenFile(path) => { let _ = self.inner.open_path(path.to_string_lossy().as_ref()); }
                intents::LaunchIntent::ImportText(text) => {
                    let path = std::env::temp_dir().join("shared.txt");
                    if std::fs::write(&path, text).is_ok() { let _ = self.inner.open_path(path.to_string_lossy().as_ref()); }
                }
            }
        }
        self.inner.logic(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        for event in &mut raw.events {
            if let egui::Event::Key { key, .. } = event
                && *key == egui::Key::BrowserBack
            {
                *key = egui::Key::Escape;
            }
        }
        // Before the app, so the frame it sees already has the modifiers a desktop backend would
        // have reported (see `modifiers`).
        let modifiers = self.modifiers.apply(raw);
        // Then the touches: winit's Android backend has no mouse and so sends no wheel events at
        // all, which is why nothing scrolled. A two-finger drag becomes one here (see
        // `touch_scroll`).
        self.touch.apply(raw, modifiers);
        // Then the clipboard keys: egui-winit could not turn them into Copy/Cut/Paste
        // because the backend never reports Modifiers, so they are still ordinary key
        // presses here (see `clipboard::shortcuts`).
        clipboard::shortcuts(raw);
        // `SlideApp::raw_input_hook` calls `embed::before_input` for the frame's root values
        // (theme mode, interface scale), as the desktop and browser shells do.
        self.inner.raw_input_hook(ctx, raw);
        // Android gives no ending to a process swiped from Recents, so a lost focus is the last
        // safe moment to flush the settings store to `config.toml`.
        if raw.viewports.values().any(|v| v.focused == Some(false)) {
            self.inner.leave();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(not(target_arch = "wasm32"))]
        embed::before_ui(ui.ctx(), frame);
        self.inner.ui(ui);
        // After the app, so the picker and the clipboard publish float above the slide.
        file_picker::draw(ui.ctx());
        clipboard::publish(ui.ctx());
    }

    fn on_exit(&mut self) {
        self.inner.leave();
    }
}

#[cfg(test)]
mod tests {
    /// The vendored winit is what lets a mouse or a trackpad scroll an Android build at all.
    /// Upstream's Android backend drops `MotionAction::Scroll` and `HoverMove` (they fall into
    /// `_ => None // TODO mouse events`), so a dependency bump that resolves winit from crates.io
    /// again would silently take the wheel away: re-apply the patch, or drop the copy once a winit
    /// 0.30 release has it (vendor/README.md).
    #[test]
    fn winit_carries_the_android_scroll_and_hover_patch() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
        let winit = lock.split("[[package]]").find(|p| p.contains("\nname = \"winit\"\n")).expect("winit is in Cargo.lock");
        assert!(!winit.contains("\nsource = "), "winit must resolve to vendor/winit, not:{winit}");

        let android = std::fs::read_to_string(root.join("vendor/winit/src/platform_impl/android/mod.rs")).unwrap();
        let scroll = "MotionAction::Scroll => {";
        let hover = "MotionAction::HoverMove => {";
        assert!(android.contains(scroll), "vendor/winit lost its {scroll} patch");
        assert!(android.contains(hover), "vendor/winit lost its {hover} patch");
        assert!(android.contains("event::WindowEvent::MouseWheel"), "the scroll patch must emit a wheel event");
        assert!(android.contains("event::WindowEvent::CursorMoved { device_id, position }"), "and must set the pointer position, or an app that only scrolls when hovered ignores it");
        assert!(android.contains("event::WindowEvent::CursorMoved"), "the hover patch must move the pointer");
    }
}
