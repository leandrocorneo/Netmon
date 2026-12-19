use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetBestRoute, GetIfEntry2, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY,
    IP_OPTION_INFORMATION, MIB_IF_ROW2, MIB_IPFORWARDROW,
};

use crate::i18n::tr;
use crate::util::{ip_to_net, is_private, net_to_ip};

const IP_SUCCESS: u32 = 0;
const IP_TTL_EXPIRED_TRANSIT: u32 = 11013;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Cable,
    Wifi,
    Other,
}

impl Link {
    pub fn as_str(self) -> &'static str {
        match self {
            Link::Cable => "cable",
            Link::Wifi => "wifi",
            Link::Other => "?",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Link::Cable => tr("cabo", "cable"),
            Link::Wifi => "Wi-Fi",
            Link::Other => tr("conexão desconhecida", "unknown link"),
        }
    }
}

pub struct Route {
    pub gateway: Option<Ipv4Addr>,
    pub link: Link,
}

pub struct Icmp {
    h: HANDLE,
}

impl Icmp {
    pub fn new() -> Option<Icmp> {
        let h = unsafe { IcmpCreateFile() };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Icmp { h })
        }
    }

    fn send(&self, ip: Ipv4Addr, ttl: u8, timeout_ms: u32) -> Option<(u32, Ipv4Addr, f32)> {
        let payload = *b"netmon-ping-0123456789abcdef";
        let mut reply = [0u64; 64];
        let opts = IP_OPTION_INFORMATION {
            Ttl: ttl,
            Tos: 0,
            Flags: 0,
            OptionsSize: 0,
            OptionsData: std::ptr::null_mut(),
        };
        let t0 = Instant::now();
        let n = unsafe {
            IcmpSendEcho(
                self.h,
                ip_to_net(ip),
                payload.as_ptr() as *const c_void,
                payload.len() as u16,
                &opts,
                reply.as_mut_ptr() as *mut c_void,
                std::mem::size_of_val(&reply) as u32,
                timeout_ms,
            )
        };
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        let r = unsafe { &*(reply.as_ptr() as *const ICMP_ECHO_REPLY) };
        if n == 0 && r.Address == 0 {
            return None;
        }
        Some((r.Status, net_to_ip(r.Address), ms))
    }

    pub fn ping(&self, ip: Ipv4Addr, timeout_ms: u32) -> Option<f32> {
        match self.send(ip, 64, timeout_ms) {
            Some((IP_SUCCESS, from, ms)) if from == ip => Some(ms),
            _ => None,
        }
    }

    pub fn find_isp_hop(&self, target: Ipv4Addr, gateway: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
        for ttl in 2..=4u8 {
            if let Some((status, from, _)) = self.send(target, ttl, 1000) {
                if status == IP_TTL_EXPIRED_TRANSIT && Some(from) != gateway {
                    let o = from.octets();
                    let home_lan = o[0] == 192 && o[1] == 168;
                    if !home_lan || !is_private(from) {
                        return Some(from);
                    }
                }
            }
        }
        None
    }
}

impl Drop for Icmp {
    fn drop(&mut self) {
        unsafe { IcmpCloseHandle(self.h) };
    }
}

pub fn best_route(target: Ipv4Addr) -> Option<Route> {
    unsafe {
        let mut row: MIB_IPFORWARDROW = std::mem::zeroed();
        if GetBestRoute(ip_to_net(target), 0, &mut row) != 0 {
            return None;
        }
        let gw = net_to_ip(row.dwForwardNextHop);
        let gateway = if gw.is_unspecified() || gw == target {
            None
        } else {
            Some(gw)
        };

        let mut ifrow: MIB_IF_ROW2 = std::mem::zeroed();
        ifrow.InterfaceIndex = row.dwForwardIfIndex;
        let link = if GetIfEntry2(&mut ifrow) == 0 {
            match ifrow.Type {
                IF_TYPE_ETHERNET => Link::Cable,
                IF_TYPE_WIFI => Link::Wifi,
                _ => Link::Other,
            }
        } else {
            Link::Other
        };
        Some(Route { gateway, link })
    }
}
