//! Portable v04.10.03 playback signing profile used by the current mobile API.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rand::RngExt;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::medusa::xmxor;
use crate::portable_v5_tables as T;
use crate::primitives::{md5_raw, reverse_bits, sm3};

const MAGIC: [u8; 16] = [
    0x2d, 0x4b, 0x4f, 0xca, 0x49, 0x75, 0x0d, 0x43, 0x3f, 0xb5, 0xae, 0x2c, 0x22, 0x6d, 0xcc, 0x56,
];
const MATERIAL: [u8; 32] = [
    0xb2, 0x3c, 0x2a, 0x47, 0x0a, 0x20, 0xd1, 0x05, 0xdc, 0x3f, 0x8c, 0x44, 0x38, 0xf8, 0x27, 0x2e,
    0xd4, 0x6d, 0x6c, 0x89, 0xff, 0xdc, 0xde, 0xdd, 0x51, 0x08, 0x69, 0x8d, 0x26, 0xe9, 0x48, 0x9d,
];
const CONFIG: &str = "646637794";
const SDK: &str = "v04.10.03-ml-android";
const SDK_CODE: u32 = 0x040a_0300;
static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Signed {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~*".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn read32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}
fn read64(data: &[u8], at: usize) -> u64 {
    let mut b = [0; 8];
    b.copy_from_slice(&data[at..at + 8]);
    u64::from_le_bytes(b)
}
fn mix(mut state: u32, data: &[u8]) -> u32 {
    for (i, byte) in data.iter().enumerate() {
        state = if i & 1 == 0 {
            (state >> 4) ^ state ^ (state << 6) ^ u32::from(*byte)
        } else {
            !((state >> 7) ^ state ^ ((state << 12) | u32::from(*byte)))
        };
    }
    state
}

fn raw_checksum(data: &[u8], mut e: u32, count: usize) -> u32 {
    for i in 0..count.min(data.len()) {
        let n = if i & 1 == 0 {
            (e >> 3) ^ e
        } else {
            (e >> 5) ^ e
        };
        let d = u32::from(data[i]);
        e = if i & 1 == 0 {
            (d ^ (e << 7)) ^ n
        } else {
            !(d | (e << 11)) ^ n
        };
    }
    e
}

fn sha_head(q: &[u8; 32], m: &[u8], epoch: u32, selector: u32) -> [u8; 16] {
    let profile = (selector / 3) as usize;
    let seed = T::SHA_SEEDS[profile];
    let f = seed.wrapping_add(epoch).wrapping_add(1) & 255;
    let h = seed.wrapping_add(epoch);
    let x: Vec<u32> = T::SHA_X.iter().map(|v| v.rotate_right(f & 31)).collect();
    let y = h.wrapping_add(2) & 7;
    let mut mask = [0u8; 4];
    for i in 0..4 {
        mask[i] = (((T::SHA_MASK[i] | (T::SHA_MASK[i] << 8)) >> y) & 255) as u8;
    }
    let mut input = [0u8; 64];
    input[..32].copy_from_slice(q);
    input[32..48].copy_from_slice(&m[..16]);
    input[48..52].copy_from_slice(&epoch.to_le_bytes());
    input[52..56].copy_from_slice(&mask);
    input[62] = 1;
    input[63] = 0xa0;
    let mut words = [0u32; 128];
    for i in 0..16 {
        words[i] = u32::from_be_bytes(input[i * 4..i * 4 + 4].try_into().unwrap());
    }
    let mut g = words[0];
    for k in 0..112 {
        let t = words[k + 1];
        let b = words[k + 14];
        let a = t.rotate_left(14) ^ t.rotate_left(25) ^ (t >> 3);
        let d = b.rotate_left(13) ^ b.rotate_left(15) ^ (b >> 10);
        words[16 + k] = g.wrapping_add(words[k + 9]).wrapping_add(a).wrapping_add(d);
        g = t;
    }
    let mut v = [0u32; 8];
    for i in 0..8 {
        v[i] = T::SHA_V[i].rotate_right(h & 31);
    }
    let s = &T::SHA_SCHEDULES[profile];
    let mut r = v;
    for k in 0..s[0] as u32 {
        let t = seed.wrapping_add(k);
        let b = words[(t & 127) as usize];
        let a = ((r[s[3]] ^ r[s[4]]) & r[s[1]]) ^ r[s[3]];
        let d = r[s[1]].rotate_left(26) ^ r[s[1]].rotate_left(21) ^ r[s[1]].rotate_left(7);
        let w = b
            .wrapping_add(a)
            .wrapping_add(d)
            .wrapping_add(x[(t & 63) as usize])
            .wrapping_add(r[s[5]]);
        let hh = r[s[2]].rotate_left(30) ^ r[s[2]].rotate_left(19) ^ r[s[2]].rotate_left(10);
        let o = (r[s[2]] & r[s[6]]) | ((r[s[2]] | r[s[6]]) & r[s[7]]);
        let p = hh.wrapping_add(o);
        let qv = r[s[9]];
        let last = r[7];
        r.copy_within(0..7, 1);
        r[0] = last;
        r[s[10]] = p.wrapping_add(w);
        r[s[8]] = qv.wrapping_add(w);
    }
    let mut block = [0u8; 32];
    for i in 0..8 {
        block[i * 4..i * 4 + 4].copy_from_slice(&r[i].wrapping_add(v[i]).to_be_bytes());
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = block[i] ^ block[i + 16];
    }
    out
}

fn md5_step(
    round: usize,
    e: u32,
    t: u32,
    n: u32,
    i: u32,
    word: u32,
    shift: u32,
    constant: u32,
) -> u32 {
    let f = match round {
        0 => (t & n) | ((!t) & i),
        1 => (t & i) | (n & !i),
        2 => t ^ n ^ i,
        _ => n ^ (t | !i),
    };
    t.wrapping_add(
        e.wrapping_add(f)
            .wrapping_add(word)
            .wrapping_add(constant)
            .rotate_left(shift),
    )
}

fn md5_head(q: &[u8; 32], m: &[u8], epoch: u32, selector: u32) -> [u8; 16] {
    let mapped = (selector & 13) * 86;
    let profile = (((mapped >> 15) & 255) + ((mapped >> 8) & 255)) as usize;
    let seed = T::MD5_SEEDS[profile];
    let s = seed.wrapping_add(epoch).wrapping_add(1) & 255;
    let e = seed.wrapping_add(epoch);
    let f = e.wrapping_add(5) & 7;
    let mut data = [0u8; 64];
    data[..32].copy_from_slice(q);
    data[32..48].copy_from_slice(&m[..16]);
    data[48..52].copy_from_slice(&epoch.to_le_bytes());
    for i in 0..8 {
        data[52 + i] = (((T::MD5_MASK[i] | (T::MD5_MASK[i] << 8)) >> f) & 255) as u8;
    }
    data[60] = 0xa0;
    data[61] = 1;
    let constants: Vec<u32> = T::MD5_OI.iter().map(|v| v.rotate_right(s & 31)).collect();
    let initial: Vec<u32> = T::MD5_INITIAL
        .iter()
        .map(|v| v.rotate_right(e & 31))
        .collect();
    let finals: Vec<u32> = T::MD5_FINAL
        .iter()
        .map(|v| v.rotate_right((e.wrapping_add(6)) & 255 & 31))
        .collect();
    let mut words = [0u32; 16];
    for i in 0..16 {
        words[i] = read32(&data, i * 4);
    }
    let (mut u, mut v, mut h, mut d) = (initial[0], initial[1], initial[2], initial[3]);
    let table = &T::MD5_TABLES[profile];
    for round in 0..4 {
        for g in 0..16 {
            let idx = round * 16 + g;
            let word = words[table[idx]];
            let sh = T::MD5_SHIFTS[round][g];
            let c = constants[idx];
            match g & 3 {
                0 => u = md5_step(round, u, v, h, d, word, sh, c),
                1 => d = md5_step(round, d, u, v, h, word, sh, c),
                2 => h = md5_step(round, h, d, u, v, word, sh, c),
                _ => v = md5_step(round, v, h, d, u, word, sh, c),
            }
        }
    }
    let mut out = [0u8; 16];
    let vals = [
        initial[0].wrapping_add(u) ^ finals[0],
        initial[1].wrapping_add(v) ^ finals[1],
        initial[2].wrapping_add(h) ^ finals[2],
        initial[3].wrapping_add(d) ^ finals[3],
    ];
    for i in 0..4 {
        out[i * 4..i * 4 + 4].copy_from_slice(&vals[i].to_le_bytes());
    }
    out
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v & !0x7f != 0 {
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
    out.push(v as u8);
}
fn put_sint(out: &mut Vec<u8>, field: u64, value: u64) {
    put_varint(out, field << 3);
    put_varint(out, (value << 1) ^ ((value as i64 >> 63) as u64));
}
fn put_bytes(out: &mut Vec<u8>, field: u64, value: &[u8]) {
    put_varint(out, field << 3 | 2);
    put_varint(out, value.len() as u64);
    out.extend_from_slice(value);
}
fn proto(
    digest: &[u8; 20],
    query: &[u8; 32],
    nonce: u32,
    epoch: u32,
    device: &str,
    counter: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    put_bytes(&mut out, 1, &MAGIC);
    put_sint(&mut out, 2, 5);
    put_sint(&mut out, 3, u64::from(nonce));
    put_bytes(&mut out, 4, b"8662");
    put_bytes(&mut out, 5, device.as_bytes());
    put_bytes(&mut out, 6, CONFIG.as_bytes());
    put_bytes(&mut out, 8, SDK.as_bytes());
    put_sint(&mut out, 9, u64::from(SDK_CODE));
    put_bytes(&mut out, 10, &[0; 8]);
    put_sint(&mut out, 12, u64::from(epoch));
    put_bytes(&mut out, 13, digest);
    put_bytes(&mut out, 14, &query[..6]);
    let mut state = Vec::new();
    put_sint(&mut state, 1, u64::from(counter));
    for field in [2, 3, 5] {
        put_sint(&mut state, field, 694367);
    }
    put_bytes(&mut out, 15, &state);
    put_sint(&mut out, 17, u64::from(epoch));
    out
}

fn extract(data: &[u8]) -> [u8; 31] {
    let mut out = [0u8; 31];
    let mut index = 0;
    let words = data.len() / 8;
    for mapping in T::PLANES {
        for word in 0..words {
            let mut value = 0u8;
            for d in 0..8 {
                let bit = mapping[d];
                value |= ((data[word * 8 + bit / 8] >> (bit & 7)) & 1) << d;
            }
            out[index] = value;
            index += 1;
            if index == 31 {
                return out;
            }
        }
    }
    out
}
fn embed(data: &[u8], coded: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    let mut index = 0;
    let words = data.len() / 8;
    'outer: for mapping in T::PLANES {
        for word in 0..words {
            for d in 0..8 {
                let bit = mapping[d];
                let at = word * 8 + bit / 8;
                let mask = 1u8 << (bit & 7);
                let value = ((coded[index] >> d) & 1) * mask;
                out[at] = (out[at] & !mask) | value;
            }
            index += 1;
            if index == 31 {
                break 'outer;
            }
        }
    }
    out
}
fn expand(key: &[u8], sbox: &[u8], scalar: u32) -> [u8; 48] {
    let mut out = [0u8; 48];
    for i in 0..16 {
        out[i] = key[i] ^ (scalar >> ((i % 4) * 8)) as u8;
    }
    let mut counter = 8u32;
    for word in 4..12 {
        let p = 4 * (word - 1);
        let (mut a, mut b, mut c, mut d) = (out[p], out[p + 1], out[p + 2], out[p + 3]);
        if word % 4 == 0 {
            let (oa, ob, oc, od) = (a, b, c, d);
            a = ((scalar >> (counter & 24)) as u8) ^ sbox[ob as usize];
            b = sbox[oc as usize];
            c = sbox[od as usize];
            d = sbox[oa as usize];
        }
        counter += 2;
        out[p + 4] = a ^ out[p - 12];
        out[p + 5] = b ^ out[p - 11];
        out[p + 6] = c ^ out[p - 10];
        out[p + 7] = d ^ out[p - 9];
    }
    out
}
fn xtime(v: u32) -> u32 {
    ((v << 1) ^ if v & 128 != 0 { 27 } else { 0 }) & 255
}
fn add_key(state: &mut [u32; 16], expanded: &[u8; 48], perm: &[usize; 4], start: usize) {
    for r in 0..4 {
        for c in 0..4 {
            state[r * 4 + c] ^= u32::from(expanded[(start + r) * 4 + perm[c]]);
        }
    }
}
fn block(data: &[u8], key: &[u8], profile: usize) -> [u8; 16] {
    let sbox = hex::decode(T::CIPHER_SBOX[profile]).unwrap();
    let expanded = expand(key, &sbox, T::CIPHER_SCALARS[profile]);
    let perm = &T::CIPHER_PERM[profile];
    let middle = perm;
    let shift = &T::CIPHER_SHIFT[profile];
    let mut state = [0u32; 16];
    for i in 0..16 {
        state[i] = u32::from(data[i]);
    }
    add_key(&mut state, &expanded, perm, 0);
    for round in 1..=2 {
        let mut next = [0u32; 16];
        for i in 0..16 {
            next[i] = u32::from(sbox[state[shift[i]] as usize]);
        }
        state = next;
        if round == 1 {
            let mut mixed = [0u32; 16];
            for i in 0..16 {
                mixed[i] = state[(i / 4) * 4 + middle[i % 4]];
            }
            state = mixed;
            for c in 0..4 {
                let total = state[c] ^ state[4 + c] ^ state[8 + c] ^ state[12 + c];
                let first = state[c];
                for r in 0..3 {
                    state[r * 4 + c] ^= total ^ xtime(state[r * 4 + c] ^ state[(r + 1) * 4 + c]);
                }
                state[12 + c] ^= total ^ xtime(state[12 + c] ^ first);
            }
        }
        add_key(&mut state, &expanded, perm, round * 4);
    }
    let mut out = [0u8; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[r * 4 + c] = (state[r * 4 + c] ^ u32::from(expanded[(4 + r) * 4 + c])) as u8;
        }
    }
    out
}
fn cipher(data: &[u8], key: &[u8; 16], iv: &[u8; 16], profile: usize) -> Vec<u8> {
    let pad = 16 - data.len() % 16;
    let mut input = data.to_vec();
    input.resize(data.len() + pad, pad as u8);
    let mut out = Vec::new();
    let mut prev = *iv;
    for chunk in input.as_chunks::<16>().0 {
        let mut b = [0u8; 16];
        for i in 0..16 {
            b[i] = chunk[i] ^ prev[i];
        }
        prev = block(&b, key, profile);
        out.extend_from_slice(&prev);
    }
    out
}

fn medusa(
    _query: &str,
    q: &[u8; 32],
    _m: &[u8],
    digest: &[u8; 20],
    p: &[u8],
    nonce: u32,
    r2: u32,
    epoch: u32,
) -> String {
    let mut stream = Vec::with_capacity(68);
    stream.extend_from_slice(&MATERIAL);
    stream.extend_from_slice(&nonce.to_le_bytes());
    stream.extend_from_slice(&MATERIAL);
    let hash = sm3(&stream);
    let high = (nonce >> 16) & 255;
    let key_val = !(((high << 11) | (nonce >> 24)) ^ (high >> 5) ^ high);
    let key = key_val.to_le_bytes();
    let mut mixed = vec![0u8; 8];
    mixed.extend_from_slice(&xmxor(p, &hash));
    mixed.reverse();
    for (i, b) in mixed.iter_mut().enumerate() {
        *b ^= key[3 - (i & 3)];
    }
    let flags = (u32::from(q[0] & 63) << 14) | 0x18000001 | (u32::from(digest[0] & 63) << 8);
    let mut data = Vec::with_capacity(mixed.len() + 11);
    data.push((raw_checksum(&MATERIAL, 0, MATERIAL.len()) & 255) as u8);
    data.extend_from_slice(&r2.to_le_bytes());
    data.extend_from_slice(&flags.to_le_bytes());
    data.extend_from_slice(&mixed);
    data.push((nonce >> 16) as u8);
    data.push((nonce >> 24) as u8);
    let extracted = extract(&data);
    let coded = cipher(
        &extracted,
        &md5_raw(&MATERIAL[..16]),
        &md5_raw(&MATERIAL[16..]),
        (epoch & 3) as usize,
    );
    let mut header = [0u8; 20];
    header[0] = 5;
    header[4..20].copy_from_slice(&MAGIC);
    for chunk in header.as_chunks_mut::<4>().0 {
        let v = u32::from_le_bytes(*chunk) ^ epoch;
        chunk.copy_from_slice(&v.to_le_bytes());
    }
    let mut out = header.to_vec();
    out.extend_from_slice(&[nonce as u8, (nonce >> 8) as u8, 0, (coded.len() - 31) as u8]);
    out.extend_from_slice(&coded[31..]);
    out.extend_from_slice(&embed(&data, &coded));
    STANDARD.encode(out)
}

fn gorgon(query: &str, m: &[u8], epoch: u32, rand: u32) -> String {
    let q = md5_raw(query.as_bytes());
    let mut input = [0u8; 20];
    input[..4].copy_from_slice(&q[..4]);
    input[4..8].copy_from_slice(&m[..4]);
    input[12..16].copy_from_slice(&SDK_CODE.to_le_bytes());
    input[16..20].copy_from_slice(&epoch.to_be_bytes());
    let key = [74u8, 64, 22, (rand >> 8) as u8, 71, 108, 1, rand as u8];
    let mut state = [0u8; 256];
    for i in 0..256 {
        state[i] = i as u8;
    }
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + usize::from(state[i]) + usize::from(key[i % 8])) & 255;
        state[i] = state[j];
    }
    let mut transformed = [0u8; 20];
    let mut cursor = 0usize;
    j = 0;
    for i in 0..20 {
        cursor += 1;
        j += usize::from(state[cursor]);
        let c = state[j & 255];
        state[cursor] = c;
        transformed[i] = input[i] ^ state[(usize::from(c) * 2) & 255];
    }
    for i in 0..20 {
        let byte = transformed[i];
        let rotated = (byte >> 4) | (byte << 4);
        let next = if i + 1 < 20 {
            transformed[i + 1]
        } else {
            transformed[0]
        };
        transformed[i] = !(reverse_bits(next ^ rotated) ^ 20);
    }
    let mut packet = [0u8; 26];
    packet[..6].copy_from_slice(&[0x84, 0x04, rand as u8, (rand >> 8) as u8, 0x40, 0x01]);
    packet[6..].copy_from_slice(&transformed);
    packet.iter().map(|b| format!("{b:02x}")).collect()
}

fn helios(epoch: u32, random: u32) -> String {
    let mut seed = Vec::with_capacity(8);
    seed.extend_from_slice(&random.to_le_bytes());
    seed.extend_from_slice(b"8662");
    let hex = md5_raw(&seed)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let raw = hex.as_bytes();
    let o = [
        read64(raw, 0),
        read64(raw, 8),
        read64(raw, 16),
        read64(raw, 24),
    ];
    let mut a = [0u64; 35];
    let (mut c, mut s, mut q0, mut q1) = (o[0], o[1], o[2], o[3]);
    a[0] = o[0];
    for d in 0..34 {
        let x = s.rotate_right(8).wrapping_add(c) ^ d as u64;
        let next = x ^ c.rotate_right(61);
        a[d + 1] = next;
        s = q0;
        q0 = q1;
        q1 = x;
        c = next;
    }
    let message = format!("{epoch}-{CONFIG}-8662");
    let pad = 16 - message.len() % 16;
    let mut padded = message.into_bytes();
    padded.resize(padded.len() + pad, pad as u8);
    let mut out = random.to_le_bytes().to_vec();
    for chunk in padded.as_chunks::<16>().0 {
        let mut x = read64(chunk, 0);
        let mut y = read64(chunk, 8);
        for round in &a[..34] {
            y = *round ^ x.wrapping_add(y.rotate_right(8));
            x = y ^ x.rotate_right(61);
        }
        out.extend_from_slice(&x.to_le_bytes());
        out.extend_from_slice(&y.to_le_bytes());
    }
    STANDARD.encode(out)
}

/// Sign the raw JSON body and ordered identity query using the portable V5 profile.
pub fn sign(
    base: &str,
    query: &[(&str, String)],
    body: &[u8],
    now_ms: u64,
    device_id: &str,
) -> Result<Signed, &'static str> {
    let mut rng = rand::rng();
    let entropy = [
        rng.random::<u32>() & 0x7fff_ffff,
        rng.random::<u32>() & 0x7fff_ffff,
        rng.random::<u32>() & 0x7fff_ffff,
        u32::from(rng.random_range(0..=u16::MAX)),
        rng.random::<u32>(),
    ];
    sign_with_entropy(base, query, body, now_ms, device_id, entropy)
}

pub fn sign_with_entropy(
    base: &str,
    query: &[(&str, String)],
    body: &[u8],
    now_ms: u64,
    device_id: &str,
    entropy: [u32; 5],
) -> Result<Signed, &'static str> {
    if device_id.len() < 10
        || device_id.len() > 24
        || !device_id.bytes().all(|b| b.is_ascii_digit())
        || device_id.starts_with('0')
    {
        return Err("invalid device_id");
    }
    let mut prefix = String::new();
    for (k, v) in query {
        if !prefix.is_empty() {
            prefix.push('&');
        }
        prefix.push_str(&encode(k));
        prefix.push('=');
        prefix.push_str(&encode(v));
    }
    let epoch = (now_ms / 1000) as u32;
    let m = md5_raw(body);
    let base_query = format!("{prefix}&ts={epoch}");
    let mut final_query = String::new();
    let mut q = [0u8; 32];
    let mut selector = 0u32;
    let mut ticket = 0u64;
    for offset in 0..32 {
        let t = now_ms + offset;
        let candidate = format!("{base_query}&_rticket={t}");
        let digest = sm3(candidate.as_bytes());
        let mut state = mix(539_167_016, &digest);
        state = mix(state, &m);
        state = mix(state, &epoch.to_le_bytes());
        selector = state & 15;
        if selector % 3 != 1 {
            final_query = candidate;
            q = digest;
            ticket = t;
            break;
        }
    }
    if final_query.is_empty() {
        return Err("unable to tune ticket");
    }
    let head = if selector.is_multiple_of(3) {
        sha_head(&q, &m, epoch, selector)
    } else {
        md5_head(&q, &m, epoch, selector)
    };
    let mut checksum = raw_checksum(&head, 539_100_192, 8);
    checksum = (checksum & !4 & !32) ^ 0x01000000;
    let mut digest = [0u8; 20];
    digest[..16].copy_from_slice(&head);
    digest[16..].copy_from_slice(&checksum.to_le_bytes());
    let [r1, r2, nonce, gorgon_random, helios_random] = entropy;
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    if counter >= i32::MAX as u32 {
        return Err("counter exhausted");
    }
    let p = proto(&digest, &q, r1, epoch, device_id, counter);
    let medusa = medusa(&final_query, &q, &m, &digest, &p, r2, nonce, epoch);
    let gorgon = gorgon(&final_query, &m, epoch, gorgon_random);
    let helios = helios(epoch, helios_random);
    let khronos = epoch.to_string();
    let argus = STANDARD.encode(epoch.to_le_bytes());
    let ladon = STANDARD.encode(epoch.to_be_bytes());
    let stub: String = m.iter().map(|b| format!("{b:02X}")).collect();
    let headers = vec![
        ("x-khronos", khronos),
        ("x-ladon", ladon),
        ("x-argus", argus),
        ("x-helios", helios),
        ("x-gorgon", gorgon),
        ("x-medusa", medusa),
        ("x-ss-stub", stub),
        ("x-ss-req-ticket", ticket.to_string()),
    ];
    Ok(Signed {
        url: format!("{base}?{final_query}"),
        headers,
    })
}
