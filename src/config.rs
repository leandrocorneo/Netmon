use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::i18n::{self, tr};

#[derive(Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub monitor: Monitor,
    pub speedtest: SpeedTest,
    pub general: General,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Monitor {
    pub ping_interval_secs: u32,
    pub targets: Vec<String>,
    pub high_latency_ms: f32,
    pub loss_warn_pct: f32,
    pub outage_after_failures: u32,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct SpeedTest {
    pub enabled: bool,
    pub every_minutes: u32,
    pub download_secs: u32,
    pub upload_secs: u32,
    pub connections: u32,
    pub skip_when_fullscreen: bool,
    pub plan_mbps: f32,
    pub alert_below_pct: f32,
    pub alert_only_on_cable: bool,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct General {
    pub language: String,
    pub notify_outages: bool,
    pub keep_months: u32,
}

impl Default for Monitor {
    fn default() -> Self {
        Monitor {
            ping_interval_secs: 5,
            targets: vec!["1.1.1.1".into(), "8.8.8.8".into()],
            high_latency_ms: 80.0,
            loss_warn_pct: 2.0,
            outage_after_failures: 3,
        }
    }
}

impl Default for SpeedTest {
    fn default() -> Self {
        SpeedTest {
            enabled: true,
            every_minutes: 180,
            download_secs: 6,
            upload_secs: 4,
            connections: 4,
            skip_when_fullscreen: true,
            plan_mbps: 0.0,
            alert_below_pct: 50.0,
            alert_only_on_cable: true,
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General {
            language: "auto".into(),
            notify_outages: true,
            keep_months: 6,
        }
    }
}

impl Config {
    pub(crate) fn normalize(&mut self) {
        let m = &mut self.monitor;
        m.ping_interval_secs = m.ping_interval_secs.clamp(2, 60);
        m.outage_after_failures = m.outage_after_failures.clamp(1, 60);
        m.targets
            .retain(|t| t.trim().parse::<std::net::Ipv4Addr>().is_ok());
        if m.targets.is_empty() {
            m.targets = Monitor::default().targets;
        }
        let s = &mut self.speedtest;
        s.every_minutes = s.every_minutes.clamp(15, 24 * 60);
        s.download_secs = s.download_secs.clamp(2, 30);
        s.upload_secs = s.upload_secs.min(30);
        s.connections = s.connections.clamp(1, 16);
        s.plan_mbps = s.plan_mbps.max(0.0);
        s.alert_below_pct = s.alert_below_pct.clamp(0.0, 100.0);
        self.general.keep_months = self.general.keep_months.clamp(1, 120);
    }

    pub fn alert_mbps(&self) -> f32 {
        self.speedtest.plan_mbps * self.speedtest.alert_below_pct / 100.0
    }
}

impl SpeedTest {
    pub fn estimated_mb(&self) -> Option<f32> {
        (self.plan_mbps > 0.0).then(|| {
            ((self.plan_mbps * self.download_secs as f32
                + self.plan_mbps * 0.4 * self.upload_secs as f32)
                / 8.0)
                .round()
        })
    }
}

pub static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

pub fn current() -> Config {
    CONFIG
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default()
}

pub fn set_current(c: Config) {
    if let Ok(mut g) = CONFIG.lock() {
        *g = Some(c);
    }
}

pub fn app_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("netmon")
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.toml")
}

pub fn data_dir() -> PathBuf {
    app_dir().join("data")
}

pub fn report_path() -> PathBuf {
    app_dir().join("report.html")
}

pub fn load(path: &Path) -> Result<Config, String> {
    if !path.exists() {
        let c = Config::default();
        save(path, &c)?;
        return Ok(c);
    }
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "{}: {e}",
            tr("não foi possível ler o arquivo", "could not read the file")
        )
    })?;
    let text = text.trim_start_matches('\u{feff}');
    let mut c: Config = toml::from_str(text).map_err(|e| {
        e.to_string()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ")
    })?;
    c.normalize();
    Ok(c)
}

pub fn save(path: &Path, c: &Config) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, to_toml(c)).map_err(|e| e.to_string())
}

fn f(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') {
        s
    } else {
        format!("{s}.0")
    }
}

const TEMPLATE_PT: &str = "# ─────────────────────────────────────────────────────────────
#  netmon – configurações
#  Salve o arquivo e as mudanças valem na hora.
#  Apague o arquivo para voltar ao padrão.
# ─────────────────────────────────────────────────────────────

[monitor]
# Intervalo entre os pings (segundos). O roteador, o primeiro salto do
# provedor e os alvos abaixo são testados a cada ciclo.
ping_interval_secs = {pi}
# Alvos na internet (basta um responder para a internet contar como OK)
targets = [{targets}]
# Ícone amarelo se a latência média do último minuto passar disso (ms)
high_latency_ms = {hl}
# Ícone amarelo se a perda de pacotes do último minuto passar disso (%)
loss_warn_pct = {lw}
# Ciclos seguidos sem resposta para considerar que a internet caiu
outage_after_failures = {of}

[speedtest]
enabled = {en}
# De quanto em quanto tempo testar a velocidade (minutos)
# {usage}
every_minutes = {every}
download_secs = {ds}
upload_secs = {us}
# Conexões em paralelo (planos rápidos precisam de mais de uma)
connections = {cn}
# Adia o teste se houver um jogo/app em tela cheia
skip_when_fullscreen = {sf}
# Velocidade contratada (Mbps; 0 = não informada, sem alerta) e alerta
# abaixo de X% dela
plan_mbps = {plan}
alert_below_pct = {ab}
# No Wi-Fi a velocidade é limitada pelo sinal: só alertar se estiver no cabo
alert_only_on_cable = {oc}

[general]
# Idioma da interface e do relatório: auto (segue o Windows) | pt | en
language = {lang}
# Avisar na bandeja quando a internet cair e voltar
notify_outages = {no}
# Meses de histórico de latência guardados
keep_months = {km}
";

const TEMPLATE_EN: &str = "# ─────────────────────────────────────────────────────────────
#  netmon – settings
#  Save the file and the changes apply immediately.
#  Delete the file to go back to the defaults.
# ─────────────────────────────────────────────────────────────

[monitor]
# Time between pings (seconds). The router, the ISP's first hop and the
# targets below are tested on every cycle.
ping_interval_secs = {pi}
# Internet targets (the connection counts as up if any one of them replies)
targets = [{targets}]
# Yellow icon if the average latency over the last minute exceeds this (ms)
high_latency_ms = {hl}
# Yellow icon if the packet loss over the last minute exceeds this (%)
loss_warn_pct = {lw}
# Consecutive cycles without a reply before the connection counts as down
outage_after_failures = {of}

[speedtest]
enabled = {en}
# How often to run the speed test (minutes)
# {usage}
every_minutes = {every}
download_secs = {ds}
upload_secs = {us}
# Parallel connections (fast plans need more than one)
connections = {cn}
# Postpone the test while a game or app is running in full screen
skip_when_fullscreen = {sf}
# Subscribed speed (Mbps; 0 = not set, no alert) and alert threshold
# as a percentage of it
plan_mbps = {plan}
alert_below_pct = {ab}
# On Wi-Fi the speed is limited by the signal: only alert on a wired connection
alert_only_on_cable = {oc}

[general]
# Language of the interface and the report: auto (follows Windows) | pt | en
language = {lang}
# Show a notification when the connection drops and comes back
notify_outages = {no}
# Months of latency history to keep
keep_months = {km}
";

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn to_toml(c: &Config) -> String {
    let m = &c.monitor;
    let s = &c.speedtest;
    let g = &c.general;
    let targets: Vec<String> = m.targets.iter().map(|t| q(t)).collect();
    let usage = match (s.estimated_mb(), i18n::pt()) {
        (Some(mb), true) => format!("Cada teste usa ~{mb} MB de dados com os valores atuais."),
        (Some(mb), false) => {
            format!("Each test uses about {mb} MB of data with the current values.")
        }
        (None, true) => "O consumo de dados de cada teste depende da velocidade da conexão.".into(),
        (None, false) => "The data used by each test depends on the connection speed.".into(),
    };
    let fields: [(&str, String); 18] = [
        ("{pi}", m.ping_interval_secs.to_string()),
        ("{targets}", targets.join(", ")),
        ("{hl}", f(m.high_latency_ms)),
        ("{lw}", f(m.loss_warn_pct)),
        ("{of}", m.outage_after_failures.to_string()),
        ("{en}", s.enabled.to_string()),
        ("{usage}", usage),
        ("{every}", s.every_minutes.to_string()),
        ("{ds}", s.download_secs.to_string()),
        ("{us}", s.upload_secs.to_string()),
        ("{cn}", s.connections.to_string()),
        ("{sf}", s.skip_when_fullscreen.to_string()),
        ("{plan}", f(s.plan_mbps)),
        ("{ab}", f(s.alert_below_pct)),
        ("{oc}", s.alert_only_on_cable.to_string()),
        ("{lang}", q(&g.language)),
        ("{no}", g.notify_outages.to_string()),
        ("{km}", g.keep_months.to_string()),
    ];
    let template = if i18n::pt() { TEMPLATE_PT } else { TEMPLATE_EN };
    fill_template(template, &fields)
}

fn fill_template(template: &str, fields: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len() + 256);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        match fields.iter().find(|(key, _)| tail.starts_with(key)) {
            Some((key, value)) => {
                out.push_str(value);
                rest = &tail[key.len()..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
