use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::config;
use crate::i18n::{self, tr};
use crate::probe::{best_route, Icmp, Link};
use crate::speed;
use crate::store::{self, MinuteRow};
use crate::util::{fmt_duration, now_unix};

pub const WM_NET: u32 = WM_APP + 2;

pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
pub static STOP: AtomicBool = AtomicBool::new(false);
pub static PAUSED: AtomicBool = AtomicBool::new(false);
pub static SPEED_NOW: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Health {
    Starting,
    Ok,
    Degraded,
    Down,
    Paused,
}

#[derive(Clone)]
pub struct State {
    pub health: Health,
    pub net_ms: Option<f32>,
    pub loss_pct: f32,
    pub down_since: Option<i64>,
    pub diag: String,
    pub reason: String,
    pub last_speed: Option<(i64, f32, Option<f32>)>,
    pub speed_low: bool,
    pub speed_running: bool,
    pub gateway: Option<Ipv4Addr>,
    pub isp_hop: Option<Ipv4Addr>,
    pub link: Link,
}

impl Default for State {
    fn default() -> Self {
        State {
            health: Health::Starting,
            net_ms: None,
            loss_pct: 0.0,
            down_since: None,
            diag: String::new(),
            reason: String::new(),
            last_speed: None,
            speed_low: false,
            speed_running: false,
            gateway: None,
            isp_hop: None,
            link: Link::Other,
        }
    }
}

pub static STATE: Mutex<Option<State>> = Mutex::new(None);

pub struct Notice {
    pub title: String,
    pub msg: String,
    pub warning: bool,
}

pub static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

pub fn snapshot() -> State {
    STATE
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default()
}

fn update(f: impl FnOnce(&mut State)) {
    if let Ok(mut g) = STATE.lock() {
        f(g.get_or_insert_with(State::default));
    }
    poke_ui();
}

fn notice(title: &str, msg: &str, warning: bool) {
    if let Ok(mut q) = NOTICES.lock() {
        q.push(Notice {
            title: title.into(),
            msg: msg.into(),
            warning,
        });
    }
    poke_ui();
}

fn poke_ui() {
    let h = MAIN_HWND.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as _, WM_NET, 0, 0) };
    }
}

fn fullscreen_app_running() -> bool {
    let mut st = 0;
    unsafe { SHQueryUserNotificationState(&mut st) == 0 && (2..=4).contains(&st) }
}

struct Series {
    attempts: u32,
    ok: Vec<f32>,
}

impl Series {
    fn new() -> Series {
        Series {
            attempts: 0,
            ok: Vec::new(),
        }
    }
    fn add(&mut self, v: Option<f32>) {
        self.attempts += 1;
        if let Some(x) = v {
            self.ok.push(x);
        }
    }
    fn avg(&self) -> Option<f32> {
        (!self.ok.is_empty()).then(|| self.ok.iter().sum::<f32>() / self.ok.len() as f32)
    }
    fn max(&self) -> Option<f32> {
        self.ok.iter().copied().reduce(f32::max)
    }
    fn loss(&self) -> f32 {
        if self.attempts == 0 {
            0.0
        } else {
            (self.attempts as usize - self.ok.len()) as f32 * 100.0 / self.attempts as f32
        }
    }
    fn jitter(&self) -> Option<f32> {
        (self.ok.len() >= 2).then(|| {
            self.ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>()
                / (self.ok.len() - 1) as f32
        })
    }
}

struct Bucket {
    minute: i64,
    net: Series,
    gw: Series,
    isp: Series,
}

impl Bucket {
    fn new(minute: i64) -> Bucket {
        Bucket {
            minute,
            net: Series::new(),
            gw: Series::new(),
            isp: Series::new(),
        }
    }
    fn flush(&self) {
        if self.net.attempts == 0 {
            return;
        }
        store::write_minute(&MinuteRow {
            unix: self.minute * 60,
            net_ms: self.net.avg(),
            net_max_ms: self.net.max(),
            net_loss: self.net.loss(),
            gw_ms: self.gw.avg(),
            gw_loss: self.gw.loss(),
            isp_ms: self.isp.avg(),
            isp_loss: self.isp.loss(),
            jitter_ms: self.net.jitter(),
        });
    }
}

fn diagnose(
    no_route: bool,
    gw: Option<Ipv4Addr>,
    gw_ok: bool,
    isp: Option<Ipv4Addr>,
    isp_ok: bool,
    link: Link,
) -> String {
    let code = if no_route {
        "no-link"
    } else if gw.is_some() && !gw_ok {
        if link == Link::Wifi {
            "wifi"
        } else {
            "router"
        }
    } else if isp.is_some() && !isp_ok {
        "isp"
    } else {
        "upstream"
    };
    code.into()
}

pub fn diag_text(code: &str) -> String {
    match code {
        "no-link" => tr(
            "Sem conexão local (cabo/Wi-Fi desconectado)",
            "No local connection (cable or Wi-Fi disconnected)",
        ),
        "wifi" => tr("Wi-Fi/roteador", "Wi-Fi/router"),
        "router" => tr("Roteador/cabo", "Router/cable"),
        "isp" => tr("Modem/ONU ou provedor", "Modem/ONT or ISP"),
        "upstream" => tr("Provedor (rota externa)", "ISP (upstream route)"),
        other => return other.to_string(),
    }
    .to_string()
}

pub fn run() {
    let cfg0 = config::current();
    store::prune(cfg0.general.keep_months, now_unix());

    let last = store::last_speed();
    let mut next_speed = match last {
        Some((t, _, _)) => (t + cfg0.speedtest.every_minutes as i64 * 60).max(now_unix() + 120),
        None => now_unix() + 120,
    };
    update(|s| {
        s.last_speed = last;
        s.speed_low = last.is_some_and(|(_, d, _)| d < cfg0.alert_mbps());
    });

    let mut icmp = Icmp::new();
    let mut route_at: Option<Instant> = None;
    let mut gw: Option<Ipv4Addr> = None;
    let mut isp: Option<Ipv4Addr> = None;
    let mut link = Link::Other;
    let mut no_route = false;

    let mut bucket = Bucket::new(now_unix() / 60);
    let mut fails = 0u32;
    let mut outage: Option<(i64, String)> = None;
    let mut recent: VecDeque<Option<f32>> = VecDeque::new();
    let mut last_wall = now_unix();
    let mut grace_until = now_unix() + 20;

    loop {
        if STOP.load(Ordering::Relaxed) {
            bucket.flush();
            if let Some((start, diag)) = outage.take() {
                store::write_outage(start, now_unix(), &diag);
            }
            return;
        }
        if PAUSED.load(Ordering::Relaxed) {
            update(|s| s.health = Health::Paused);
            std::thread::sleep(Duration::from_millis(500));
            last_wall = now_unix();
            continue;
        }

        let cfg = config::current();
        let interval = cfg.monitor.ping_interval_secs as i64;
        let cycle = Instant::now();
        let now = now_unix();

        if now - last_wall > interval * 3 + 5 {
            bucket = Bucket::new(now / 60);
            fails = 0;
            recent.clear();
            grace_until = now + 60;
            route_at = None;
        }
        last_wall = now;

        if icmp.is_none() {
            icmp = Icmp::new();
        }
        let Some(ic) = icmp.as_ref() else {
            std::thread::sleep(Duration::from_secs(interval as u64));
            continue;
        };

        let target0: Ipv4Addr = cfg.monitor.targets[0]
            .parse()
            .unwrap_or(Ipv4Addr::new(1, 1, 1, 1));
        let recheck = match route_at {
            None => true,
            Some(t) => {
                t.elapsed() > Duration::from_secs(300)
                    || (gw.is_none() && t.elapsed() > Duration::from_secs(15))
            }
        };
        if recheck {
            route_at = Some(Instant::now());
            match best_route(target0) {
                Some(r) => {
                    no_route = false;
                    if r.gateway != gw {
                        isp = None;
                    }
                    gw = r.gateway;
                    link = r.link;
                    if let Some(h) = ic.find_isp_hop(target0, gw) {
                        isp = Some(h);
                    }
                }
                None => no_route = true,
            }
            update(|s| {
                s.gateway = gw;
                s.isp_hop = isp;
                s.link = link;
            });
        }

        let gw_ms = gw.and_then(|g| ic.ping(g, 800));
        let isp_ms = isp.and_then(|h| ic.ping(h, 800));
        let net_ms = cfg
            .monitor
            .targets
            .iter()
            .filter_map(|t| t.parse::<Ipv4Addr>().ok())
            .filter_map(|t| ic.ping(t, 1000))
            .reduce(f32::min);

        let minute = now / 60;
        if minute != bucket.minute {
            bucket.flush();
            bucket = Bucket::new(minute);
        }
        bucket.net.add(net_ms);
        if gw.is_some() {
            bucket.gw.add(gw_ms);
        }
        if isp.is_some() {
            bucket.isp.add(isp_ms);
        }

        if net_ms.is_some() {
            fails = 0;
            if let Some((start, diag)) = outage.take() {
                store::write_outage(start, now, &diag);
                if cfg.general.notify_outages {
                    let (took, cause) = (fmt_duration(now - start), diag_text(&diag));
                    let msg = if i18n::pt() {
                        format!("Ficou fora por {took} (causa provável: {cause}).")
                    } else {
                        format!("It was down for {took} (likely cause: {cause}).")
                    };
                    notice(tr("Internet voltou", "Internet is back"), &msg, false);
                }
            }
        } else {
            fails += 1;
            if outage.is_none() && fails >= cfg.monitor.outage_after_failures && now >= grace_until
            {
                let start = now - (fails as i64 - 1) * interval;
                let diag = diagnose(no_route, gw, gw_ms.is_some(), isp, isp_ms.is_some(), link);
                if cfg.general.notify_outages {
                    let msg = format!(
                        "{}: {}.",
                        tr("Causa provável", "Likely cause"),
                        diag_text(&diag)
                    );
                    notice(tr("Internet caiu", "Internet is down"), &msg, true);
                }
                outage = Some((start, diag));
            }
        }

        recent.push_back(net_ms);
        let keep = (60 / interval).max(3) as usize;
        while recent.len() > keep {
            recent.pop_front();
        }
        let ok: Vec<f32> = recent.iter().flatten().copied().collect();
        let loss = (recent.len() - ok.len()) as f32 * 100.0 / recent.len() as f32;
        let avg = (!ok.is_empty()).then(|| ok.iter().sum::<f32>() / ok.len() as f32);
        update(|s| {
            s.net_ms = avg;
            s.loss_pct = loss;
            s.down_since = outage.as_ref().map(|o| o.0);
            s.diag = outage.as_ref().map(|o| o.1.clone()).unwrap_or_default();
            let speed_alert =
                s.speed_low && (link == Link::Cable || !cfg.speedtest.alert_only_on_cable);
            let (health, reason) = if outage.is_some() {
                (Health::Down, String::new())
            } else if loss > cfg.monitor.loss_warn_pct {
                (
                    Health::Degraded,
                    format!("{} {loss:.0}%", tr("perda de pacotes", "packet loss")),
                )
            } else if avg.is_some_and(|a| a > cfg.monitor.high_latency_ms) {
                (Health::Degraded, tr("latência alta", "high latency").into())
            } else if speed_alert {
                (Health::Degraded, tr("velocidade baixa", "low speed").into())
            } else {
                (Health::Ok, String::new())
            };
            s.health = health;
            s.reason = reason;
        });

        let manual = SPEED_NOW.swap(false, Ordering::Relaxed);
        if manual && outage.is_some() {
            notice(
                tr("Teste de velocidade", "Speed test"),
                tr(
                    "Sem internet no momento.",
                    "No internet connection right now.",
                ),
                true,
            );
        } else if outage.is_none() && (manual || (cfg.speedtest.enabled && now >= next_speed)) {
            if !manual && cfg.speedtest.skip_when_fullscreen && fullscreen_app_running() {
                next_speed = now + 600;
            } else {
                run_speedtest(&cfg, link, manual);
                next_speed = now_unix() + cfg.speedtest.every_minutes as i64 * 60;
                last_wall = now_unix();
            }
        }

        let wait = Duration::from_secs(interval as u64).saturating_sub(cycle.elapsed());
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if STOP.load(Ordering::Relaxed) || SPEED_NOW.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn run_speedtest(cfg: &config::Config, link: Link, manual: bool) {
    update(|s| s.speed_running = true);
    let st = &cfg.speedtest;
    let res = speed::run(st.connections, st.download_secs, st.upload_secs);
    let now = now_unix();
    let alert = cfg.alert_mbps();
    match res {
        Some(r) => {
            store::write_speed(now, r.down_mbps, r.up_mbps, link.as_str());
            let low = r.down_mbps < alert;
            let was_low = snapshot().speed_low;
            update(|s| {
                s.speed_running = false;
                s.last_speed = Some((now, r.down_mbps, r.up_mbps));
                s.speed_low = low;
            });
            let counts = link == Link::Cable || !st.alert_only_on_cable;
            let up = r
                .up_mbps
                .map(|u| format!(" / {u:.0} Mbps upload"))
                .unwrap_or_default();
            if low && counts && (!was_low || manual) {
                let msg = if i18n::pt() {
                    format!(
                        "{:.0} Mbps de download (plano: {:.0}). Reiniciar o modem e o roteador costuma resolver.",
                        r.down_mbps, st.plan_mbps
                    )
                } else {
                    format!(
                        "{:.0} Mbps download (plan: {:.0}). Restarting the modem and the router often fixes it.",
                        r.down_mbps, st.plan_mbps
                    )
                };
                notice(tr("Velocidade baixa", "Low speed"), &msg, true);
            } else if manual {
                notice(
                    tr("Teste de velocidade", "Speed test"),
                    &format!("{:.0} Mbps download{up} ({}).", r.down_mbps, link.label()),
                    false,
                );
            }
        }
        None => {
            update(|s| s.speed_running = false);
            if manual {
                notice(
                    tr("Teste de velocidade", "Speed test"),
                    tr(
                        "Não foi possível falar com o servidor de teste (speed.cloudflare.com).",
                        "Could not reach the test server (speed.cloudflare.com).",
                    ),
                    true,
                );
            }
        }
    }
}
