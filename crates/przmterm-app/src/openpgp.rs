//! Just enough OpenPGP to check a release: the Ed25519 public key in
//! `docs/release-key.asc` and a detached signature made with it (`gpg
//! --armor --detach-sign`, as the release workflow does). Version 4 packets,
//! the EdDSA algorithm (22) with SHA-256 or SHA-512, binary signatures;
//! anything else is refused rather than guessed.
//!
//! A key's life counts: a signature is good only when the key was valid
//! then and still is now (its expiry, from its self-signature, as `gpg`
//! reads it). Releases may be signed by any of [`RELEASE_KEYS`], so a new
//! key can come in a release signed by the old one before it signs any;
//! a key taken out of the list is refused by every build after (see
//! docs/VERSIONING.md, "Release key").

use base64::Engine as _;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256, Sha512};

/// The keys releases may be signed with: the current one, and the next
/// one while a change of key is under way (made 2026-12-06, expires
/// 2028-12-05; it signs from the release after the one that brings it).
pub const RELEASE_KEYS: &[&str] = &[
    include_str!("../../../docs/release-key.asc"),
    include_str!("../../../docs/release-key-next.asc"),
];

/// The OID of Ed25519 in OpenPGP's legacy EdDSA keys.
const ED25519_OID: [u8; 9] = [0x2B, 0x06, 0x01, 0x04, 0x01, 0xDA, 0x47, 0x0F, 0x01];
const EDDSA: u8 = 22;

/// Checks that `signature` (ASCII-armoured) is a valid signature of `data`
/// by one of `keys` (ASCII-armoured public keys), made while that key was
/// valid, and that the key has not expired since.
pub fn verify(keys: &[&str], data: &[u8], signature: &str) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    verify_at(keys, data, signature, now)
}

/// [`verify`], `now` seconds after 1970.
fn verify_at(keys: &[&str], data: &[u8], signature: &str, now: u64) -> Result<(), String> {
    let packets = dearmor(signature)?;
    let (tag, body) = packets_of(&packets)?
        .into_iter()
        .next()
        .ok_or("the signature is empty")?;
    if tag != 2 {
        return Err("not a signature".into());
    }
    let mut why = String::from("no release key");
    for key in keys {
        let key = public_key(&dearmor(key)?)?;
        match check_signature(&key.key, data, body)
            .and_then(|made| key.valid(made, now).map_err(|e| e.to_string()))
        {
            Ok(()) => return Ok(()),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// A release key: its Ed25519 key, when it was made and when it expires,
/// in seconds after 1970.
struct Key {
    key: VerifyingKey,
    created: u64,
    expires: Option<u64>,
}

impl Key {
    /// Whether a signature made at `made` is good `now`.
    fn valid(&self, made: u64, now: u64) -> Result<(), &'static str> {
        if made < self.created {
            return Err("the signature is older than the release key");
        }
        if let Some(end) = self.expires {
            if made >= end {
                return Err("the signature was made after the release key expired");
            }
            if now >= end {
                return Err("the release key has expired: download the new version by hand");
            }
        }
        Ok(())
    }
}

/// The bytes inside `-----BEGIN PGP …-----` / `-----END PGP …-----`.
fn dearmor(text: &str) -> Result<Vec<u8>, String> {
    let mut lines = text.lines().map(str::trim);
    lines
        .by_ref()
        .find(|l| l.starts_with("-----BEGIN PGP "))
        .ok_or("no OpenPGP armour")?;
    // Header lines ("Comment: …") end at the first empty line.
    let mut base64 = String::new();
    let mut in_headers = true;
    for line in lines {
        if line.starts_with("-----END PGP ") {
            return base64::engine::general_purpose::STANDARD
                .decode(base64.as_bytes())
                .map_err(|e| format!("bad armour: {e}"));
        }
        if in_headers {
            if line.is_empty() {
                in_headers = false;
            } else if !line.contains(": ") {
                // No headers and no empty line: this is already data.
                in_headers = false;
                base64.push_str(line);
            }
            continue;
        }
        // The checksum line.
        if line.starts_with('=') {
            continue;
        }
        base64.push_str(line);
    }
    Err("the armour does not end".into())
}

/// Splits `bytes` into (tag, body) packets.
fn packets_of(mut bytes: &[u8]) -> Result<Vec<(u8, &[u8])>, String> {
    let mut packets = Vec::new();
    while let Some((&ctb, rest)) = bytes.split_first() {
        if ctb & 0x80 == 0 {
            return Err("not an OpenPGP packet".into());
        }
        let (tag, len, rest) = if ctb & 0x40 == 0 {
            // Old format: the tag in bits 2-5, the length's size in 0-1.
            let size = match ctb & 3 {
                0 => 1,
                1 => 2,
                2 => 4,
                _ => return Err("packet of unknown length".into()),
            };
            let (len, rest) = rest.split_at_checked(size).ok_or("truncated packet")?;
            let len = len.iter().fold(0usize, |n, b| (n << 8) | *b as usize);
            ((ctb >> 2) & 0x0F, len, rest)
        } else {
            let (&first, rest) = rest.split_first().ok_or("truncated packet")?;
            let (len, rest) = match first {
                0..=191 => (first as usize, rest),
                192..=223 => {
                    let (&second, rest) = rest.split_first().ok_or("truncated packet")?;
                    (
                        (((first as usize) - 192) << 8) + second as usize + 192,
                        rest,
                    )
                }
                255 => {
                    let (len, rest) = rest.split_at_checked(4).ok_or("truncated packet")?;
                    (len.iter().fold(0usize, |n, b| (n << 8) | *b as usize), rest)
                }
                _ => return Err("packets in parts are not supported".into()),
            };
            (ctb & 0x3F, len, rest)
        };
        let (body, rest) = rest.split_at_checked(len).ok_or("truncated packet")?;
        packets.push((tag, body));
        bytes = rest;
    }
    Ok(packets)
}

/// Reads a multiprecision integer: its length in bits, then the bytes.
fn mpi(bytes: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (bits, rest) = bytes.split_at_checked(2).ok_or("truncated number")?;
    let len = (u16::from_be_bytes([bits[0], bits[1]]) as usize).div_ceil(8);
    rest.split_at_checked(len)
        .ok_or_else(|| "truncated number".into())
}

/// Reads the subpackets of a signature's hashed area: (type, data).
fn subpackets(mut bytes: &[u8]) -> Result<Vec<(u8, &[u8])>, String> {
    let mut found = Vec::new();
    while let Some((&first, rest)) = bytes.split_first() {
        let (len, rest) = match first {
            0..=191 => (first as usize, rest),
            192..=254 => {
                let (&second, rest) = rest.split_first().ok_or("truncated subpacket")?;
                (
                    (((first as usize) - 192) << 8) + second as usize + 192,
                    rest,
                )
            }
            255 => {
                let (len, rest) = rest.split_at_checked(4).ok_or("truncated subpacket")?;
                (len.iter().fold(0usize, |n, b| (n << 8) | *b as usize), rest)
            }
        };
        let (packet, rest) = rest.split_at_checked(len).ok_or("truncated subpacket")?;
        let (&kind, data) = packet.split_first().ok_or("empty subpacket")?;
        // The top bit only marks the subpacket critical.
        found.push((kind & 0x7F, data));
        bytes = rest;
    }
    Ok(found)
}

/// A four-byte time or span, in seconds.
fn seconds(data: &[u8]) -> Option<u64> {
    let bytes: [u8; 4] = data.try_into().ok()?;
    Some(u32::from_be_bytes(bytes).into())
}

/// The hashed subpackets of a version 4 signature packet, and where they
/// end.
fn hashed_area(body: &[u8]) -> Result<(&[u8], usize), String> {
    let hashed_len = u16::from_be_bytes([
        *body.get(4).ok_or("truncated signature")?,
        *body.get(5).ok_or("truncated signature")?,
    ]) as usize;
    let end = 6 + hashed_len;
    let area = body.get(6..end).ok_or("truncated signature")?;
    Ok((area, end))
}

/// The primary key of an armoured public key block, with its life: the
/// expiry is the one of its newest self-signature (on its user ID, or on
/// the key itself). The block is compiled in, so it is trusted as it is.
fn public_key(bytes: &[u8]) -> Result<Key, String> {
    let packets = packets_of(bytes)?;
    let (tag, body) = *packets.first().ok_or("the key is empty")?;
    if tag != 6 {
        return Err("not a public key".into());
    }
    // Version 4, creation time, algorithm, curve, point.
    if body.first() != Some(&4) || body.get(5) != Some(&EDDSA) {
        return Err("the key is not a version 4 EdDSA key".into());
    }
    let oid_len = *body.get(6).ok_or("truncated key")? as usize;
    let oid = body.get(7..7 + oid_len).ok_or("truncated key")?;
    if oid != ED25519_OID {
        return Err("the key is not on Ed25519".into());
    }
    let (point, _) = mpi(&body[7 + oid_len..])?;
    // 0x40, then the 32 bytes of the point.
    let point: [u8; 32] = match point {
        [0x40, rest @ ..] => rest.try_into().map_err(|_| "bad Ed25519 point")?,
        _ => return Err("bad Ed25519 point".into()),
    };
    let key = VerifyingKey::from_bytes(&point).map_err(|e| e.to_string())?;
    let created = seconds(&body[1..5]).ok_or("truncated key")?;
    // The newest certification of the key: (made, expiry span).
    let mut newest: Option<(u64, Option<u64>)> = None;
    for (tag, sig) in &packets[1..] {
        if *tag == 14 {
            // A subkey: what follows is its own.
            break;
        }
        let self_signature = *tag == 2
            && sig.first() == Some(&4)
            && sig
                .get(1)
                .is_some_and(|k| (0x10..=0x13).contains(k) || *k == 0x1F);
        if !self_signature {
            continue;
        }
        let (area, _) = hashed_area(sig)?;
        let (mut made, mut span) = (0, None);
        for (kind, data) in subpackets(area)? {
            match kind {
                2 => made = seconds(data).unwrap_or(0),
                9 => span = seconds(data),
                _ => {}
            }
        }
        if newest.is_none_or(|(m, _)| made >= m) {
            newest = Some((made, span));
        }
    }
    // An expiry span of 0 means none.
    let expires = newest
        .and_then(|(_, span)| span)
        .filter(|s| *s > 0)
        .map(|s| created + s);
    Ok(Key {
        key,
        created,
        expires,
    })
}

/// Checks the signature packet `body` over `data`; returns when it was
/// made (seconds after 1970).
fn check_signature(key: &VerifyingKey, data: &[u8], body: &[u8]) -> Result<u64, String> {
    // Version, type, key algorithm, hash algorithm, hashed subpackets.
    let [4, kind, algorithm, hash, ..] = *body else {
        return Err("not a version 4 signature".into());
    };
    if kind != 0x00 {
        return Err("not a signature of a binary file".into());
    }
    if algorithm != EDDSA {
        return Err("not an EdDSA signature".into());
    }
    let (area, hashed_end) = hashed_area(body)?;
    // When it was made: required, and part of what is signed.
    let made = subpackets(area)?
        .into_iter()
        .find_map(|(kind, data)| (kind == 2).then(|| seconds(data)).flatten())
        .ok_or("the signature does not say when it was made")?;
    let trailer_part = body.get(..hashed_end).ok_or("truncated signature")?;
    let rest = &body[hashed_end..];
    let (unhashed_len, rest) = rest.split_at_checked(2).ok_or("truncated signature")?;
    let unhashed_len = u16::from_be_bytes([unhashed_len[0], unhashed_len[1]]) as usize;
    let rest = rest.get(unhashed_len..).ok_or("truncated signature")?;
    let (left16, rest) = rest.split_at_checked(2).ok_or("truncated signature")?;
    let (r, rest) = mpi(rest)?;
    let (s, _) = mpi(rest)?;

    // The data, then the signature's own hashed part and its length.
    let mut trailer = trailer_part.to_vec();
    trailer.extend_from_slice(&[0x04, 0xFF]);
    trailer.extend_from_slice(&(hashed_end as u32).to_be_bytes());
    let digest: Vec<u8> = match hash {
        8 => Sha256::new()
            .chain_update(data)
            .chain_update(&trailer)
            .finalize()
            .to_vec(),
        10 => Sha512::new()
            .chain_update(data)
            .chain_update(&trailer)
            .finalize()
            .to_vec(),
        _ => return Err("the signature uses an unsupported hash".into()),
    };
    if digest[..2] != *left16 {
        return Err("the signature does not match the file".into());
    }
    let mut raw = [0u8; 64];
    for (part, at) in [(r, 0), (s, 32)] {
        if part.len() > 32 {
            return Err("bad signature numbers".into());
        }
        raw[at + 32 - part.len()..at + 32].copy_from_slice(part);
    }
    key.verify_strict(&digest, &Signature::from_bytes(&raw))
        .map_err(|_| "the signature does not match the file".to_string())?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMS: &[u8] = include_bytes!("../testdata/rc1-SHA256SUMS.txt");
    const SIG: &str = include_str!("../testdata/rc1-SHA256SUMS.txt.asc");

    const RELEASE_KEY: &str = RELEASE_KEYS[0];

    #[test]
    fn checks_a_real_release() {
        assert_eq!(verify(RELEASE_KEYS, SUMS, SIG), Ok(()));
    }

    #[test]
    fn reads_the_release_key_life() {
        // gpg --show-keys: made 2026-11-08, expires 2031-11-07.
        let key = public_key(&dearmor(RELEASE_KEY).unwrap()).unwrap();
        assert_eq!(key.created, 1_794_112_317);
        assert_eq!(key.expires, Some(1_951_792_317));
    }

    #[test]
    fn reads_the_next_release_key() {
        // gpg --show-keys: made 2026-12-06, expires 2028-12-05.
        let key = public_key(&dearmor(RELEASE_KEYS[1]).unwrap()).unwrap();
        assert_eq!(key.created, 1_796_538_948);
        assert_eq!(key.expires, Some(1_859_610_948));
        // Not the key that signed the sample: it is refused, and the list
        // still takes the release.
        assert!(verify(&[RELEASE_KEYS[1]], SUMS, SIG).is_err());
        assert_eq!(verify(RELEASE_KEYS, SUMS, SIG), Ok(()));
    }

    #[test]
    fn an_expired_key_signs_nothing() {
        let key = public_key(&dearmor(RELEASE_KEY).unwrap()).unwrap();
        let end = key.expires.unwrap();
        // The real signature, checked on the key's last day and after it.
        assert_eq!(verify_at(&[RELEASE_KEY], SUMS, SIG, end - 1), Ok(()));
        let late = verify_at(&[RELEASE_KEY], SUMS, SIG, end).unwrap_err();
        assert!(late.contains("expired"), "{late}");
        // Signatures made outside the key's life.
        assert!(key.valid(key.created - 1, key.created).is_err());
        assert!(key.valid(end, end - 1).is_err());
        assert!(key.valid(key.created, end - 1).is_ok());
        let forever = Key {
            expires: None,
            ..key
        };
        assert!(forever.valid(u64::from(u32::MAX), u64::MAX).is_ok());
    }

    #[test]
    fn any_listed_key_may_sign() {
        // A day after the key was made.
        let made = 1_794_200_000;
        assert_eq!(
            verify_at(&[RELEASE_KEY, RELEASE_KEY], SUMS, SIG, made),
            Ok(())
        );
        assert!(
            verify_at(&[], SUMS, SIG, made).is_err(),
            "no key, no release"
        );
    }

    #[test]
    fn refuses_changed_files_and_other_keys() {
        let mut changed = SUMS.to_vec();
        changed[0] ^= 1;
        assert!(verify(RELEASE_KEYS, &changed, SIG).is_err());
        assert!(verify(RELEASE_KEYS, b"", SIG).is_err());
        // A signature that is not the release key's: one bit of the
        // numbers flipped.
        let packets = dearmor(SIG).unwrap();
        let mut bent = packets.clone();
        let last = bent.len() - 5;
        bent[last] ^= 0x10;
        let armour = format!(
            "-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----\n",
            base64::engine::general_purpose::STANDARD.encode(&bent)
        );
        assert!(verify(RELEASE_KEYS, SUMS, &armour).is_err());
        assert!(verify(RELEASE_KEYS, SUMS, "nonsense").is_err());
        assert!(
            verify(&[SIG], SUMS, SIG).is_err(),
            "a signature is not a key"
        );
    }
}
