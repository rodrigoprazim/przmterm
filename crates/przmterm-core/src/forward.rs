//! SSH tunnels (port forwarding), shared by session files and the transport.

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForwardKind {
    /// `ssh -L`: a port here reaches `target` from the server's side.
    #[default]
    Local,
    /// `ssh -R`: a port on the server reaches `target` from this side.
    Remote,
    /// `ssh -D`: a SOCKS proxy here; each connection picks its destination.
    Dynamic,
}

impl ForwardKind {
    pub const ALL: [ForwardKind; 3] = [
        ForwardKind::Local,
        ForwardKind::Remote,
        ForwardKind::Dynamic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ForwardKind::Local => "local",
            ForwardKind::Remote => "remote",
            ForwardKind::Dynamic => "dynamic (SOCKS)",
        }
    }
}

/// One tunnel as written in a session file:
///
/// ```toml
/// [[forward]]
/// type = "local"
/// listen = "8080"            # or "127.0.0.1:8080", "0.0.0.0:8080"
/// target = "10.0.0.5:80"     # not used by dynamic forwards
/// enabled = false            # kept, but not opened (default: true)
/// description = "web admin"
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forward {
    #[serde(rename = "type", default)]
    pub kind: ForwardKind,
    pub listen: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// Off: kept in the session, not opened when it connects.
    #[serde(default = "on", skip_serializing_if = "is_on")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

fn on() -> bool {
    true
}

fn is_on(b: &bool) -> bool {
    *b
}

impl Default for Forward {
    fn default() -> Self {
        Self {
            kind: ForwardKind::default(),
            listen: String::new(),
            target: String::new(),
            enabled: true,
            description: String::new(),
        }
    }
}

/// Where a tunnel takes its port: on this computer (local and SOCKS) or
/// on the server (remote).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Here,
    Server,
}

impl Forward {
    /// The side and port it listens on; `None` while the port is not one.
    pub fn port(&self) -> Option<(Side, u16)> {
        let side = match self.kind {
            ForwardKind::Remote => Side::Server,
            ForwardKind::Local | ForwardKind::Dynamic => Side::Here,
        };
        let port = HostPort::parse(&self.listen, "127.0.0.1").ok()?.port;
        Some((side, port))
    }
}

/// The other switched-on tunnels of `list` that take the same port, on the
/// same side, as `list[at]` (whatever the addresses: `127.0.0.1:8080` and
/// `0.0.0.0:8080` clash).
pub fn clashes(list: &[Forward], at: usize) -> Vec<usize> {
    let Some(port) = list.get(at).filter(|f| f.enabled).and_then(Forward::port) else {
        return Vec::new();
    };
    list.iter()
        .enumerate()
        .filter(|(i, f)| *i != at && f.enabled && f.port() == Some(port))
        .map(|(i, _)| i)
        .collect()
}

/// A `host:port` pair. IPv6 hosts are written in brackets: `[::1]:22`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPort {
    pub host: String,
    pub port: u16,
}

impl fmt::Display for HostPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

impl HostPort {
    /// Parses `host:port`, `[v6]:port`, or a bare port (host = `default_host`).
    pub fn parse(text: &str, default_host: &str) -> Result<HostPort, String> {
        let text = text.trim();
        let port_of = |p: &str| {
            p.parse::<u16>()
                .map_err(|_| format!("`{p}` is not a valid port"))
        };
        if let Ok(port) = text.parse::<u16>() {
            return Ok(HostPort {
                host: default_host.to_string(),
                port,
            });
        }
        let (host, port) = if let Some(rest) = text.strip_prefix('[') {
            let (host, after) = rest
                .split_once(']')
                .ok_or_else(|| format!("missing `]` in `{text}`"))?;
            let port = after
                .strip_prefix(':')
                .ok_or_else(|| format!("`{text}` needs a port"))?;
            (host, port)
        } else {
            text.rsplit_once(':')
                .ok_or_else(|| format!("`{text}` needs host:port"))?
        };
        if host.is_empty() {
            return Err(format!("`{text}` needs a host"));
        }
        Ok(HostPort {
            host: host.to_string(),
            port: port_of(port)?,
        })
    }
}

/// A forward with its addresses checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    pub kind: ForwardKind,
    /// Where to listen: here for local and dynamic, on the server for remote.
    pub listen: HostPort,
    /// Where connections go; `None` for dynamic forwards.
    pub target: Option<HostPort>,
}

impl Forward {
    /// Checks the addresses. A bare listen port binds to localhost.
    pub fn tunnel(&self) -> Result<Tunnel, String> {
        let default_listen = match self.kind {
            ForwardKind::Remote => "localhost",
            _ => "127.0.0.1",
        };
        let listen =
            HostPort::parse(&self.listen, default_listen).map_err(|e| format!("listen: {e}"))?;
        let target = match self.kind {
            ForwardKind::Dynamic => None,
            _ if self.target.trim().is_empty() => {
                return Err("target: a local or remote forward needs host:port".into());
            }
            _ => Some(
                HostPort::parse(&self.target, "localhost").map_err(|e| format!("target: {e}"))?,
            ),
        };
        Ok(Tunnel {
            kind: self.kind,
            listen,
            target,
        })
    }
}

impl fmt::Display for Tunnel {
    /// `L 127.0.0.1:8080 → 10.0.0.5:80`, `D 127.0.0.1:1080`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let letter = match self.kind {
            ForwardKind::Local => 'L',
            ForwardKind::Remote => 'R',
            ForwardKind::Dynamic => 'D',
        };
        write!(f, "{letter} {}", self.listen)?;
        if let Some(target) = &self.target {
            write!(f, " → {target}")?;
        }
        Ok(())
    }
}

impl fmt::Display for Forward {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.tunnel() {
            Ok(t) => t.fmt(f),
            Err(_) => write!(f, "{} {} {}", self.kind.label(), self.listen, self.target),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fwd(kind: ForwardKind, listen: &str, target: &str) -> Forward {
        Forward {
            kind,
            listen: listen.into(),
            target: target.into(),
            ..Forward::default()
        }
    }

    #[test]
    fn two_switched_on_cannot_take_one_port() {
        let mut list = vec![
            fwd(ForwardKind::Local, "8080", "a:80"),
            fwd(ForwardKind::Dynamic, "0.0.0.0:8080", ""),
            fwd(ForwardKind::Remote, "8080", "b:80"),
            fwd(ForwardKind::Local, "127.0.0.1:8080", "c:80"),
            fwd(ForwardKind::Local, "9090", "d:80"),
        ];
        // Here: local and SOCKS on 8080, whatever the address; the remote
        // one takes the server's 8080.
        assert_eq!(clashes(&list, 0), [1, 3]);
        assert_eq!(clashes(&list, 2), Vec::<usize>::new());
        assert_eq!(clashes(&list, 4), Vec::<usize>::new());
        list[1].enabled = false;
        assert_eq!(clashes(&list, 0), [3]);
        list[0].enabled = false;
        assert!(clashes(&list, 0).is_empty(), "an off one takes nothing");
        list[0].listen = "not a port".into();
        list[0].enabled = true;
        assert!(clashes(&list, 0).is_empty());
    }

    #[test]
    fn parses_tunnels() {
        let t = fwd(ForwardKind::Local, "8080", "10.0.0.5:80")
            .tunnel()
            .unwrap();
        assert_eq!(t.to_string(), "L 127.0.0.1:8080 → 10.0.0.5:80");
        let t = fwd(ForwardKind::Remote, "0.0.0.0:2222", "22")
            .tunnel()
            .unwrap();
        assert_eq!(t.to_string(), "R 0.0.0.0:2222 → localhost:22");
        let t = fwd(ForwardKind::Dynamic, "1080", "").tunnel().unwrap();
        assert_eq!(t.to_string(), "D 127.0.0.1:1080");
        let t = fwd(ForwardKind::Local, "[::1]:8080", "[fe80::1]:80")
            .tunnel()
            .unwrap();
        assert_eq!(t.to_string(), "L [::1]:8080 → [fe80::1]:80");
    }

    #[test]
    fn rejects_bad_addresses() {
        assert!(fwd(ForwardKind::Local, "8080", "").tunnel().is_err());
        assert!(fwd(ForwardKind::Local, "99999", "a:1").tunnel().is_err());
        assert!(fwd(ForwardKind::Local, "8080", "host").tunnel().is_err());
        assert!(fwd(ForwardKind::Local, ":8080", "a:1").tunnel().is_err());
    }

    #[test]
    fn reads_session_toml() {
        #[derive(Deserialize)]
        struct File {
            forward: Vec<Forward>,
        }
        let f: File = toml::from_str(
            "[[forward]]\ntype = 'dynamic'\nlisten = '1080'\n\
             [[forward]]\nlisten = '8443'\ntarget = 'fw:443'",
        )
        .unwrap();
        assert_eq!(f.forward[0].kind, ForwardKind::Dynamic);
        assert_eq!(f.forward[1].kind, ForwardKind::Local);
        assert!(f.forward[0].enabled, "on unless said");
        let off: File = toml::from_str(
            "[[forward]]\nlisten = '1'\ntarget = 'a:1'\nenabled = false\ndescription = 'lab'",
        )
        .unwrap();
        assert!(!off.forward[0].enabled);
        assert_eq!(off.forward[0].description, "lab");
        // Written back: the defaults are left out.
        let text = toml::to_string(&f.forward[1]).unwrap();
        assert!(
            !text.contains("enabled") && !text.contains("description"),
            "{text}"
        );
    }
}
