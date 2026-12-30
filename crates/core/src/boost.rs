//! One app louder than Windows lets it be: what happens to its sound on the way, and which programs belong together.
//! Where the sound comes from and goes to is `platform/boost.rs`.
use std::collections::{HashMap, HashSet, VecDeque};

/// Three times as loud as the app itself.
pub const MOST: f32 = 3.0;
/// How loud the app plays by itself meanwhile: 60 dB down, so nobody hears it. What is taken from it is brought up again
/// by as much, and nothing is lost, as Windows mixes in floating point.
pub const FLOOR: f32 = 0.001;
/// Nothing leaves here any louder.
const CEILING: f32 = 0.97;
/// An app that has been turned down cannot be louder than this.
const TOO_LOUD: f32 = FLOOR * 2.0;

/// Left and right.
pub type Frame = [f32; 2];

/// What a program is remembered by. Its folder may change with each new version, and so may the way it is written.
pub fn key(exe: &str) -> String {
    exe.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase()
}

// The slider: the first part goes to 100 %, the rest to the loudest.

/// Where 100 % is on it.
pub const WHOLE: f32 = 0.6;
/// So close to it, it holds on to 100 %.
const GRIP: f32 = 0.025;

/// Where on the slider that is.
pub fn place(volume: f32) -> f32 {
    if volume <= 1.0 {
        volume.max(0.0) * WHOLE
    } else {
        (WHOLE + (volume - 1.0) / (MOST - 1.0) * (1.0 - WHOLE)).min(1.0)
    }
}
/// How loud that place on the slider is, in whole hundredths.
pub fn volume(place: f32) -> f32 {
    let v = if (place - WHOLE).abs() < GRIP {
        1.0
    } else if place < WHOLE {
        place.max(0.0) / WHOLE
    } else {
        1.0 + (place.min(1.0) - WHOLE) / (1.0 - WHOLE) * (MOST - 1.0)
    };
    (v * 100.0).round() / 100.0
}

/// Makes it louder. Peaks that would be cut off are turned down instead, beginning a little ahead of them, so nothing
/// crackles; for that, all of it comes out a little later.
pub struct Louder {
    /// How far what comes in is let through, and how fast that changes.
    gate: f32,
    step: f32,
    /// How much louder just now. It glides, or each step would click.
    gain: f32,
    glide: f32,
    /// How much a peak has to be turned down, and how fast that is over.
    held: f32,
    over: f32,
    /// The sound that waits, and how much each frame of it has to be turned down.
    wait: VecDeque<Frame>,
    need: VecDeque<f32>,
    least: f32,
    /// The last few values of `held`. Their mean goes down in time for the peak, and in a straight line.
    slope: VecDeque<f32>,
    sum: f64,
}
impl Louder {
    pub fn new(rate: f32) -> Louder {
        let ahead = (rate * 0.0025) as usize;
        Louder {
            gate: 0.0,
            step: 1.0 / ahead as f32,
            gain: 0.0,
            glide: 1.0 - (-1.0 / (0.012 * rate)).exp(),
            held: 1.0,
            over: 1.0 - (-1.0 / (0.15 * rate)).exp(),
            wait: vec![[0.0; 2]; ahead - 1].into(),
            need: vec![1.0; ahead - 1].into(),
            least: 1.0,
            slope: vec![1.0; ahead].into(),
            sum: ahead as f64,
        }
    }
    /// Make this as loud as `level` times what the app plays, if it is `down`. If not, nothing of it may come through: it
    /// would be a thousand times too loud. `false`: it was said to be, but is louder than such an app can be. That is only
    /// noticed with a sound that is not quiet anyway, so `down` has to be right.
    pub fn pass(&mut self, sound: &mut [Frame], level: f32, down: bool) -> bool {
        let fine = sound.iter().flatten().all(|v| v.abs() <= TOO_LOUD);
        if !fine {
            sound.fill([0.0; 2]);
        }
        let (whole, mut fade) = (self.wait.len() as f32 + 1.0, 1.0);
        for s in sound {
            self.gate = (self.gate + if down { self.step } else { -self.step }).clamp(0.0, 1.0);
            self.gain += (level / FLOOR - self.gain) * self.glide;
            let now = s.map(|v| v * self.gate * self.gain);
            self.wait.push_back(now);
            let need = (CEILING / now[0].abs().max(now[1].abs()).max(CEILING)).min(1.0);
            self.need.push_back(need);
            self.least = self.least.min(need);
            self.held = self.least.min(self.held + (self.least - self.held) * self.over);
            // Only when the greatest peak of them has gone by is there anything to look for.
            if self.need.pop_front().is_some_and(|gone| gone < 1.0 && gone == self.least) {
                self.least = self.need.iter().copied().fold(1.0, f32::min);
            }
            self.sum += self.held as f64 - self.slope.pop_front().unwrap_or_default() as f64;
            self.slope.push_back(self.held);
            let turn = (self.sum / self.slope.len() as f64) as f32;
            if !fine {
                fade = f32::max(fade - 1.0 / whole, 0.0);
            }
            let out = self.wait.pop_front().unwrap_or_default();
            *s = out.map(|v| (v * turn * fade).clamp(-CEILING, CEILING));
        }
        if !fine {
            (self.gate, self.gain) = (0.0, 0.0);
        }
        fine
    }
}

/// How much of the sound waits for the loudspeaker. Its clock is never quite that of the place the sound comes from: over
/// minutes the two drift apart. A single frame more or less now and then keeps them together, and nobody hears it.
pub struct Queue {
    want: f32,
    mean: f32,
    most: usize,
    /// On the way back to what it should be. It goes all the way, or the next swing would find too little.
    back: bool,
}
impl Queue {
    /// `period`: the frames Windows takes at a time.
    pub fn new(period: usize) -> Queue {
        // One more than it may take before the next ones come, and a little for those that are late.
        let want = period + period / 4;
        Queue { want: want as f32, mean: want as f32, most: want + period * 4, back: false }
    }
    /// `n` frames came while `waiting` are still there: how many of silence go first, and how many to make of these.
    pub fn take(&mut self, waiting: usize, n: usize) -> (usize, usize) {
        if waiting == 0 || n == 0 {
            (self.mean, self.back) = (self.want, false);
            return (self.want as usize, n);
        }
        if waiting > self.most {
            // The computer was busy. Better a gap than to stay behind.
            return (0, 0);
        }
        self.mean += (waiting as f32 - self.mean) / 64.0;
        let off = self.mean - self.want;
        // Half a period: so far it may swing by itself.
        self.back = off.abs() > self.want * if self.back { 0.03 } else { 0.4 };
        if !self.back || n < 100 {
            return (0, n);
        }
        self.mean -= off.signum();
        (0, if off > 0.0 { n - 1 } else { n + 1 })
    }
}
/// The same sound in one frame more or less.
pub fn stretch(sound: &[Frame], to: usize, out: &mut Vec<Frame>) {
    if to == sound.len() || sound.is_empty() {
        return out.extend_from_slice(&sound[..to.min(sound.len())]);
    }
    let step = sound.len() as f64 / to as f64;
    out.extend((0..to).map(|i| {
        let at = i as f64 * step;
        let (k, part) = ((at as usize).min(sound.len() - 1), at.fract() as f32);
        let (a, b) = (sound[k], sound[(k + 1).min(sound.len() - 1)]);
        [0, 1].map(|c| a[c] + (b[c] - a[c]) * part)
    }));
}

/// A process, the one that started it, and so on. `parents` may go round in circles, as numbers are used again.
fn line(id: u32, parents: &HashMap<u32, u32>) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors(Some(id), |i| parents.get(i).copied().filter(|p| *p != 0)).take(64)
}
/// Which of `among` this process is, or belongs to.
pub fn belongs(id: u32, among: &HashSet<u32>, parents: &HashMap<u32, u32>) -> Option<u32> {
    // The outermost: what is taken from that has all the others in it.
    line(id, parents).filter(|i| among.contains(i)).last()
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: f32 = 48000.0;

    /// What comes out for a tone of an app that would play it at `loud`, after a second to settle.
    fn tone(loud: f32, level: f32) -> Vec<Frame> {
        let mut l = Louder::new(RATE);
        let mut out = vec![];
        for b in 0..200 {
            let mut block: Vec<Frame> = (0..480).map(|i| [((b * 480 + i) as f32 * 440.0 / RATE * std::f32::consts::TAU).sin() * loud * FLOOR; 2]).collect();
            assert!(l.pass(&mut block, level, true));
            out.extend(block);
        }
        out.split_off(48000)
    }
    fn peak(v: &[Frame]) -> f32 {
        v.iter().flatten().fold(0.0, |a, b| a.max(b.abs()))
    }

    #[test]
    fn it_is_as_loud_as_was_asked_and_never_cut_off() {
        assert!((peak(&tone(0.2, 1.0)) - 0.2).abs() < 0.001);
        assert!((peak(&tone(0.2, 1.5)) - 0.3).abs() < 0.001);
        assert!((peak(&tone(0.2, MOST)) - 0.6).abs() < 0.001);
        for loud in [0.4, 0.8, 1.0, 1.9] {
            let p = peak(&tone(loud, MOST));
            assert!(p <= CEILING && p > 0.93, "{loud}: {p}");
        }
    }
    #[test]
    fn a_sudden_peak_is_turned_down_and_not_cut_off() {
        let mut l = Louder::new(RATE);
        let mut quiet = vec![[0.1 * FLOOR; 2]; 48000];
        l.pass(&mut quiet, MOST, true);
        let mut bang: Vec<Frame> = (0..4800).map(|i| [if (1000..1040).contains(&i) { FLOOR } else { 0.1 * FLOOR }; 2]).collect();
        l.pass(&mut bang, MOST, true);
        assert!(peak(&bang) <= CEILING);
        // It is on its way down before the peak, so there is no jump but that of the sound itself, and it comes back.
        let before = &bang[1000..1110];
        assert!(before.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.01), "it goes down in small steps");
        assert!(bang[4700][0] > bang[1300][0] && bang[1300][0] < 0.3);
    }
    #[test]
    fn what_nobody_has_turned_down_is_never_made_louder() {
        let mut l = Louder::new(RATE);
        for _ in 0..100 {
            l.pass(&mut [[0.5 * FLOOR; 2]; 480], 2.0, true);
        }
        let mut loud = [[0.5; 2]; 480];
        assert!(!l.pass(&mut loud, 2.0, true));
        assert!(peak(&loud) <= 1.0 && loud[200..].iter().all(|f| *f == [0.0; 2]), "only the end of what came before");
        assert!(loud.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.02), "it fades out");
        // From silence, again.
        let mut next = [[0.5 * FLOOR; 2]; 480];
        assert!(l.pass(&mut next, 2.0, true) && next[0][0].abs() < 0.01);
    }
    #[test]
    fn a_quiet_sound_of_an_app_that_is_up_again_does_not_come_through() {
        let mut l = Louder::new(RATE);
        for _ in 0..100 {
            l.pass(&mut [[0.3 * FLOOR; 2]; 480], 2.0, true);
        }
        // It could be a loud app that was turned down, or a whisper that was not. This time it is the whisper.
        let mut out = [[0.3 * FLOOR; 2]; 480];
        l.pass(&mut out, 2.0, false);
        assert!(out.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.01), "it goes out without a click");
        assert!(out[241..].iter().all(|f| *f == [0.0; 2]), "and within 5 ms, half of which it was on its way");
        for _ in 0..100 {
            let mut more = [[0.3 * FLOOR; 2]; 480];
            assert!(l.pass(&mut more, 2.0, false) && peak(&more) == 0.0);
        }
        let mut back = [[0.3 * FLOOR; 2]; 960];
        l.pass(&mut back, 2.0, true);
        assert!(back.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.01) && (back[959][0] - 0.6).abs() < 0.01);
    }
    #[test]
    fn the_queue_stays_as_long_as_it_should_whatever_the_clocks_do() {
        // The loudspeaker takes 480 frames whenever its clock says so, which runs a little fast or slow.
        for drift in [1.0f64, 1.0003, 0.9997] {
            let mut q = Queue::new(480);
            let (mut waiting, mut device, mut gaps, mut changed) = (0usize, 0.0f64, 0, 0);
            for i in 0..60_000 {
                let (silence, n) = q.take(waiting, 480);
                gaps += (silence > 0 && i > 0) as u32;
                changed += (n != 480) as u32;
                waiting += silence + n;
                device += 480.0 * drift;
                while device >= 480.0 {
                    waiting = waiting.saturating_sub(480);
                    device -= 480.0;
                }
                assert!(waiting < 480 * 3, "{drift}: {waiting}");
            }
            assert_eq!(gaps, 0, "{drift}");
            assert!(if drift == 1.0 { changed == 0 } else { changed > 100 }, "{drift}: {changed}");
        }
        // After a hiccup it does not stay behind.
        assert_eq!(Queue::new(480).take(9000, 480), (0, 0));
    }
    #[test]
    fn one_frame_more_or_less_is_still_the_same_sound() {
        let wave: Vec<Frame> = (0..480).map(|i| [(i as f32 * 0.05).sin(), i as f32]).collect();
        for to in [479, 480, 481] {
            let mut out = vec![];
            stretch(&wave, to, &mut out);
            assert_eq!(out.len(), to);
            assert_eq!(out[0], wave[0]);
            assert!(out.windows(2).all(|w| (w[1][0] - w[0][0]).abs() < 0.06 && w[1][1] >= w[0][1]));
        }
        let mut out = vec![];
        stretch(&wave, 0, &mut out);
        assert!(out.is_empty());
    }
    #[test]
    fn the_slider_holds_on_to_what_the_app_plays_by_itself() {
        assert_eq!((place(0.0), place(1.0), place(MOST), place(9.0)), (0.0, WHOLE, 1.0, 1.0));
        assert_eq!((volume(0.0), volume(WHOLE), volume(1.0)), (0.0, 1.0, MOST));
        assert_eq!((volume(WHOLE + 0.02), volume(WHOLE - 0.02)), (1.0, 1.0));
        assert!(volume(WHOLE + 0.03) > 1.0 && volume(WHOLE - 0.03) < 1.0);
        for v in [0.0, 0.3, 0.5, 1.0, 1.25, 1.5, 2.0, 2.75, 3.0] {
            assert_eq!(volume(place(v)), v);
        }
    }
    #[test]
    fn a_program_keeps_its_volume_when_it_moves_house() {
        assert_eq!(key(r"C:\Users\ada\AppData\Local\Discord\app-1.0.9012\Discord.exe"), "discord.exe");
        assert_eq!(key("Discord.exe"), "discord.exe");
        assert_eq!(key(""), "");
    }
    #[test]
    fn a_browser_and_its_helpers_are_one_program() {
        let parents = HashMap::from([(10, 4), (11, 10), (12, 10), (13, 12), (30, 31), (31, 30)]);
        let among = |v: &[u32]| v.iter().copied().collect::<HashSet<_>>();
        assert_eq!(belongs(13, &among(&[10, 12]), &parents), Some(10), "the outermost has all the others in it");
        assert_eq!(belongs(12, &among(&[12]), &parents), Some(12));
        assert_eq!(belongs(4, &among(&[10]), &parents), None);
        assert_eq!(belongs(30, &among(&[7]), &parents), None, "numbers that go round in circles end");
    }
}
