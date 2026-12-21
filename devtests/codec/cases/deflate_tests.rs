use super::util::*;
use crate::codec::deflate::*;

fn roundtrip(data: &[u8]) -> Vec<u8> {
    let c = zlib_compress(data);
    let d = zlib_decompress(&c).unwrap_or_else(|e| panic!("decompress failed ({} bytes in): {e}", data.len()));
    assert!(d == data, "round trip differs for {} bytes", data.len());
    c
}

/// Text-like, repetitive, random, zero and image-like sections mixed.
fn mixed_data(n: usize, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let words = ["the ", "quick ", "brown ", "fox ", "jumps ", "over ", "lazy ", "dog ", "\n", "plume "];
    let mut v = Vec::with_capacity(n);
    while v.len() < n {
        let len = 1000 + rng.below(60_000);
        match rng.below(5) {
            0 => (0..len / 5).for_each(|_| v.extend_from_slice(words[rng.below(words.len())].as_bytes())),
            1 => v.extend(rng.bytes(len)),
            2 => v.resize(v.len() + len, rng.byte()),
            3 => {
                let n = 1 + rng.below(300);
                let pat = rng.bytes(n);
                (0..len).for_each(|i| v.push(pat[i % pat.len()]));
            }
            _ => (0..len).for_each(|i| v.push(((i % 1024) / 4) as u8 ^ (i / 4096) as u8)),
        }
    }
    v.truncate(n);
    v
}

#[test]
fn checksums_match_known_values() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
    let data = Rng::new(7).bytes(10_007);
    for split in [0, 1, 7, 8, 9, 5000, 10_007] {
        assert_eq!(crc32_update(crc32(&data[..split]), &data[split..]), crc32(&data));
    }
    assert_eq!(adler32(b""), 1);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    // Long input exercises the modulo batching.
    assert_eq!(adler32(&vec![255u8; 100_000]), {
        let (mut a, mut b) = (1u64, 0u64);
        for _ in 0..100_000 {
            a = (a + 255) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16 | a) as u32
    });
}

#[test]
fn round_trips_edge_cases() {
    let mut rng = Rng::new(1);
    let window = rng.bytes(32768);
    let cases: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![255],
        b"ab".to_vec(),
        b"abc".to_vec(),
        vec![b'a'; 258],
        vec![b'a'; 259],
        vec![b'a'; 3 + 258 * 4],
        vec![0; 65535],
        vec![0; 65536],
        rng.bytes(65536 + 7),       // incompressible: several stored blocks
        [&window[..], &window[..]].concat(), // matches at distance exactly 32768
        (0..300_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect(),
    ];
    for c in &cases {
        roundtrip(c);
    }
    // Empty input gives the canonical 8-byte stream.
    assert_eq!(zlib_compress(&[]), [0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]);
}

#[test]
fn random_data_costs_almost_nothing_extra() {
    let data = Rng::new(2).bytes(200_000);
    let c = roundtrip(&data);
    // Stored blocks: 5 bytes per block of ~16 K symbols, i.e. about 0.03%.
    assert!(c.len() <= data.len() + data.len() / 2000 + 16, "random data grew to {}", c.len());
}

#[test]
fn repetitive_data_compresses_hard() {
    let zeros = vec![0u8; 1 << 20];
    let c = roundtrip(&zeros);
    assert!(c.len() < 2100, "1 MiB of zeros -> {} bytes", c.len());
    let pattern: Vec<u8> = b"abcdefgh".iter().cycle().take(1 << 20).copied().collect();
    let c = roundtrip(&pattern);
    assert!(c.len() < 2200, "1 MiB of a short pattern -> {} bytes", c.len());
    // Output is deterministic.
    assert_eq!(zlib_compress(&pattern), c);
}

#[test]
fn mixed_5mb_round_trip_and_python_zlib_agrees() {
    let dir = out_dir("deflate");
    let mut args = Vec::new();
    let mut rng = Rng::new(3);
    let inputs = vec![
        ("empty", vec![]),
        ("one", vec![42]),
        ("random", rng.bytes(100_000)),
        ("zeros", vec![0; 300_000]),
        ("mixed", mixed_data(5 << 20, 4)),
    ];
    for (name, data) in &inputs {
        let c = roundtrip(data);
        if *name == "mixed" {
            println!("mixed 5 MiB: {} -> {} bytes", data.len(), c.len());
            assert!(c.len() < data.len() * 6 / 10);
        }
        let (cp, rp) = (dir.join(format!("{name}.z")), dir.join(format!("{name}.raw")));
        std::fs::write(&cp, &c).unwrap();
        std::fs::write(&rp, data).unwrap();
        args.push(path_arg(&cp));
        args.push(path_arg(&rp));
    }
    let out = python("check_zlib.py", &args);
    assert!(out.starts_with("ok 5"), "{out}");
}

#[test]
fn inflates_cpython_zlib_streams() {
    let dir = out_dir("deflate_ref");
    let data = mixed_data(700_000, 5);
    let src = dir.join("ref_input.raw");
    std::fs::write(&src, &data).unwrap();
    for level in [0, 1, 6, 9] {
        let dst = dir.join(format!("ref_l{level}.z"));
        python("zlib_ref.py", &["compress".into(), path_arg(&src), path_arg(&dst), level.to_string()]);
        let z = std::fs::read(&dst).unwrap();
        assert_eq!(zlib_decompress(&z).expect("inflate CPython stream"), data, "level {level}");
    }
}

#[test]
fn decompress_limit_is_enforced() {
    let c = zlib_compress(&vec![7u8; 100_000]);
    assert!(zlib_decompress_limited(&c, 99_999).is_err());
    assert_eq!(zlib_decompress_limited(&c, 100_000).unwrap().len(), 100_000);
}

#[test]
fn corrupt_streams_are_rejected() {
    let data = mixed_data(50_000, 6);
    let c = zlib_compress(&data);
    for cut in [0, 1, 2, 3, 10, c.len() / 2, c.len() - 5, c.len() - 1] {
        assert!(zlib_decompress(&c[..cut]).is_err(), "truncated at {cut} accepted");
    }
    let mut bad = c.clone();
    let n = bad.len();
    bad[n - 1] ^= 1; // Adler-32
    assert!(zlib_decompress(&bad).is_err());
    assert!(zlib_decompress(&[0x78, 0x9C, 0xFF, 0xFF]).is_err());
    assert!(zlib_decompress(&[0x78, 0x9D, 0x03, 0x00]).is_err()); // header check
    assert!(zlib_decompress(&[0x79, 0x9C, 0x03, 0x00]).is_err());
}
