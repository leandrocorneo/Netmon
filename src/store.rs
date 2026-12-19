use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use crate::config::{app_dir, data_dir};
use crate::util::{fmt_local, fmt_month};

const LAT_HEADER: &str = "unix,time,internet_ms,internet_max_ms,internet_loss_pct,router_ms,router_loss_pct,isp_ms,isp_loss_pct,jitter_ms";
const SPEED_HEADER: &str = "unix,time,download_mbps,upload_mbps,link";
const OUTAGE_HEADER: &str = "unix_start,unix_end,start,end,duration_s,diagnosis";

pub struct MinuteRow {
    pub unix: i64,
    pub net_ms: Option<f32>,
    pub net_max_ms: Option<f32>,
    pub net_loss: f32,
    pub gw_ms: Option<f32>,
    pub gw_loss: f32,
    pub isp_ms: Option<f32>,
    pub isp_loss: f32,
    pub jitter_ms: Option<f32>,
}

fn opt(v: Option<f32>) -> String {
    v.map(|x| format!("{x:.1}")).unwrap_or_default()
}

fn append(file: PathBuf, header: &str, line: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let new = !file.exists();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&file) {
        if new {
            let _ = writeln!(f, "{header}");
        }
        let _ = writeln!(f, "{line}");
    }
}

pub fn latency_file(month: &str) -> PathBuf {
    data_dir().join(format!("latency-{month}.csv"))
}

pub fn speed_file() -> PathBuf {
    data_dir().join("speed.csv")
}

pub fn outage_file() -> PathBuf {
    data_dir().join("outages.csv")
}

pub fn write_minute(r: &MinuteRow) {
    let line = format!(
        "{},{},{},{},{:.1},{},{:.1},{},{:.1},{}",
        r.unix,
        fmt_local(r.unix),
        opt(r.net_ms),
        opt(r.net_max_ms),
        r.net_loss,
        opt(r.gw_ms),
        r.gw_loss,
        opt(r.isp_ms),
        r.isp_loss,
        opt(r.jitter_ms),
    );
    append(latency_file(&fmt_month(r.unix)), LAT_HEADER, &line);
}

pub fn write_speed(unix: i64, down: f32, up: Option<f32>, via: &str) {
    let line = format!(
        "{},{},{:.1},{},{}",
        unix,
        fmt_local(unix),
        down,
        opt(up),
        via
    );
    append(speed_file(), SPEED_HEADER, &line);
}

pub fn write_outage(start: i64, end: i64, diag: &str) {
    let line = format!(
        "{},{},{},{},{},{}",
        start,
        end,
        fmt_local(start),
        fmt_local(end),
        end - start,
        diag.replace(',', ";")
    );
    append(outage_file(), OUTAGE_HEADER, &line);
}

pub fn prune(keep_months: u32, now_unix: i64) {
    let cur = fmt_month(now_unix);
    let (y, m) = (
        cur[0..4].parse::<i32>().unwrap_or(0),
        cur[5..7].parse::<i32>().unwrap_or(0),
    );
    let cur_idx = y * 12 + m - 1;
    let Ok(dir) = std::fs::read_dir(data_dir()) else {
        return;
    };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(rest) = name
            .strip_prefix("latency-")
            .and_then(|r| r.strip_suffix(".csv"))
        else {
            continue;
        };
        if rest.len() != 7 {
            continue;
        }
        if let (Ok(fy), Ok(fm)) = (rest[0..4].parse::<i32>(), rest[5..7].parse::<i32>()) {
            if cur_idx - (fy * 12 + fm - 1) >= keep_months as i32 {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

pub fn last_speed() -> Option<(i64, f32, Option<f32>)> {
    let text = std::fs::read_to_string(speed_file()).ok()?;
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty() && !l.starts_with("unix"))?;
    let c: Vec<&str> = line.split(',').collect();
    Some((
        c.first()?.parse().ok()?,
        c.get(2)?.parse().ok()?,
        c.get(3).and_then(|v| v.parse().ok()),
    ))
}

pub fn migrate_legacy() {
    let old = app_dir().join("dados");
    let new = data_dir();
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
    let _ = std::fs::remove_file(app_dir().join("relatorio.html"));
    let Ok(dir) = std::fs::read_dir(&new) else {
        return;
    };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let (target, header, kind) = if let Some(rest) = name.strip_prefix("latencia-") {
            (format!("latency-{rest}"), LAT_HEADER, 0)
        } else if name == "velocidade.csv" {
            ("speed.csv".to_string(), SPEED_HEADER, 1)
        } else if name == "quedas.csv" {
            ("outages.csv".to_string(), OUTAGE_HEADER, 2)
        } else {
            continue;
        };
        let dst = new.join(target);
        if dst.exists() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        let mut out = String::with_capacity(text.len());
        out.push_str(header);
        out.push('\n');
        for line in text.lines().skip(1).filter(|l| !l.trim().is_empty()) {
            match kind {
                1 => match line.strip_suffix(",cabo") {
                    Some(head) => out.push_str(&format!("{head},cable")),
                    None => out.push_str(line),
                },
                2 => match line.rsplit_once(',') {
                    Some((head, diag)) => {
                        out.push_str(head);
                        out.push(',');
                        out.push_str(legacy_diag_code(diag));
                    }
                    None => out.push_str(line),
                },
                _ => out.push_str(line),
            }
            out.push('\n');
        }
        if std::fs::write(&dst, out).is_ok() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn legacy_diag_code(text: &str) -> &str {
    match text {
        "Sem conexão local (cabo/Wi-Fi desconectado)" => "no-link",
        "Wi-Fi/roteador" => "wifi",
        "Roteador/cabo" => "router",
        "ONU/provedor" => "isp",
        "Provedor (rota externa)" => "upstream",
        other => other,
    }
}
