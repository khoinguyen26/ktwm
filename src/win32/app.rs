//! Startup, the hidden window and its message loop, and every way out (each restores windows):
//! the quit hotkey or the tray menu's Quit, Ctrl+C or console close, sign-out or shutdown,
//! `--exit-after`, and panics.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, MSG,
    PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassExW, SPI_SETWORKAREA,
    TranslateMessage, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_HOTKEY,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, w};

use super::alert::{self, WM_APP_ALERT, alert};
use super::bar::WM_APP_BAR_CLICK;
use super::hooks;
use super::rules_window::{self, WM_APP_RULES_CLOSE, WM_APP_RULES_CLOSED};
use super::runtime::{Flow, Runtime};
use super::tray::{self, WM_APP_TRAY};
use super::{hotkeys, place, recovery, set_dpi_awareness, set_timer, timer};
use crate::cli::RunOptions;
use crate::config;
use crate::engine::{Command, Rules};

/// Posted by the console handler (another thread): restore and quit. `WM_APP + 2` to `+ 6` are
/// [`WM_APP_ALERT`], [`WM_APP_TRAY`], [`WM_APP_RULES_CLOSED`], [`WM_APP_RULES_CLOSE`] and
/// [`WM_APP_BAR_CLICK`].
const WM_APP_QUIT: u32 = WM_APP + 1;

thread_local! {
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
    /// Set once windows are restored for quitting: messages still queued must not tile again.
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

/// The hidden window, for the console handler thread.
static WINDOW: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Set once windows are restored at exit; the console handler waits for it.
static FINISHED: AtomicBool = AtomicBool::new(false);

/// The rules to start with, from the config file at `path`. A file with errors is reported and
/// ktwm runs without rules (a typo must not leave every window untiled); a missing file means no
/// rules, unless `--config` named it (`explicit`): then ktwm stops before moving any window.
fn startup_rules(path: Option<&Path>, explicit: bool) -> Result<Rules, String> {
    let Some(path) = path else {
        eprintln!("ktwm: APPDATA is not set; no config file, so no app rules");
        return Ok(Rules::NONE);
    };
    match config::load(path) {
        Ok(Some(rules)) => {
            eprintln!("ktwm: {} from {}", config::count(&rules), path.display());
            Ok(rules)
        }
        Ok(None) if explicit => Err(format!("{}: no such config file", path.display())),
        Ok(None) => {
            eprintln!("ktwm: no config file at {}; no app rules", path.display());
            Ok(Rules::NONE)
        }
        Err(e) => {
            alert(&format!("{e}; running without app rules"));
            Ok(Rules::NONE)
        }
    }
}

/// Runs the window manager until it quits. Windows are restored on every exit path. The error
/// that stops it is printed, and in a windowless run also shown in a message box.
pub fn run(options: RunOptions) -> Result<(), String> {
    alert::set_windowless(options.windowless);
    run_until_quit(options).inspect_err(|message| alert::fatal(message))
}

fn run_until_quit(options: RunOptions) -> Result<(), String> {
    if recovery::is_running() {
        return Err(
            "ktwm is already running: Alt+Shift+Q quits it, as does Quit in its tray icon's menu"
                .into(),
        );
    }
    let config = options.config.clone().or_else(config::default_path);
    let rules = startup_rules(config.as_deref(), options.config.is_some())?;
    set_dpi_awareness();
    let window = create_window()?;

    let failed = hotkeys::register(window);
    for (binding, reason) in &failed {
        alert(&format!("could not register {binding}: {reason}"));
    }
    if failed
        .iter()
        .any(|(binding, _)| binding.command == Command::Quit)
    {
        hotkeys::unregister(window);
        destroy(window);
        return Err("the quit hotkey is taken (is ktwm already running?); not starting".into());
    }

    recover_previous_run(options.dry_run);
    let hooks = hooks::install(window)?;
    install_exit_handlers();
    tray::add(window, false);
    let runtime = Runtime::new(window, options.dry_run, rules, config);
    RUNTIME.with(|r| *r.borrow_mut() = Some(runtime));
    with_runtime(Runtime::rescan);
    let (tiled, monitors) = RUNTIME.with(|r| r.borrow().as_ref().map_or((0, 0), Runtime::summary));
    let mode = if options.dry_run {
        " (dry run: nothing moves)"
    } else {
        ""
    };
    eprintln!(
        "ktwm: tiling {tiled} windows on {monitors} monitors{mode}. Alt+Shift+Q quits and restores them."
    );
    if let Some(secs) = options.exit_after {
        set_timer(window, timer::EXIT, secs.saturating_mul(1000));
    }

    message_loop();

    // Normally quit() already restored everything; this catches a loop that ended otherwise.
    let late = place::restore_all();
    if late > 0 {
        eprintln!("ktwm: restored {late} windows");
    }
    tray::remove(window);
    drop(hooks);
    hotkeys::unregister(window);
    // Dropped outside the borrow: dropping destroys the bars, a Win32 call.
    let runtime = RUNTIME.with(|r| r.borrow_mut().take());
    drop(runtime);
    destroy(window);
    FINISHED.store(true, Ordering::SeqCst);
    Ok(())
}

/// A recovery file means the last run did not exit cleanly and may have left windows parked
/// off-screen: bring them back before tiling (or, in a dry run, say how).
fn recover_previous_run(dry_run: bool) {
    if !recovery::path().is_some_and(|path| path.exists()) {
        return;
    }
    if dry_run {
        eprintln!(
            "ktwm: the last run did not exit cleanly; `ktwm-cli recover` restores its windows"
        );
        return;
    }
    let recovered = recovery::recover();
    eprintln!(
        "ktwm: the last run did not exit cleanly; brought back {} parked and {} off-screen windows",
        recovered.from_file, recovered.off_screen
    );
}

fn create_window() -> Result<HWND, String> {
    // SAFETY: no module name: the handle of ktwm's own executable.
    let module = unsafe { GetModuleHandleW(None) }.map_err(|e| e.message())?;
    let instance = HINSTANCE::from(module);
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: w!("ktwm"),
        ..Default::default()
    };
    // SAFETY: a fully initialized class with a 'static name and procedure.
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        return Err("RegisterClassExW failed".into());
    }
    // A hidden top-level window, not a message-only one: only top-level windows receive the
    // display, work-area and end-session broadcasts.
    // SAFETY: the class registered above; static strings; never shown.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("ktwm"),
            w!("ktwm"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW failed: {}", e.message()))?;
    WINDOW.store(window.0, Ordering::SeqCst);
    alert::attach(window);
    tray::init(window);
    Ok(window)
}

fn destroy(window: HWND) {
    alert::detach();
    WINDOW.store(std::ptr::null_mut(), Ordering::SeqCst);
    // SAFETY: ktwm's own window, destroyed once on this thread.
    if let Err(err) = unsafe { DestroyWindow(window) } {
        eprintln!("ktwm: DestroyWindow failed: {}", err.message());
    }
}

fn message_loop() {
    let mut msg = MSG::default();
    loop {
        // SAFETY: fills `msg`; returns 0 on WM_QUIT and -1 on error.
        let result = unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0;
        if result == 0 || result == -1 {
            break;
        }
        // SAFETY: `msg` was just filled in by GetMessageW.
        unsafe {
            let _translated = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
}

/// Runs `f` on the runtime. Returns `None` when there is none, or when it is busy because a
/// Win32 call re-entered the window procedure; the caller then retries the message later.
fn with_runtime<T>(f: impl FnOnce(&mut Runtime) -> T) -> Option<T> {
    RUNTIME.with(|r| {
        let mut runtime = r.try_borrow_mut().ok()?;
        runtime.as_mut().map(f)
    })
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            if let Some(command) = hotkeys::command(wparam.0) {
                on_command(window, command, wparam);
            }
        }
        WM_APP_RULES_CLOSE => {
            if !rules_window::is_browsing() {
                rules_window::close(true);
            }
        }
        WM_APP_RULES_CLOSED if !QUITTING.get() => {
            if with_runtime(Runtime::rules_window_closed).is_none() {
                repost(window, msg, wparam, lparam);
            }
        }
        WM_APP_TRAY => {
            if let Some((x, y)) = tray::menu_requested(wparam, lparam) {
                // The menu runs a modal loop, so the chosen command runs afterwards, posted
                // as its hotkey: the same path, retried if the runtime is busy.
                if let Some(id) = tray::show_menu(window, x, y, paused()).and_then(hotkeys::id_of) {
                    repost(window, WM_HOTKEY, WPARAM(id), LPARAM(0));
                }
            }
        }
        WM_APP_ALERT => alert::show_pending(),
        // A label clicked on a bar: the same switch as the workspace key, on that bar's monitor.
        // Not while the rules window is open, like the workspace keys.
        WM_APP_BAR_CLICK if !QUITTING.get() && !rules_window::is_open() => {
            let (bar, number) = (
                HWND(wparam.0 as *mut _),
                u8::try_from(lparam.0).unwrap_or(u8::MAX),
            );
            if with_runtime(|rt| rt.bar_clicked(bar, number)).is_none() {
                repost(window, msg, wparam, lparam);
            }
        }
        // Explorer (re)started, or the scale changed, which sets the tray icon's size.
        _ if msg == WM_DPICHANGED || tray::is_taskbar_created(msg) => tray::add(window, paused()),
        WM_TIMER => on_timer(window, wparam.0),
        WM_DISPLAYCHANGE => set_timer(window, timer::DISPLAY, timer::DISPLAY_MS),
        WM_POWERBROADCAST if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize => {
            // Back from sleep: timers count the time asleep, so a monitor that dropped out on the
            // way down gets its grace period afresh; monitors may have changed, so re-scan.
            if with_runtime(|rt| rt.waiting_for_monitor()) == Some(true) {
                set_timer(window, timer::DETACH, timer::DETACH_MS);
            }
            set_timer(window, timer::DISPLAY, timer::DISPLAY_MS);
            // SAFETY: the default procedure answers the broadcast.
            return unsafe { DefWindowProcW(window, msg, wparam, lparam) };
        }
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            set_timer(window, timer::DISPLAY, timer::DISPLAY_MS);
        }
        WM_APP_QUIT => quit(),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION if wparam.0 != 0 => {
            // Windows is signing out or shutting down: this may be the last chance.
            place::restore_all();
        }
        _ => {
            // SAFETY: the default procedure for messages ktwm does not handle.
            return unsafe { DefWindowProcW(window, msg, wparam, lparam) };
        }
    }
    LRESULT(0)
}

/// Runs a hotkey's command (or a tray menu item's, posted as its hotkey). The rules window opens
/// and closes here, outside the runtime's borrow. While it is open, only pause and quit run:
/// both close it first (unless its Open dialog is up), so nothing behind the dim switches
/// workspace.
fn on_command(window: HWND, command: Command, wparam: WPARAM) {
    let open = rules_window::is_open();
    match command {
        Command::RulesWindow if open => {
            if !rules_window::is_browsing() {
                rules_window::close(true);
            }
            return;
        }
        Command::RulesWindow => {
            match with_runtime(Runtime::rules_window_opening) {
                Some(Some(opening)) => rules_window::open(window, opening),
                Some(None) => {}
                None => repost(window, WM_HOTKEY, wparam, LPARAM(0)),
            }
            return;
        }
        Command::Pause if open && !rules_window::is_browsing() => rules_window::close(true),
        Command::Pause | Command::Quit => {}
        _ if open => return,
        _ => {}
    }
    match with_runtime(|rt| (rt.command(command), rt.is_paused())) {
        Some((Flow::Quit, _)) => quit(),
        Some((Flow::Continue, paused)) => {
            if command == Command::Pause {
                tray::set_paused(window, paused);
            }
        }
        None => repost(window, WM_HOTKEY, wparam, LPARAM(0)),
    }
}

/// Whether ktwm is paused, for the tray icon.
fn paused() -> bool {
    with_runtime(|rt| rt.is_paused()).unwrap_or(false)
}

fn on_timer(window: HWND, id: usize) {
    // SAFETY: a timer on ktwm's own window; all of them are one-shot.
    let _already_gone = unsafe { KillTimer(Some(window), id) }.is_err();
    let ran = match id {
        timer::DEBOUNCE => with_runtime(|rt| rt.process(hooks::take_pending())),
        timer::SETTLE => with_runtime(Runtime::settle),
        timer::DISPLAY => with_runtime(Runtime::rescan),
        timer::DETACH => with_runtime(Runtime::merge_detached),
        timer::RETURN => with_runtime(Runtime::settle_returned),
        timer::EXIT => {
            eprintln!("ktwm: --exit-after reached");
            quit();
            Some(())
        }
        _ => Some(()),
    };
    if ran.is_none() {
        // The runtime was busy: try again shortly.
        set_timer(window, id, timer::DEBOUNCE_MS);
    }
}

fn repost(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) {
    // SAFETY: posts a message back to ktwm's own window.
    if let Err(err) = unsafe { PostMessageW(Some(window), msg, wparam, lparam) } {
        eprintln!("ktwm: could not retry message {msg:#x}: {}", err.message());
    }
}

/// Restores every window, then ends the message loop.
fn quit() {
    QUITTING.set(true);
    // Every rule change is saved already; its windows go with ktwm's. Left alone while its Open
    // dialog is up (the dialog's loop ends on the quit message).
    if !rules_window::is_browsing() {
        rules_window::close(false);
    }
    let restored = place::restore_all();
    eprintln!("ktwm: restored {restored} windows");
    // SAFETY: posts WM_QUIT to this thread's queue.
    unsafe { PostQuitMessage(0) };
}

fn install_exit_handlers() {
    // SAFETY: a 'static handler; it only posts a message and waits on atomics.
    if let Err(err) = unsafe { SetConsoleCtrlHandler(Some(on_console), true) } {
        eprintln!("ktwm: SetConsoleCtrlHandler failed: {}", err.message());
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let restored = place::restore_after_panic();
        eprintln!("ktwm: panicked; restored {restored} windows");
        let window = WINDOW.load(Ordering::SeqCst);
        if !window.is_null() {
            tray::remove(HWND(window));
        }
        default_hook(info);
    }));
}

/// Ctrl+C, Ctrl+Break, console close, sign-out, shutdown. Runs on a thread of its own, so it
/// never touches ktwm's state: it asks the main thread to quit, and for the events after which
/// Windows ends the process, waits (up to about 4.5 s) until the windows are restored.
unsafe extern "system" fn on_console(event: u32) -> BOOL {
    let window = WINDOW.load(Ordering::SeqCst);
    if !window.is_null() {
        // SAFETY: posting to a window owned by another thread is allowed; a stale handle fails.
        let _gone =
            unsafe { PostMessageW(Some(HWND(window)), WM_APP_QUIT, WPARAM(0), LPARAM(0)) }.is_err();
    }
    if event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT {
        let deadline = Instant::now() + Duration::from_millis(4500);
        while !FINISHED.load(Ordering::SeqCst) && Instant::now() < deadline {
            // This is the console handler's own thread, not the message loop.
            #[allow(clippy::disallowed_methods)]
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    true.into()
}
