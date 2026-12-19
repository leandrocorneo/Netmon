use std::fmt::Write as _;
use std::path::PathBuf;

use crate::config::{self, app_dir};
use crate::i18n::{self, tr};
use crate::monitor;
use crate::store;
use crate::util::{fmt_month, now_unix};

const TEMPLATE: &str = include_str!("report.html");
const PLACEHOLDER: &str = "/*__NETMON_DATA__*/null";
const DAYS: i64 = 30;

fn num(s: Option<&str>) -> String {
    match s.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if v.parse::<f64>().is_ok() => v.to_string(),
        _ => "null".into(),
    }
}

fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn csv_rows(path: PathBuf) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|t| {
            t.lines()
                .skip(1)
                .filter(|l| !l.trim().is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub fn generate() -> Result<PathBuf, String> {
    let cfg = config::current();
    let mut st = monitor::snapshot();
    if st.gateway.is_none() {
        if let Some(target) = cfg.monitor.targets.first().and_then(|t| t.parse().ok()) {
            if let Some(r) = crate::probe::best_route(target) {
                st.gateway = r.gateway;
                st.isp_hop =
                    crate::probe::Icmp::new().and_then(|i| i.find_isp_hop(target, r.gateway));
            }
        }
    }
    let now = now_unix();
    let since = now - DAYS * 86_400;

    let mut j = String::with_capacity(1 << 20);
    let _ = write!(
        j,
        "{{\"lang\":{},\"generated\":{},\"plan_mbps\":{},\"alert_mbps\":{},\"gateway\":{},\"isp_hop\":{},\"lat\":[",
        jstr(if i18n::pt() { "pt" } else { "en" }),
        now * 1000,
        cfg.speedtest.plan_mbps,
        cfg.alert_mbps(),
        jstr(&st.gateway.map(|g| g.to_string()).unwrap_or_default()),
        jstr(&st.isp_hop.map(|g| g.to_string()).unwrap_or_default()),
    );

    let mut months = vec![fmt_month(since)];
    if fmt_month(now) != months[0] {
        months.push(fmt_month(now));
    }
    let mut first = true;
    for m in months {
        for line in csv_rows(store::latency_file(&m)) {
            let c: Vec<&str> = line.split(',').collect();
            let Some(ts) = c.first().and_then(|v| v.parse::<i64>().ok()) else {
                continue;
            };
            if ts < since {
                continue;
            }
            if !first {
                j.push(',');
            }
            first = false;
            let _ = write!(
                j,
                "[{},{},{},{},{},{},{},{}]",
                ts * 1000,
                num(c.get(2).copied()),
                num(c.get(3).copied()),
                num(c.get(4).copied()),
                num(c.get(5).copied()),
                num(c.get(6).copied()),
                num(c.get(7).copied()),
                num(c.get(8).copied()),
            );
        }
    }

    j.push_str("],\"speed\":[");
    let mut first = true;
    for line in csv_rows(store::speed_file()) {
        let c: Vec<&str> = line.split(',').collect();
        let Some(ts) = c.first().and_then(|v| v.parse::<i64>().ok()) else {
            continue;
        };
        if ts < since {
            continue;
        }
        if !first {
            j.push(',');
        }
        first = false;
        let _ = write!(
            j,
            "[{},{},{},{}]",
            ts * 1000,
            num(c.get(2).copied()),
            num(c.get(3).copied()),
            jstr(c.get(4).copied().unwrap_or("?")),
        );
    }

    j.push_str("],\"outages\":[");
    let mut first = true;
    for line in csv_rows(store::outage_file()) {
        let c: Vec<&str> = line.splitn(6, ',').collect();
        let (Some(s), Some(e)) = (
            c.first().and_then(|v| v.parse::<i64>().ok()),
            c.get(1).and_then(|v| v.parse::<i64>().ok()),
        ) else {
            continue;
        };
        if e < since {
            continue;
        }
        if !first {
            j.push(',');
        }
        first = false;
        let _ = write!(
            j,
            "[{},{},{}]",
            s * 1000,
            e * 1000,
            jstr(c.get(5).copied().unwrap_or(""))
        );
    }
    if let Some(s) = st.down_since {
        if !first {
            j.push(',');
        }
        let _ = write!(j, "[{},null,{}]", s * 1000, jstr(&st.diag));
    }
    j.push_str("]}");

    if !TEMPLATE.contains(PLACEHOLDER) {
        return Err(tr("modelo do relatório inválido", "invalid report template").into());
    }
    let html = TEMPLATE.replacen(PLACEHOLDER, &j, 1);
    let path = config::report_path();
    std::fs::create_dir_all(app_dir()).map_err(|e| e.to_string())?;
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    Ok(path)
}
