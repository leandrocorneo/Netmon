use std::cell::RefCell;
use std::net::Ipv4Addr;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{SetTextColor, HDC};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetNextDlgTabItem, IsChild, IsIconic, MessageBoxW, PostMessageW,
    SetForegroundWindow, ShowWindow, IDYES, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_YESNO,
    SW_RESTORE, SW_SHOW, WM_ACTIVATE, WM_APP,
};

use crate::config::{self, Config};
use crate::i18n::{self, tr};
use crate::ui::{self, Form};
use crate::util::wide;

pub const WM_OPEN_SETTINGS: u32 = WM_APP + 5;

const CLASS: &str = "netmon_settings";

const EVERY: [u32; 7] = [30, 60, 120, 180, 360, 720, 1440];

static HWND_OPEN: AtomicIsize = AtomicIsize::new(0);
static FOCUS: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

pub fn hwnd() -> HWND {
    HWND_OPEN.load(Ordering::Relaxed) as HWND
}

fn with<R>(f: impl FnOnce(&mut Settings) -> R) -> Option<R> {
    SETTINGS.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

struct Settings {
    form: Form,
    prev: Config,
    every: Vec<u32>,
    ping: u16,
    targets: u16,
    latency: u16,
    loss: u16,
    outage: u16,
    auto: u16,
    every_lbl: u16,
    every_cb: u16,
    plan: u16,
    pct: u16,
    pct_hint: u16,
    cable: u16,
    fullscreen: u16,
    dl: u16,
    ul: u16,
    conns: u16,
    mb_hint: u16,
    notify: u16,
    autostart: u16,
    months: u16,
    language: u16,
    restore: u16,
}

const W: i32 = 520;
const GX: i32 = 16;
const GW: i32 = W - 2 * GX;
const LX: i32 = 32;
const LW: i32 = CX - LX - 8;
const CX: i32 = 252;
const RIGHT: i32 = GX + GW - 16;
const NW: i32 = 72;
const UX: i32 = CX + NW + 8;
const UW: i32 = RIGHT - UX;
const ROW: i32 = 32;
const CROW: i32 = 26;
const GTOP: i32 = 26;
const GBOT: i32 = 14;
const GGAP: i32 = 12;

fn every_label(m: u32) -> String {
    if m.is_multiple_of(60) {
        format!("{} h", m / 60)
    } else {
        format!("{m} min")
    }
}

fn round(v: f32) -> i32 {
    v.round() as i32
}

impl Settings {
    fn build(c: &Config, autostart: bool) -> Option<Settings> {
        let m = &c.monitor;
        let s = &c.speedtest;
        let g = &c.general;

        let g1 = GTOP + 4 * ROW + 24 + GBOT;
        let g2 = GTOP + CROW + 3 * ROW + 2 * CROW + 2 * ROW + 20 + GBOT;
        let g3 = GTOP + 2 * CROW + ROW + 24 + GBOT;
        let h = 12 + g1 + GGAP + g2 + GGAP + g3 + 14 + 26 + 14;

        let mut f = Form::create(
            CLASS,
            tr("netmon – Configurações", "netmon – Settings"),
            W,
            h,
            proc_,
        )?;
        let mut y = 12;

        f.group(tr("Monitoramento", "Monitoring"), GX, y, GW, g1);
        let mut r = y + GTOP;
        f.label(tr("Ping a cada", "Ping every"), LX, r, LW);
        let ping = f.number(m.ping_interval_secs as i32, 2, 60, CX, r, NW);
        f.label(tr("segundos", "seconds"), UX, r, UW);
        r += ROW;
        f.label(tr("Alvos na internet", "Internet targets"), LX, r, LW);
        let targets = f.edit(&m.targets.join(", "), CX, r, RIGHT - CX);
        r += ROW;
        f.label(
            tr(
                "Ícone amarelo se a latência passar de",
                "Yellow icon if latency goes above",
            ),
            LX,
            r,
            LW,
        );
        let latency = f.number(round(m.high_latency_ms), 1, 5000, CX, r, NW);
        f.label("ms", UX, r, UW);
        r += ROW;
        f.label(
            tr(
                "… ou se a perda de pacotes passar de",
                "… or if packet loss goes above",
            ),
            LX,
            r,
            LW,
        );
        let loss = f.number(round(m.loss_warn_pct), 0, 100, CX, r, NW);
        f.label("%", UX, r, UW);
        r += ROW;
        f.label(
            tr("Considerar queda após", "Count as down after"),
            LX,
            r,
            LW,
        );
        let outage = f.number(m.outage_after_failures as i32, 1, 60, CX, r, NW);
        f.label(tr("pings sem resposta", "unanswered pings"), UX, r, UW);
        y += g1 + GGAP;

        f.group(tr("Teste de velocidade", "Speed test"), GX, y, GW, g2);
        let mut r = y + GTOP;
        let auto = f.check(
            tr(
                "Testar a velocidade automaticamente",
                "Test the speed automatically",
            ),
            s.enabled,
            LX,
            r,
            RIGHT - LX,
        );
        r += CROW;
        let every_lbl = f.label(tr("Testar a cada", "Test every"), LX, r, LW);
        let every_cb = f.combo(&[], 0, false, CX, r, 104);
        r += ROW;
        f.label(tr("Velocidade do plano", "Plan speed"), LX, r, LW);
        let plan = f.number(round(s.plan_mbps), 0, 100_000, CX, r, NW);
        f.label(
            tr("Mbps  (0 = sem plano)", "Mbps  (0 = not set)"),
            UX,
            r,
            UW,
        );
        r += ROW;
        f.label(
            tr("Avisar se ficar abaixo de", "Alert if it drops below"),
            LX,
            r,
            LW,
        );
        let pct = f.number(round(s.alert_below_pct), 0, 100, CX, r, NW);
        f.label(tr("% do plano", "% of plan"), UX, r, 64);
        let pct_hint = f.label("", UX + 66, r, UW - 66);
        r += ROW;
        let cable = f.check(
            tr(
                "Só avisar quando estiver no cabo",
                "Only alert on a wired connection",
            ),
            s.alert_only_on_cable,
            LX,
            r,
            RIGHT - LX,
        );
        r += CROW;
        let fullscreen = f.check(
            tr(
                "Adiar o teste se houver jogo em tela cheia",
                "Postpone the test while a game runs in full screen",
            ),
            s.skip_when_fullscreen,
            LX,
            r,
            RIGHT - LX,
        );
        r += CROW;
        f.label(tr("Duração do teste", "Test duration"), LX, r, LW);
        let dl = f.number(s.download_secs as i32, 2, 30, CX, r, 52);
        f.label(tr("s download", "s download"), CX + 56, r, 66);
        let ul = f.number(s.upload_secs as i32, 0, 30, CX + 124, r, 52);
        f.label(tr("s upload", "s upload"), CX + 180, r, RIGHT - CX - 180);
        r += ROW;
        f.label(
            tr("Conexões simultâneas", "Parallel connections"),
            LX,
            r,
            LW,
        );
        let conns = f.number(s.connections as i32, 1, 16, CX, r, NW);
        r += ROW;
        let mb_hint = f.label("", LX, r - 4, RIGHT - LX);
        y += g2 + GGAP;

        f.group(tr("Geral", "General"), GX, y, GW, g3);
        let mut r = y + GTOP;
        let notify = f.check(
            tr(
                "Avisar quando a internet cair e voltar",
                "Notify when the connection drops and comes back",
            ),
            g.notify_outages,
            LX,
            r,
            RIGHT - LX,
        );
        r += CROW;
        let autostart_id = f.check(
            tr("Iniciar com o Windows", "Start with Windows"),
            autostart,
            LX,
            r,
            RIGHT - LX,
        );
        r += CROW;
        f.label(tr("Guardar histórico por", "Keep history for"), LX, r, LW);
        let months = f.number(g.keep_months as i32, 1, 120, CX, r, NW);
        f.label(tr("meses", "months"), UX, r, UW);
        r += ROW;
        f.label(tr("Idioma", "Language"), LX, r, LW);
        let language = f.combo(
            &i18n::choices(),
            i18n::choice_index(&g.language),
            false,
            CX,
            r,
            160,
        );
        y += g3 + 14;

        let restore = f.button(
            None,
            tr("Restaurar padrão", "Restore defaults"),
            false,
            GX,
            y,
            128,
        );
        f.button(
            Some(ui::IDOK),
            tr("Salvar", "Save"),
            true,
            W - GX - 2 * 92 - 8,
            y,
            92,
        );
        f.button(
            Some(ui::IDCANCEL),
            tr("Cancelar", "Cancel"),
            false,
            W - GX - 92,
            y,
            92,
        );

        let mut st = Settings {
            form: f,
            prev: c.clone(),
            every: Vec::new(),
            ping,
            targets,
            latency,
            loss,
            outage,
            auto,
            every_lbl,
            every_cb,
            plan,
            pct,
            pct_hint,
            cable,
            fullscreen,
            dl,
            ul,
            conns,
            mb_hint,
            notify,
            autostart: autostart_id,
            months,
            language,
            restore,
        };
        st.set_every(s.every_minutes);
        st.sync();
        Some(st)
    }

    fn set_every(&mut self, minutes: u32) {
        let mut v = EVERY.to_vec();
        if !v.contains(&minutes) {
            v.push(minutes);
            v.sort_unstable();
        }
        let items: Vec<String> = v.iter().map(|&m| every_label(m)).collect();
        let sel = v.iter().position(|&m| m == minutes).unwrap_or(0);
        self.form.set_items(self.every_cb, &items, sel);
        self.every = v;
    }

    fn fill(&mut self, c: &Config) {
        let (m, s, g) = (&c.monitor, &c.speedtest, &c.general);
        let f = &self.form;
        f.set_number(self.ping, m.ping_interval_secs as i32);
        f.set_text(self.targets, &m.targets.join(", "));
        f.set_number(self.latency, round(m.high_latency_ms));
        f.set_number(self.loss, round(m.loss_warn_pct));
        f.set_number(self.outage, m.outage_after_failures as i32);
        f.set_check(self.auto, s.enabled);
        f.set_number(self.plan, round(s.plan_mbps));
        f.set_number(self.pct, round(s.alert_below_pct));
        f.set_check(self.cable, s.alert_only_on_cable);
        f.set_check(self.fullscreen, s.skip_when_fullscreen);
        f.set_number(self.dl, s.download_secs as i32);
        f.set_number(self.ul, s.upload_secs as i32);
        f.set_number(self.conns, s.connections as i32);
        f.set_check(self.notify, g.notify_outages);
        f.set_number(self.months, g.keep_months as i32);
        f.set_combo_sel(self.language, i18n::choice_index(&g.language));
        self.set_every(s.every_minutes);
        self.sync();
    }

    fn sync(&self) {
        let f = &self.form;
        let on = f.checked(self.auto);
        f.enable(self.every_cb, on);
        f.enable(self.every_lbl, on);
        let st = &self.read().speedtest;
        let alert = st.plan_mbps * st.alert_below_pct / 100.0;
        let pct_hint = if st.plan_mbps > 0.0 {
            format!("(= {} Mbps)", alert.round())
        } else {
            tr("(alerta desligado)", "(alert off)").into()
        };
        f.set_text(self.pct_hint, &pct_hint);
        let mb_hint = match (st.estimated_mb(), i18n::pt()) {
            (Some(mb), true) => format!("Cada teste usa cerca de {mb} MB de dados."),
            (Some(mb), false) => format!("Each test uses about {mb} MB of data."),
            (None, _) => tr(
                "O consumo de cada teste depende da velocidade da conexão.",
                "The data used by each test depends on the connection speed.",
            )
            .into(),
        };
        f.set_text(self.mb_hint, &mb_hint);
    }

    fn read(&self) -> Config {
        let f = &self.form;
        let p = &self.prev;
        let int = |id: u16, cur: u32| -> u32 {
            f.number_value(id)
                .filter(|v| *v >= 0)
                .map_or(cur, |v| v as u32)
        };
        let real = |id: u16, cur: f32| -> f32 {
            match f.number_value(id) {
                Some(v) if v >= 0 && v != round(cur) => v as f32,
                _ => cur,
            }
        };
        let mut c = p.clone();

        let m = &mut c.monitor;
        m.ping_interval_secs = int(self.ping, p.monitor.ping_interval_secs);
        let mut ips: Vec<String> = Vec::new();
        for t in f.text(self.targets).split([',', ';', ' ', '\t']) {
            if let Ok(ip) = t.trim().parse::<Ipv4Addr>() {
                let s = ip.to_string();
                if !ips.contains(&s) {
                    ips.push(s);
                }
            }
        }
        if !ips.is_empty() {
            m.targets = ips;
        }
        m.high_latency_ms = real(self.latency, p.monitor.high_latency_ms).max(1.0);
        m.loss_warn_pct = real(self.loss, p.monitor.loss_warn_pct).clamp(0.0, 100.0);
        m.outage_after_failures = int(self.outage, p.monitor.outage_after_failures);

        let s = &mut c.speedtest;
        s.enabled = f.checked(self.auto);
        if let Some(&mins) = f.combo_sel(self.every_cb).and_then(|i| self.every.get(i)) {
            s.every_minutes = mins;
        }
        s.plan_mbps = real(self.plan, p.speedtest.plan_mbps);
        s.alert_below_pct = real(self.pct, p.speedtest.alert_below_pct);
        s.alert_only_on_cable = f.checked(self.cable);
        s.skip_when_fullscreen = f.checked(self.fullscreen);
        s.download_secs = int(self.dl, p.speedtest.download_secs);
        s.upload_secs = int(self.ul, p.speedtest.upload_secs);
        s.connections = int(self.conns, p.speedtest.connections);

        c.general.notify_outages = f.checked(self.notify);
        c.general.keep_months = int(self.months, p.general.keep_months);
        if let Some(code) = f.combo_sel(self.language).and_then(|i| i18n::CODES.get(i)) {
            c.general.language = (*code).into();
        }
        c.normalize();
        c
    }

    fn ctl_color(&self, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let r = self.form.ctl_color(wp);
        let ctl = lp as HWND;
        if ctl == self.form.item(self.pct_hint) || ctl == self.form.item(self.mb_hint) {
            unsafe { SetTextColor(wp as HDC, 0x0060_6060) };
        }
        r
    }
}

pub fn open() {
    unsafe {
        let h = hwnd();
        if !h.is_null() {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
            return;
        }
        let Some(st) = Settings::build(&config::current(), crate::autostart_enabled()) else {
            return;
        };
        let h = st.form.hwnd;
        let stored = SETTINGS.with(|s| match s.try_borrow_mut() {
            Ok(mut g) => {
                *g = Some(st);
                true
            }
            Err(_) => false,
        });
        if !stored {
            return;
        }
        FOCUS.store(0, Ordering::Relaxed);
        HWND_OPEN.store(h as isize, Ordering::Relaxed);
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
    }
}

fn close() {
    let st = SETTINGS.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.take()));
    match st {
        Some(st) => {
            HWND_OPEN.store(0, Ordering::Relaxed);
            FOCUS.store(0, Ordering::Relaxed);
            drop(st);
            unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
        }
        None => {
            let h = hwnd();
            if !h.is_null() {
                unsafe { PostMessageW(h, ui::WM_CLOSE, 0, 0) };
            }
        }
    }
}

fn message(text: &str, flags: u32) -> i32 {
    let t = wide(text);
    let c = wide("netmon");
    unsafe { MessageBoxW(hwnd(), t.as_ptr(), c.as_ptr(), flags) }
}

fn save() {
    let Some((cfg, autostart)) = with(|s| (s.read(), s.form.checked(s.autostart))) else {
        return;
    };
    let path = config::config_path();
    i18n::set(&cfg.general.language);
    if let Err(e) = config::save(&path, &cfg) {
        let msg = format!(
            "{}:\n{e}",
            tr(
                "Não foi possível salvar as configurações",
                "Could not save the settings"
            )
        );
        message(&msg, MB_OK | MB_ICONERROR);
        return;
    }
    config::set_current(cfg);
    if autostart != crate::autostart_enabled() {
        crate::set_autostart(autostart);
    }
    crate::settings_saved(&path);
    close();
}

fn restore_defaults() {
    let q = tr(
        "Preencher o formulário com os valores padrão?\n\nNada muda até você clicar em Salvar.",
        "Fill the form with the default values?\n\nNothing changes until you click Save.",
    );
    if message(q, MB_YESNO | MB_ICONQUESTION) == IDYES {
        with(|s| s.fill(&Config::default()));
    }
}

enum Action {
    None,
    Save,
    Cancel,
    Restore,
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        ui::WM_COMMAND => {
            let (id, code) = ui::split_command(wp);
            let act = with(|s| match (id, code) {
                (ui::IDOK, ui::BN_CLICKED) => Action::Save,
                (ui::IDCANCEL, ui::BN_CLICKED) => Action::Cancel,
                (x, ui::BN_CLICKED) if x == s.restore => Action::Restore,
                (x, ui::BN_CLICKED) if x == s.auto => {
                    s.sync();
                    Action::None
                }
                (_, ui::EN_CHANGE) => {
                    s.sync();
                    Action::None
                }
                _ => Action::None,
            });
            match act {
                Some(Action::Save) => save(),
                Some(Action::Cancel) => close(),
                Some(Action::Restore) => restore_defaults(),
                _ => {}
            }
            0
        }
        ui::WM_CTLCOLORSTATIC | ui::WM_CTLCOLORBTN => {
            with(|s| s.ctl_color(wp, lp)).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
        }
        WM_ACTIVATE => {
            if wp & 0xFFFF == 0 {
                let f = GetFocus();
                if !f.is_null() && IsChild(hwnd, f) != 0 {
                    FOCUS.store(f as isize, Ordering::Relaxed);
                }
            } else {
                let mut f = FOCUS.load(Ordering::Relaxed) as HWND;
                if f.is_null() || IsChild(hwnd, f) == 0 {
                    f = GetNextDlgTabItem(hwnd, null_mut(), 0);
                }
                if !f.is_null() {
                    SetFocus(f);
                }
            }
            0
        }
        ui::WM_CLOSE => {
            close();
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
