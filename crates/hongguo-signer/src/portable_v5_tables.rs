//! Public v04.10.03 portable playback profile constants (no account material).

pub(super) const SHA_SEEDS: [u32; 6] = [
    0xee47628f, 0xfea29f0d, 0xd48bffbe, 0xc463604f, 0x9d4a97c2, 0xe73bef7f,
];
pub(super) const SHA_SCHEDULES: [[usize; 11]; 6] = [
    [100, 4, 0, 2, 5, 6, 1, 3, 0, 7, 7],
    [96, 0, 5, 7, 2, 1, 3, 6, 5, 4, 2],
    [94, 3, 7, 0, 1, 2, 5, 6, 5, 4, 3],
    [97, 2, 6, 1, 5, 3, 4, 7, 1, 0, 4],
    [96, 1, 3, 4, 0, 6, 2, 5, 0, 7, 7],
    [99, 1, 6, 0, 3, 5, 2, 7, 5, 4, 6],
];
pub(super) const SHA_X: [u32; 64] = [
    0xebb64faf, 0x07aadcc2, 0xcf3187bf, 0xe01138ff, 0x6d0bfcff, 0x5a30a3be, 0xb41ad638, 0x34180eb8,
    0xf233eb6f, 0xb1a584cc, 0xccc30dc7, 0x47d1db51, 0xd55653de, 0x70a84fa1, 0x57473c12, 0xf76f0288,
    0x2c077f0a, 0xda0dcad0, 0xfbb86f6c, 0xfdc4cf00, 0x688a020d, 0xe676c6a6, 0x8cd6338b, 0x1a3c8d0e,
    0xcce8b06b, 0x6ad0ed0b, 0xa0522717, 0xdc71ac83, 0x2285db71, 0xd5b4dda6, 0x736f8650, 0x6560306c,
    0x617ce2a6, 0xe423417e, 0x0a40e143, 0x544e4032, 0x88dffb2a, 0x716c1ae0, 0x4c467a88, 0x05b23bb3,
    0xe1d0b866, 0xbaa3dcb8, 0xae3374d3, 0xc3381a50, 0x1702f75b, 0xfe6da368, 0xf0b4cf48, 0x4e0ffbb8,
    0x72aad10d, 0x26c53a3d, 0xf2bce0f6, 0xb4557581, 0x4a257fdd, 0x8c3182a2, 0xab0b3b86, 0x3d5dfb14,
    0x4f103634, 0xd37b52d7, 0x444eff16, 0xeb0a33d1, 0x6ca86f6e, 0x00284ba7, 0x08387cfa, 0x5fb37586,
];
pub(super) const SHA_V: [u32; 8] = [
    0x7aba4fc8, 0x67166507, 0x6403fa00, 0x340f512f, 0x3aab4d10, 0xb31d643a, 0xab4fabed, 0x804b3850,
];
pub(super) const SHA_MASK: [u32; 4] = [250, 69, 97, 215];
pub(super) const MD5_OI: [u32; 64] = [
    0xa7aefe20, 0x7149f1d6, 0x47e4ca07, 0xe9b58f67, 0x93b924de, 0xc614d0f5, 0x38afe0ef, 0xb2bbad73,
    0xe24444c3, 0x9d3aec9b, 0xdf7b37e4, 0xd8b16d40, 0xf8ac31b8, 0x76b9a90b, 0x31d833ee, 0x953fce64,
    0x353595a4, 0x4609c13b, 0x36925008, 0x8c6d0925, 0x5df5c177, 0x1cfbf52b, 0x8a4fa7f0, 0x114ca35e,
    0x8193f984, 0x7a7a8733, 0x316ab4d5, 0x3c20cfc9, 0xa6d84453, 0x3a18500c, 0x798ec47a, 0x97a76b28,
    0x66c4ff96, 0x51716443, 0x0dd2fc3b, 0xb5696da7, 0xbbeb3ac5, 0x5c53d204, 0xd32608ce, 0x7279b9ec,
    0xf4188ecf, 0xf7d793db, 0x332cc491, 0xab76ae15, 0x9bebe727, 0x18a01384, 0x5be9f8a7, 0x5f90a754,
    0x39b663c0, 0x36673c83, 0x7c92f514, 0x9d7d94d7, 0xe2e8d9aa, 0x5f7e9ea9, 0x7abd4551, 0x569e05da,
    0x40a25632, 0x3df5a9a5, 0xbab37d80, 0x454286dc, 0x3f5d4e78, 0x03d7b75d, 0xb1fe4af7, 0xa5ab26a3,
];
pub(super) const MD5_SEEDS: [u32; 5] = [0x98a37f5b, 0xe6efe002, 0xc11ad40f, 0xdd6c7f72, 0xa2a4da51];
pub(super) const MD5_TABLES: [[usize; 64]; 5] = [
    [
        8, 1, 12, 11, 9, 6, 0, 4, 13, 7, 3, 2, 10, 5, 14, 15, 8, 3, 6, 14, 11, 9, 15, 5, 0, 1, 10,
        13, 7, 4, 2, 12, 13, 3, 11, 1, 14, 11, 4, 12, 6, 8, 5, 7, 2, 9, 15, 10, 13, 7, 15, 3, 12,
        0, 6, 5, 5, 1, 4, 11, 2, 14, 9, 10,
    ],
    [
        9, 8, 13, 6, 10, 7, 14, 11, 0, 1, 2, 15, 12, 4, 5, 3, 9, 2, 7, 5, 6, 10, 3, 4, 14, 8, 12,
        0, 1, 11, 15, 13, 0, 2, 6, 8, 5, 6, 11, 13, 7, 9, 4, 1, 15, 10, 3, 12, 0, 1, 3, 2, 13, 14,
        7, 4, 4, 8, 11, 6, 15, 5, 10, 12,
    ],
    [
        10, 11, 7, 14, 9, 12, 2, 13, 3, 6, 15, 5, 0, 8, 1, 4, 10, 15, 12, 1, 14, 9, 4, 8, 2, 11, 0,
        3, 6, 13, 5, 7, 3, 15, 14, 11, 1, 14, 13, 7, 12, 10, 8, 6, 5, 9, 4, 0, 3, 6, 4, 15, 7, 2,
        12, 8, 8, 11, 13, 14, 5, 1, 9, 0,
    ],
    [
        7, 5, 11, 12, 6, 1, 15, 14, 13, 8, 4, 3, 9, 0, 10, 2, 7, 4, 1, 10, 12, 6, 2, 0, 15, 5, 9,
        13, 8, 14, 3, 11, 13, 4, 12, 5, 10, 12, 14, 11, 1, 7, 0, 8, 3, 6, 2, 9, 13, 8, 2, 4, 11,
        15, 1, 0, 0, 5, 14, 12, 3, 10, 6, 9,
    ],
    [
        5, 8, 3, 6, 4, 2, 0, 12, 10, 7, 15, 9, 13, 11, 1, 14, 5, 15, 2, 1, 6, 4, 14, 11, 0, 8, 13,
        10, 7, 12, 9, 3, 10, 15, 6, 8, 1, 6, 12, 3, 2, 5, 11, 7, 9, 4, 14, 13, 10, 7, 14, 15, 3, 0,
        2, 11, 11, 8, 12, 6, 9, 1, 4, 13,
    ],
];
pub(super) const MD5_INITIAL: [u32; 4] = [0x79e0f2fb, 0xc8b52570, 0xebc2f8cd, 0x7c104d93];
pub(super) const MD5_FINAL: [u32; 4] = [0x19be4866, 0xe85986b4, 0xe19b326e, 0x71d1d7d4];
pub(super) const MD5_MASK: [u32; 8] = [132, 150, 119, 157, 212, 21, 11, 248];
pub(super) const MD5_SHIFTS: [[u32; 16]; 4] = [
    [7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22],
    [5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20],
    [4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23],
    [6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21],
];
pub(super) const CIPHER_SCALARS: [u32; 4] = [0xbbb5de72, 0xd4638d5b, 0x92a5f73b, 0x89f8a1c9];
pub(super) const CIPHER_PERM: [[usize; 4]; 4] =
    [[2, 0, 3, 1], [1, 3, 2, 0], [3, 2, 1, 0], [2, 3, 1, 0]];
pub(super) const CIPHER_SHIFT: [[usize; 16]; 4] = [
    [8, 13, 6, 7, 0, 5, 10, 3, 12, 9, 2, 11, 4, 1, 14, 15],
    [4, 9, 2, 11, 12, 1, 6, 7, 8, 5, 14, 3, 0, 13, 10, 15],
    [12, 5, 2, 15, 8, 1, 14, 3, 4, 13, 10, 7, 0, 9, 6, 11],
    [8, 5, 2, 3, 12, 1, 10, 11, 4, 9, 14, 7, 0, 13, 6, 15],
];
pub(super) const CIPHER_SBOX: [&str; 4] = [
    "53290fe9e51f316f90f74a7e034d367784ab49237cd0135cdc632c322fd3be0e2624a417ecd9151a7ff64f60730a87f9445ec6ada2f865d22b696c4188f24c0df37b75510b939f6bc2fe6883e68bc8c722181ba0bdb08c9871b50c9a16b46eea8eed20ba4b8a14e0fcf1468dbbef05a93e5a9d7dcf06898635c1fd99f5de287a80c594daaab19b6279fbd75070cb52eb2555c456e39e7839853874e2f0013ac0b64742d8ca10e4b79c955de8b843ce4ed464a6a72ed508091c92e7b3eedd1e1dd12afac321618fa3d65f9167c982f43d66a53c6a1997585b346dbf9672ff37cdbc073b2dae11453304df00815476b2a13fccdb30b957a8acafe1274002485912",
    "38922563e36406d37a24100b7902a028044e218453c2a399199c9d13dc40c55ba67e502273850ebdc1a2e2188b8f2d9e3cb909b8c46a2a9f4a6dd93007eafa65b7b3a881aa908cc74f0ad76bbbb58617c37012ca05a469fd44e62eecf1e4272ce860c0ae5eadf99b20d8f0234174006f3f110d7657d01645d4eff8f71471cbfe1cb2f52648727bf3c9de55153e031b4d61757db63dbf7782eeafe9018a8891362fb14759ac32bab03b349aeb5a377c5156be4c8dfbe13a684bda39cf836697c894545fe0f2491acea9fc6252f4ff1e0fe72bd2df6e67a7f635e5bcc6d1a5dd951d89960887a18eb40c785cdb1f80ed42299333ab98cdd67f316cd54346585dcc",
    "d759fb722789b08807cc0fda293f7e5e1819bb0353517020b31d3d00374952bea2c421e862040a9ec892a05b266b7a0d0cc316f483b81af39715657ffe32ad8de0c13077646035236ee5363e5f900e9a7cf850a81cd9960b6df73317226f99eaa6fff15cec34acb98246639b918ab2851466a7cdfc4ad1b52c2ae95a58d3734e47ddd5b7560193f644ef9c408b7dee39b4d6aabf4de761e3252d4c7ba3843187745d55e6a5db05d42b45caed43c0c5d0b64bfa9d94a4a9d8f2f0e1a108dcfd288fd2bc1fc7bd675412138169cb09249875ba3b68cfb11180afae104fc9789571c6dfce02413886796ae21e3c488cc21b9f423a066c2eabf98e2fdeeb5776e4f5",
    "d09a515ba58cbbab3e37b09fd4f6d9244df80512e84cd7956be301cf64f1429d58577cc241f3a2c655144f81aaf95a4e108da894b38970561ae9002619fbbac91fa922ed202bfc62cb08e0de2a7f3631435f8b47c8a3c563b4db4071ce74c46da6fa696a9e282d1e825d663b93bfd56c48dce1884bb10fccea063929f746443fd830a4232e53da21a1f2d1bdfebc3a02c10a1b8ad31d04fd616590d272ac737e98eb33af60528716bee78ec0ee8699031177277d9cff32542c67caf5f44591681335ae0e178f3409a7803db83892dde5b9b7f0c750e24aef077badd678a09b850b84ec1597e4963cb5e675df1c0d6fb618496ecd76c35c798325590c2fb27a5e",
];
pub(super) const PLANES: [[usize; 8]; 8] = [
    [47, 6, 34, 19, 49, 56, 28, 13],
    [40, 7, 35, 20, 50, 57, 29, 14],
    [41, 0, 36, 21, 51, 58, 30, 15],
    [42, 1, 37, 22, 52, 59, 31, 8],
    [43, 2, 38, 23, 53, 60, 24, 9],
    [44, 3, 39, 16, 54, 61, 25, 10],
    [45, 4, 32, 17, 55, 62, 26, 11],
    [46, 5, 33, 18, 48, 63, 27, 12],
];
