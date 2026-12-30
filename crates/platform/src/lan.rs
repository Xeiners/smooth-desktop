//! The address of this computer in the network it shares with the phones around it.
use std::net::Ipv4Addr;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub ip: Ipv4Addr,
    pub wireless: bool,
}
struct Adapter {
    place: Place,
    name: String,
    gateway: bool,
}

/// The network a phone is most likely in too.
pub fn here() -> Option<Place> {
    best(adapters())
}
pub fn has(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || adapters().iter().any(|a| a.place.ip == ip)
}

/// Phones that use the hotspot of this computer find it there.
fn hotspot(ip: &Ipv4Addr) -> bool {
    ip.octets()[..3] == [192, 168, 137]
}
fn best(all: Vec<Adapter>) -> Option<Place> {
    const NOT_REAL: [&str; 15] = ["hyper-v", "vethernet", "virtualbox", "vmware", "wsl", "tap-", "tunnel", "wireguard", "wintun", "tailscale", "zerotier", "openvpn", "npcap", "bluetooth", "virtual"];
    let real = |a: &Adapter| hotspot(&a.place.ip) || !NOT_REAL.iter().any(|n| a.name.contains(n));
    let usable = |a: &Adapter| !a.place.ip.is_loopback() && !a.place.ip.is_link_local() && !a.place.ip.is_unspecified();
    all.into_iter().filter(|a| usable(a) && real(a)).max_by_key(|a| (a.gateway, a.place.ip.is_private(), a.place.wireless)).map(|a| a.place)
}

fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut n = 16 * 1024u32;
    unsafe {
        // The list can grow between two questions.
        for _ in 0..4 {
            // In eights, because of how its parts want to lie.
            let mut b = vec![0u64; n.div_ceil(8) as usize];
            let first = b.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            match GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut n) {
                e if e == NO_ERROR.0 => return read(first),
                e if e == ERROR_BUFFER_OVERFLOW.0 => {}
                _ => break,
            }
        }
    }
    vec![]
}
/// # Safety
/// `at` must be a list that Windows filled, or null.
unsafe fn read(mut at: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
    let mut out = vec![];
    unsafe {
        while let Some(a) = at.as_ref() {
            at = a.Next;
            if a.OperStatus != IfOperStatusUp {
                continue;
            }
            let name = [a.FriendlyName, a.Description].iter().map(|s| s.to_string().unwrap_or_default().to_lowercase()).collect::<Vec<_>>().join("\n");
            let mut u = a.FirstUnicastAddress;
            while let Some(one) = u.as_ref() {
                u = one.Next;
                let s = one.Address.lpSockaddr as *const SOCKADDR_IN;
                if s.is_null() || (*s).sin_family != AF_INET {
                    continue;
                }
                let ip = Ipv4Addr::from((*s).sin_addr.S_un.S_addr.to_ne_bytes());
                out.push(Adapter { place: Place { ip, wireless: a.IfType == IF_TYPE_IEEE80211 }, name: name.clone(), gateway: !a.FirstGatewayAddress.is_null() });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_network_of_the_phone_goes_first() {
        let a = |ip: [u8; 4], name: &str, wireless, gateway| Adapter { place: Place { ip: ip.into(), wireless }, name: name.into(), gateway };
        let ip = |v: Vec<Adapter>| best(v).map(|p| p.ip.octets());
        let home = || a([192, 168, 1, 20], "wi-fi", true, true);
        let cable = || a([192, 168, 1, 21], "ethernet", false, true);
        let docker = || a([172, 20, 0, 1], "vethernet (wsl)\nhyper-v virtual ethernet adapter", false, false);
        let hotspot = || a([192, 168, 137, 1], "local area connection* 2\nmicrosoft wi-fi direct virtual adapter", true, false);
        assert_eq!(ip(vec![docker(), cable(), home(), hotspot()]), Some([192, 168, 1, 20]));
        assert_eq!(ip(vec![docker(), cable()]), Some([192, 168, 1, 21]));
        assert_eq!(ip(vec![docker(), hotspot()]), Some([192, 168, 137, 1]));
        assert_eq!(ip(vec![a([169, 254, 3, 4], "ethernet", false, false), a([127, 0, 0, 1], "loopback", false, false), docker()]), None);
    }
    #[test]
    fn windows_lists_its_adapters() {
        // Whatever they are, reading them works, and the best one is among them.
        assert!(here().is_none_or(|p| has(p.ip)));
        assert!(has(Ipv4Addr::LOCALHOST) && !has(Ipv4Addr::new(203, 0, 113, 77)));
    }
}
