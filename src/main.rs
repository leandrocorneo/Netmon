#![windows_subsystem = "windows"]

mod config;
mod i18n;
mod monitor;
mod probe;
mod report;
mod settings;
mod speed;
mod store;
mod tray;
#[allow(dead_code)]
mod ui;
mod util;

use std::cell::RefCell;
use std::path::Path;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetWindowThreadProcessId, IsDialogMessageW, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, TrackPopupMenu,
    TranslateMessage, HMENU, MB_ICONINFORMATION, MB_OK, MF_CHECKED, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, SW_SHOWNORMAL, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE,
    WM_CONTEXTMENU, WM_ENDSESSION, WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_OVERLAPPED,
};

use config::Config;
use i18n::tr;
use monitor::{Health, WM_NET};
use tray::{Tray, WM_TRAY};
use util::{fmt_duration, fmt_hm, now_unix, wide};

const APP_NAME: &str = "netmon";
const MAIN_CLASS: &str = "netmon_main";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const TIMER_ID: usize = 1;

const ID_SPEED: u32 = 100;
const ID_REPORT: u32 = 101;
const ID_DATA: u32 = 102;
const ID_PAUSE: u32 = 200;
const ID_AUTOSTART: u32 = 201;
const ID_EDIT_CFG: u32 = 202;
const ID_EXIT: u32 = 999;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static WORKER_DONE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

struct App {
    tray: Tray,
    cfg_path: PathBuf,
    cfg_mtime: Option<SystemTime>,
    last_tip: String,
}

impl App {
    fn status_line(s: &monitor::State) -> String {
        match s.health {
            Health::Starting => tr("Iniciando…", "Starting…").into(),
            Health::Paused => tr("Monitoramento pausado", "Monitoring paused").into(),
            Health::Down => {
                let took = fmt_duration(now_unix() - s.down_since.unwrap_or_else(now_unix));
                let cause = monitor::diag_text(&s.diag);
                if i18n::pt() {
                    format!("SEM INTERNET há {took} – {cause}")
                } else {
                    format!("NO INTERNET for {took} – {cause}")
                }
            }
            Health::Degraded => format!("{}: {}", tr("Atenção", "Warning"), s.reason),
            Health::Ok => tr("Internet OK", "Internet OK").into(),
        }
    }

    fn tip(s: &monitor::State) -> String {
        let mut t = format!("netmon: {}", Self::status_line(s));
        if s.health != Health::Down && s.health != Health::Paused {
            if let Some(ms) = s.net_ms {
                t += &format!(
                    "\nPing {ms:.0} ms · {} {:.0}%",
                    tr("perda", "loss"),
                    s.loss_pct
                );
            }
        }
        if s.speed_running {
            t += tr("\nTestando velocidade…", "\nTesting speed…");
        } else if let Some((ts, d, u)) = s.last_speed {
            let up = u.map(|u| format!(" {u:.0}↑")).unwrap_or_default();
            t += &format!("\n{d:.0}↓{up} Mbps {} {}", tr("às", "at"), fmt_hm(ts));
        }
        t
    }

    fn refresh(&mut self) {
        let s = monitor::snapshot();
        let tip = Self::tip(&s);
        if tip != self.last_tip {
            self.tray.update(s.health, &tip);
            self.last_tip = tip;
        }
        let notices: Vec<monitor::Notice> = monitor::NOTICES
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        if let Some(last) = notices.last() {
            self.tray.notify(&last.title, &last.msg, last.warning);
        }
    }

    fn check_config(&mut self) {
        let mt = std::fs::metadata(&self.cfg_path)
            .and_then(|m| m.modified())
            .ok();
        if mt == self.cfg_mtime {
            return;
        }
        self.cfg_mtime = mt;
        match config::load(&self.cfg_path) {
            Ok(c) => {
                i18n::set(&c.general.language);
                config::set_current(c);
            }
            Err(e) => self.tray.notify(
                tr(
                    "Erro no config.toml (mantendo o anterior)",
                    "Error in config.toml (keeping the previous settings)",
                ),
                &e,
                true,
            ),
        }
    }

    unsafe fn build_menu(&self) -> HMENU {
        let s = monitor::snapshot();
        let add = |m: HMENU, flags: u32, id: u32, text: &str| {
            let w = wide(text);
            AppendMenuW(m, MF_STRING | flags, id as usize, w.as_ptr());
        };
        let sep = |m: HMENU| {
            AppendMenuW(m, MF_SEPARATOR, 0, null());
        };
        let m = CreatePopupMenu();
        add(m, MF_GRAYED, 0, &Self::status_line(&s));
        if let Some(ms) = s.net_ms {
            add(
                m,
                MF_GRAYED,
                0,
                &format!(
                    "Ping {ms:.0} ms · {} {:.0}%",
                    tr("perda", "loss"),
                    s.loss_pct
                ),
            );
        }
        sep(m);
        if s.speed_running {
            add(
                m,
                MF_GRAYED,
                0,
                tr("Testando velocidade…", "Testing speed…"),
            );
        } else {
            add(
                m,
                0,
                ID_SPEED,
                tr("Testar velocidade agora", "Run speed test now"),
            );
        }
        add(m, 0, ID_REPORT, tr("Abrir relatório", "Open report"));
        add(
            m,
            0,
            ID_DATA,
            tr("Abrir pasta de dados", "Open data folder"),
        );
        sep(m);
        let paused = monitor::PAUSED.load(Ordering::Relaxed);
        add(
            m,
            if paused { MF_CHECKED } else { 0 },
            ID_PAUSE,
            tr("Pausar monitoramento", "Pause monitoring"),
        );
        add(
            m,
            if autostart_enabled() { MF_CHECKED } else { 0 },
            ID_AUTOSTART,
            tr("Iniciar com o Windows", "Start with Windows"),
        );
        add(m, 0, ID_EDIT_CFG, tr("Configurações…", "Settings…"));
        sep(m);
        add(m, 0, ID_EXIT, tr("Sair", "Exit"));
        m
    }

    fn on_command(&mut self, cmd: u32) {
        match cmd {
            ID_SPEED => {
                monitor::SPEED_NOW.store(true, Ordering::Relaxed);
                self.tray.notify(
                    tr("Teste de velocidade", "Speed test"),
                    tr(
                        "Testando… leva uns 15 segundos.",
                        "Testing… it takes about 15 seconds.",
                    ),
                    false,
                );
            }
            ID_REPORT => match report::generate() {
                Ok(p) => open(&p.display().to_string()),
                Err(e) => self.tray.notify(
                    tr(
                        "Não foi possível gerar o relatório",
                        "Could not create the report",
                    ),
                    &e,
                    true,
                ),
            },
            ID_DATA => {
                let _ = std::fs::create_dir_all(config::data_dir());
                open(&config::data_dir().display().to_string());
            }
            ID_PAUSE => {
                let p = !monitor::PAUSED.load(Ordering::Relaxed);
                monitor::PAUSED.store(p, Ordering::Relaxed);
            }
            ID_AUTOSTART => set_autostart(!autostart_enabled()),
            ID_EDIT_CFG => unsafe {
                let h = monitor::MAIN_HWND.load(Ordering::Relaxed) as HWND;
                PostMessageW(h, settings::WM_OPEN_SETTINGS, 0, 0);
            },
            ID_EXIT => unsafe { PostQuitMessage(0) },
            _ => {}
        }
    }
}

fn open(file: &str) {
    let f = wide(file);
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            f.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

fn settings_saved(path: &Path) {
    let mt = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    with_app(|a| {
        if a.cfg_path == path {
            a.cfg_mtime = mt;
        }
        a.tray.notify(
            tr("Configurações salvas", "Settings saved"),
            tr(
                "As mudanças já estão valendo.",
                "The changes are already in effect.",
            ),
            false,
        );
    });
}

unsafe fn signal_running_instance() -> bool {
    let class = wide(MAIN_CLASS);
    let h = FindWindowW(class.as_ptr(), null());
    if h.is_null() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    if pid != 0 {
        AllowSetForegroundWindow(pid);
    }
    PostMessageW(h, settings::WM_OPEN_SETTINGS, 0, 0) != 0
}

fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

fn autostart_enabled() -> bool {
    let key = wide(RUN_KEY);
    let name = wide(APP_NAME);
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

fn set_autostart(on: bool) {
    let key = wide(RUN_KEY);
    let name = wide(APP_NAME);
    unsafe {
        if on {
            let v = wide(&format!("\"{}\"", exe_path()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                v.as_ptr() as *const _,
                (v.len() * 2) as u32,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

unsafe fn single_instance() -> Option<HANDLE> {
    let name = wide("Local\\netmon-single-instance");
    let h = CreateMutexW(null(), 0, name.as_ptr());
    if h.is_null() {
        return None;
    }
    if GetLastError() == ERROR_ALREADY_EXISTS {
        CloseHandle(h);
        return None;
    }
    Some(h)
}

unsafe fn show_menu(hwnd: HWND) {
    let Some(menu) = with_app(|a| a.build_menu()) else {
        return;
    };
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if cmd > 0 {
        with_app(|a| a.on_command(cmd as u32));
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with_app(|a| {
                a.check_config();
                a.refresh();
            });
            0
        }
        WM_NET => {
            with_app(|a| a.refresh());
            0
        }
        settings::WM_OPEN_SETTINGS => {
            settings::open();
            0
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_TRAY => {
            match (lp as u32) & 0xFFFF {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                WM_LBUTTONDBLCLK => {
                    with_app(|a| a.on_command(ID_REPORT));
                }
                _ => {}
            }
            0
        }
        WM_ENDSESSION => {
            if wp != 0 {
                stop_worker();
            }
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with_app(|a| {
                let tip = App::tip(&monitor::snapshot());
                a.tray.add(&tip);
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn stop_worker() {
    monitor::STOP.store(true, Ordering::Relaxed);
    let t = Instant::now();
    while !WORKER_DONE.load(Ordering::Relaxed) && t.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn main() {
    unsafe {
        store::migrate_legacy();
        if std::env::args().any(|a| a == "--report" || a == "--relatorio") {
            if let Ok(c) = config::load(&config::config_path()) {
                i18n::set(&c.general.language);
                config::set_current(c);
            }
            if let Ok(p) = report::generate() {
                open(&p.display().to_string());
            }
            return;
        }
        let Some(mutex) = single_instance() else {
            if signal_running_instance() {
                return;
            }
            let t = wide(tr(
                "O netmon já está rodando: procure o ícone na bandeja do sistema (perto do relógio).",
                "netmon is already running: look for its icon in the notification area (next to the clock).",
            ));
            let c = wide(APP_NAME);
            MessageBoxW(
                null_mut(),
                t.as_ptr(),
                c.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            return;
        };

        ui::init_common_controls();

        let cfg_path = config::config_path();
        let (cfg, startup_error) = match config::load(&cfg_path) {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        i18n::set(&cfg.general.language);
        config::set_current(cfg);
        let cfg_mtime = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();

        let hinst = GetModuleHandleW(null());
        let class = wide(MAIN_CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(main_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassExW(&wc);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );
        let title = wide(APP_NAME);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        monitor::MAIN_HWND.store(hwnd as isize, Ordering::Relaxed);

        let tray = Tray::new(hwnd);
        tray.add(tr("netmon: iniciando…", "netmon: starting…"));
        if let Some(e) = startup_error {
            tray.notify(
                tr(
                    "Erro no config.toml – usando o padrão",
                    "Error in config.toml – using defaults",
                ),
                &e,
                true,
            );
        }
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                tray,
                cfg_path,
                cfg_mtime,
                last_tip: String::new(),
            })
        });

        let worker = std::thread::Builder::new()
            .name("monitor".into())
            .stack_size(256 * 1024)
            .spawn(|| {
                monitor::run();
                WORKER_DONE.store(true, Ordering::Relaxed);
            });
        if worker.is_err() {
            WORKER_DONE.store(true, Ordering::Relaxed);
        }

        SetTimer(hwnd, TIMER_ID, 2000, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let dlg = settings::hwnd();
            if !dlg.is_null() && IsDialogMessageW(dlg, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        stop_worker();
        APP.with(|a| a.borrow_mut().take());
        CloseHandle(mutex);
    }
}
