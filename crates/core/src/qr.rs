//! QR codes for short addresses: bytes, medium error correction, up to 106 characters.

/// Bytes of error correction for each block, and how many blocks share how many bytes. Versions 1 to 6.
const PLAN: [(usize, usize, usize); 6] = [(10, 1, 16), (16, 1, 28), (26, 1, 44), (18, 2, 32), (24, 2, 43), (16, 4, 27)];
/// The two bits that say "medium".
const MEDIUM: u32 = 0;

#[derive(Clone, Debug, PartialEq)]
pub struct Qr {
    pub size: usize,
    dark: Vec<bool>,
}

impl Qr {
    /// `None` when the text is too long.
    pub fn new(text: &str) -> Option<Qr> {
        let (version, plan) = (1..).zip(PLAN).find(|(_, p)| p.1 * p.2 >= text.len() + 2)?;
        let bits = spread(&fill(text.as_bytes(), plan.1 * plan.2), plan);
        let (blank, taken) = frame(version);
        (0..8)
            .map(|mask| {
                let mut q = blank.clone();
                q.write(&taken, &bits, mask);
                q.format(mask);
                q
            })
            .min_by_key(Qr::penalty)
    }
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }
    /// The dark modules of a row, side by side as one: where they begin, and how many they are.
    pub fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        self.together(|x| self.dark(x, y))
    }
    /// The same for what is dark in this row and in the next one too: drawn over the line between the two, it leaves no light there.
    pub fn joins(&self, y: usize) -> Vec<(usize, usize)> {
        self.together(|x| y + 1 < self.size && self.dark(x, y) && self.dark(x, y + 1))
    }
    fn together(&self, dark: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = vec![];
        for x in (0..self.size).filter(|x| dark(*x)) {
            match out.last_mut() {
                Some(r) if r.0 + r.1 == x => r.1 += 1,
                _ => out.push((x, 1)),
            }
        }
        out
    }
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
    }

    /// Up and down in columns of two, from the right, around everything that has its place already.
    fn write(&mut self, taken: &[bool], bits: &[u8], mask: usize) {
        let (n, mut i) = (self.size, 0);
        let columns = (0..n).rev().filter(|x| if *x > 6 { x % 2 == 0 } else { x % 2 == 1 });
        for (turn, right) in columns.enumerate() {
            for k in 0..n {
                let y = if turn % 2 == 0 { n - 1 - k } else { k };
                for x in [right, right - 1] {
                    if taken[y * n + x] {
                        continue;
                    }
                    // A few modules may be left over at the end.
                    let bit = bits.get(i / 8).is_some_and(|b| b >> (7 - i % 8) & 1 == 1);
                    i += 1;
                    self.set(x, y, bit != masked(mask, x, y));
                }
            }
        }
    }
    /// Which correction and mask it has, twice.
    fn format(&mut self, mask: usize) {
        let (n, data) = (self.size, MEDIUM << 3 | mask as u32);
        let rest = (0..10).fold(data, |r, _| (r << 1) ^ ((r >> 9 & 1) * 0x537));
        let bits = (data << 10 | rest) ^ 0x5412;
        for i in 0..15 {
            let on = bits >> i & 1 == 1;
            // Past the timing lines, which are in the way at 6.
            let (x, y) = match i {
                0..=5 => (8, i),
                6..=7 => (8, i + 1),
                8 => (7, 8),
                _ => (14 - i, 8),
            };
            self.set(x, y, on);
            let (x, y) = if i < 8 { (n - 1 - i, 8) } else { (8, n - 15 + i) };
            self.set(x, y, on);
        }
        self.set(8, n - 8, true);
    }
    /// How hard it is to read: long lines, blocks, what looks like a corner, and too much of one colour.
    fn penalty(&self) -> usize {
        let n = self.size;
        let mut sum = 0;
        for turned in [false, true] {
            let at = |x: usize, y: usize| if turned { self.dark(y, x) } else { self.dark(x, y) };
            for y in 0..n {
                let (mut run, mut last) = (0, 0u32);
                for x in 0..n {
                    run = if x > 0 && at(x, y) == at(x - 1, y) { run + 1 } else { 1 };
                    sum += match run {
                        5 => 3,
                        6.. => 1,
                        _ => 0,
                    };
                    last = (last << 1 | at(x, y) as u32) & 0x7FF;
                    if x >= 10 && (last == 0b101_1101_0000 || last == 0b000_0101_1101) {
                        sum += 40;
                    }
                }
            }
        }
        for y in 1..n {
            for x in 1..n {
                let c = self.dark(x, y);
                if c == self.dark(x - 1, y) && c == self.dark(x, y - 1) && c == self.dark(x - 1, y - 1) {
                    sum += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        sum + (dark * 100 / (n * n)).abs_diff(50) / 5 * 10
    }
}

fn masked(mask: usize, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

/// What is the same in every code of that size, and which modules that takes.
fn frame(version: usize) -> (Qr, Vec<bool>) {
    let n = 17 + 4 * version;
    let mut q = Qr { size: n, dark: vec![false; n * n] };
    let mut taken = vec![false; n * n];
    for i in 0..n {
        for (x, y) in [(i, 6), (6, i)] {
            q.set(x, y, i % 2 == 0);
            taken[y * n + x] = true;
        }
    }
    // The corners with the light line around them, and room for the format beside them.
    for (cx, cy) in [(3, 3), (n - 4, 3), (3, n - 4)] {
        for y in 0..n {
            for x in 0..n {
                let far = x.abs_diff(cx).max(y.abs_diff(cy));
                if far <= 4 {
                    q.set(x, y, far != 2 && far != 4);
                    taken[y * n + x] = true;
                }
            }
        }
    }
    for i in 0..9 {
        taken[i * n + 8] = true;
        taken[8 * n + i] = true;
    }
    for i in n - 8..n {
        taken[i * n + 8] = true;
        taken[8 * n + i] = true;
    }
    if version > 1 {
        let c = n - 7;
        for y in c - 2..=c + 2 {
            for x in c - 2..=c + 2 {
                q.set(x, y, x.abs_diff(c).max(y.abs_diff(c)) != 1);
                taken[y * n + x] = true;
            }
        }
    }
    (q, taken)
}

/// The text with its length before it, and filled up to all the room there is.
fn fill(text: &[u8], room: usize) -> Vec<u8> {
    // Four bits for "bytes", eight for the length, then everything is half a byte off.
    let mut out = vec![0x40 | (text.len() >> 4) as u8];
    let mut half = (text.len() << 4) as u8;
    for b in text {
        out.push(half | b >> 4);
        half = b << 4;
    }
    out.push(half);
    out.extend([0xEC, 0x11].into_iter().cycle().take(room - out.len()));
    out
}
/// Each block with its correction, and all of them woven into each other, so that a stain hurts none too much.
fn spread(data: &[u8], (ecc, blocks, each): (usize, usize, usize)) -> Vec<u8> {
    let blocks: Vec<&[u8]> = data.chunks(each).take(blocks).collect();
    let rests: Vec<Vec<u8>> = blocks.iter().map(|b| correction(b, ecc)).collect();
    let data = (0..each).flat_map(|i| blocks.iter().map(move |b| b[i]));
    data.chain((0..ecc).flat_map(|i| rests.iter().map(move |r| r[i]))).collect()
}

fn times(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0u8, |r, i| (r << 1) ^ ((r >> 7) * 0x1D) ^ ((b >> i & 1) * a))
}
fn correction(data: &[u8], n: usize) -> Vec<u8> {
    // The product of (x - 2^i), highest power left out.
    let mut by = vec![0u8; n];
    by[n - 1] = 1;
    let mut root = 1;
    for _ in 0..n {
        for i in 0..n {
            by[i] = times(by[i], root) ^ by.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0u8; n];
    for b in data {
        let k = b ^ rest[0];
        rest.rotate_left(1);
        rest[n - 1] = 0;
        rest.iter_mut().zip(&by).for_each(|(r, g)| *r ^= times(*g, k));
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a code the way a phone does once it has found the modules.
    fn read(q: &Qr) -> String {
        let n = q.size;
        let version = (n - 17) / 4;
        let (ecc, blocks, each) = PLAN[version - 1];
        let format = (0..15).fold(0u32, |f, i| {
            let (x, y) = match i {
                0..=5 => (8, i),
                6..=7 => (8, i + 1),
                8 => (7, 8),
                _ => (14 - i, 8),
            };
            f | (q.dark(x, y) as u32) << i
        });
        let mask = ((format ^ 0x5412) >> 10 & 7) as usize;
        assert_eq!((format ^ 0x5412) >> 13, MEDIUM);
        let (_, taken) = frame(version);
        let (mut bits, mut up, mut x) = (vec![], true, n as isize - 1);
        while x > 0 {
            if x == 6 {
                x -= 1;
            }
            for k in 0..n {
                let y = if up { n - 1 - k } else { k };
                for x in [x as usize, x as usize - 1] {
                    if !taken[y * n + x] {
                        bits.push(q.dark(x, y) != masked(mask, x, y));
                    }
                }
            }
            (up, x) = (!up, x - 2);
        }
        let bytes: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|b| b.iter().fold(0, |v, b| v << 1 | *b as u8)).collect();
        assert_eq!(bytes.len(), blocks * (each + ecc), "version {version}");
        let mut data = vec![];
        for b in 0..blocks {
            let block: Vec<u8> = (0..each + ecc).map(|i| bytes[i * blocks + b]).collect();
            // Right when every power of two is a root.
            let mut root = 1;
            for _ in 0..ecc {
                assert_eq!(block.iter().fold(0, |v, c| times(v, root) ^ c), 0);
                root = times(root, 2);
            }
            data.extend_from_slice(&block[..each]);
        }
        let half = |i: usize| data[i / 2] >> (4 - i % 2 * 4) & 15;
        assert_eq!(half(0), 4);
        let len = (half(1) << 4 | half(2)) as usize;
        String::from_utf8((0..len).map(|i| half(3 + 2 * i) << 4 | half(4 + 2 * i)).collect()).unwrap()
    }
    #[test]
    fn every_length_can_be_read_back() {
        let long = "http://192.168.100.200:8080/abcdefghij/".repeat(3);
        for n in 0..=106 {
            let q = Qr::new(&long[..n]).unwrap();
            assert_eq!(read(&q), long[..n]);
        }
        assert!(Qr::new(&long[..107]).is_none());
    }
    #[test]
    fn correction_is_that_of_the_standard() {
        // The example every description of QR codes has: "HELLO WORLD" in version 1, medium.
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        assert_eq!(correction(&data, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }
    #[test]
    fn rows_come_in_runs() {
        let q = Qr::new("http://10.0.0.2/x/").unwrap();
        assert_eq!(q.runs(0)[0], (0, 7));
        assert_eq!(q.runs(1)[..2], [(0, 1), (6, 1)]);
        let count: usize = (0..q.size).flat_map(|y| q.runs(y)).map(|r| r.1).sum();
        assert_eq!(count, q.dark.iter().filter(|d| **d).count());
    }
}
