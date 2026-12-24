//! Other programs' accepted host keys as `known_hosts` lines: RFC 4716
//! public key files (SecureCRT, Xshell), OpenSSH's own lines (ZOC), and
//! PuTTY's numbers (PuTTY and MobaXterm: `rsa2@22:host` = `0x…,0x…`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;

/// The key type a public key blob starts with, when it is one PrzmTerm
/// knows.
fn blob_kind(blob: &[u8]) -> Option<&str> {
    let len = u32::from_be_bytes(blob.get(0..4)?.try_into().ok()?) as usize;
    let kind = std::str::from_utf8(blob.get(4..4 + len)?).ok()?;
    (kind.starts_with("ssh-") || kind.starts_with("ecdsa-")).then_some(kind)
}

/// `host` or `[host]:port`, as `known_hosts` writes them.
fn host_name(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// A line for these names (one or more) on `port`.
fn line(names: &[&str], port: u16, blob: &[u8]) -> Option<String> {
    let kind = blob_kind(blob)?;
    let names: Vec<String> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty() && !n.contains(char::is_whitespace))
        .map(|n| host_name(n, port))
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(format!("{} {kind} {}", names.join(","), B64.encode(blob)))
}

/// An RFC 4716 public key file (`---- BEGIN SSH2 PUBLIC KEY ----`, header
/// lines, the key in base64) as a line for `names` on `port`.
pub(crate) fn from_rfc4716(names: &[&str], port: u16, contents: &str) -> Option<String> {
    let mut body = String::new();
    let mut continued = false;
    for text in contents.lines().map(str::trim) {
        if text.starts_with("----") || text.is_empty() {
            continue;
        }
        // Header lines (`Name: value`), continued with `\`.
        if continued || text.contains(':') {
            continued = text.ends_with('\\');
            continue;
        }
        body.push_str(text);
    }
    line(names, port, &B64.decode(&body).ok()?)
}

/// The usable lines of an OpenSSH `known_hosts` file (ZOC keeps one):
/// names, a key type PrzmTerm knows and the key; comments and markers
/// (`@revoked`) left out.
pub(crate) fn from_openssh(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('@'))
        .filter_map(|l| {
            let mut fields = l.split_whitespace();
            let (names, kind, key) = (fields.next()?, fields.next()?, fields.next()?);
            let blob = B64.decode(key).ok()?;
            (blob_kind(&blob)? == kind).then(|| format!("{names} {kind} {key}"))
        })
        .collect()
}

/// A number PuTTY writes in hexadecimal (`0x10001`), as big-endian bytes
/// without leading zeros.
fn hex_number(text: &str) -> Option<Vec<u8>> {
    let hex = text.trim().strip_prefix("0x")?;
    let hex = if hex.len() % 2 == 1 {
        format!("0{hex}")
    } else {
        hex.to_string()
    };
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect::<Option<_>>()?;
    let first = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
    Some(bytes[first..].to_vec())
}

/// Appends an SSH string (its length, then it).
fn put_string(blob: &mut Vec<u8>, bytes: &[u8]) {
    blob.extend((bytes.len() as u32).to_be_bytes());
    blob.extend(bytes);
}

/// Appends an SSH mpint: a zero first when the top bit is set.
fn put_mpint(blob: &mut Vec<u8>, number: &[u8]) {
    if number.first().is_some_and(|&b| b & 0x80 != 0) {
        let mut padded = vec![0];
        padded.extend(number);
        put_string(blob, &padded);
    } else {
        put_string(blob, number);
    }
}

/// `number` in `len` bytes, big-endian; `None` when it does not fit.
fn fixed(number: &[u8], len: usize) -> Option<Vec<u8>> {
    if number.len() > len {
        return None;
    }
    let mut out = vec![0; len - number.len()];
    out.extend(number);
    Some(out)
}

/// One of PuTTY's host keys (`rsa2@22:host` = `0x<e>,0x<n>`; also
/// `ssh-ed25519`, `ecdsa-sha2-nistp256/384/521`, `dss`), as a line. The
/// name may carry an address after the port's host (`host`); others than
/// those are left out.
pub(crate) fn from_putty(name: &str, value: &str) -> Option<String> {
    let (kind, rest) = name.split_once('@')?;
    let (port, host) = rest.split_once(':')?;
    let port: u16 = port.parse().ok()?;
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    let mut blob = Vec::new();
    match kind {
        "rsa2" => {
            let [e, n] = parts.as_slice() else {
                return None;
            };
            put_string(&mut blob, b"ssh-rsa");
            put_mpint(&mut blob, &hex_number(e)?);
            put_mpint(&mut blob, &hex_number(n)?);
        }
        "dss" => {
            let [p, q, g, y] = parts.as_slice() else {
                return None;
            };
            put_string(&mut blob, b"ssh-dss");
            for n in [p, q, g, y] {
                put_mpint(&mut blob, &hex_number(n)?);
            }
        }
        "ssh-ed25519" => {
            // The point's x and y: y in little-endian, x's low bit on top.
            let [x, y] = parts.as_slice() else {
                return None;
            };
            let x = hex_number(x)?;
            let mut point = fixed(&hex_number(y)?, 32)?;
            point.reverse();
            if x.last().is_some_and(|b| b & 1 == 1) {
                point[31] |= 0x80;
            }
            put_string(&mut blob, b"ssh-ed25519");
            put_string(&mut blob, &point);
        }
        _ if kind.starts_with("ecdsa-sha2-") => {
            let [curve, x, y] = parts.as_slice() else {
                return None;
            };
            let size = match *curve {
                "nistp256" => 32,
                "nistp384" => 48,
                "nistp521" => 66,
                _ => return None,
            };
            if kind != format!("ecdsa-sha2-{curve}") {
                return None;
            }
            let mut point = vec![4];
            point.extend(fixed(&hex_number(x)?, size)?);
            point.extend(fixed(&hex_number(y)?, size)?);
            put_string(&mut blob, kind.as_bytes());
            put_string(&mut blob, curve.as_bytes());
            put_string(&mut blob, &point);
        }
        _ => return None,
    }
    line(&[host], port, &blob)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Fictional keys made with ssh-keygen for these tests; the PuTTY
    // values are the same keys' numbers (ed25519: the point's x and y).
    const RSA: &str = "AAAAB3NzaC1yc2EAAAADAQABAAAAgQCktDHCofrloDFUaWpw1g5MfNjsvXEcx3dQBdDGro0anZNibjLa7iLMv1Sw20oRu1AimnWwr7h+GJBiX0a/qm0M0BB6ExC5z1wQm1v6fQ0n5NB4W/FIry76hBRiXllZeFaGoBuLnCha1TXycDjXfFbDI90qlFObWRa4P2tmWvBPFQ==";
    const RSA_N: &str = "0xa4b431c2a1fae5a03154696a70d60e4c7cd8ecbd711cc7775005d0c6ae8d1a9d93626e32daee22ccbf54b0db4a11bb50229a75b0afb87e1890625f46bfaa6d0cd0107a1310b9cf5c109b5bfa7d0d27e4d0785bf148af2efa8414625e5959785686a01b8b9c285ad535f27038d77c56c323dd2a94539b5916b83f6b665af04f15";
    pub(crate) const ED: &str =
        "AAAAC3NzaC1lZDI1NTE5AAAAILOFTgG7uQKr883194CdZCyXmu62yji1TYHP1WSQKU4b";
    pub(crate) const ED_X: &str =
        "0x1faa4dfdd517b1f6a9b66066776176b7ba25a709d8284ec9e127ada8788cfc10";
    pub(crate) const ED_Y: &str =
        "0x1b4e299064d5cf814db538cab6ee9a972c649d80f7f5cdf3ab02b9bb014e85b3";
    const EC: &str = "AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBO8mAdlF07E01YN6niKVnN/2SYI0Jj1yRlf1931qtydiMVid3JdHBAPyfD+GAyISNQ6Q9NNCz2U8p9B+SFcaaVU=";
    const EC_X: &str = "0xef2601d945d3b134d5837a9e22959cdff6498234263d724657f5f77d6ab72762";
    const EC_Y: &str = "0x31589ddc97470403f27c3f86032212350e90f4d342cf653ca7d07e48571a6955";

    #[test]
    fn reads_rfc4716_and_openssh_lines() {
        let file = format!(
            "---- BEGIN SSH2 PUBLIC KEY ----\r\nComment: \"lab\"\r\n{}\r\n{}\r\n---- END SSH2 PUBLIC KEY ----\r\n",
            &ED[..40],
            &ED[40..]
        );
        assert_eq!(
            from_rfc4716(&["192.0.2.10"], 2222, &file).as_deref(),
            Some(format!("[192.0.2.10]:2222 ssh-ed25519 {ED}").as_str())
        );
        let lines = from_openssh(&format!(
            "# a comment\n192.0.2.10 ssh-ed25519 {ED}\n@revoked x ssh-ed25519 {ED}\nbad line\n192.0.2.11 ssh-rsa {ED}\n"
        ));
        assert_eq!(
            lines,
            [format!("192.0.2.10 ssh-ed25519 {ED}")],
            "the type must match the key"
        );
    }

    #[test]
    fn reads_putty_numbers() {
        assert_eq!(
            from_putty("rsa2@22:192.0.2.10", &format!("0x10001,{RSA_N}")).as_deref(),
            Some(format!("192.0.2.10 ssh-rsa {RSA}").as_str())
        );
        assert_eq!(
            from_putty("ssh-ed25519@2222:router", &format!("{ED_X},{ED_Y}")).as_deref(),
            Some(format!("[router]:2222 ssh-ed25519 {ED}").as_str())
        );
        assert_eq!(
            from_putty(
                "ecdsa-sha2-nistp256@22:192.0.2.12",
                &format!("nistp256,{EC_X},{EC_Y}")
            )
            .as_deref(),
            Some(format!("192.0.2.12 ecdsa-sha2-nistp256 {EC}").as_str())
        );
        assert_eq!(from_putty("rsa2@22:host", "0x10001"), None);
        assert_eq!(from_putty("other@22:host", "0x1"), None);
        assert_eq!(from_putty("rsa2@x:host", "0x1,0x2"), None);
    }
}
