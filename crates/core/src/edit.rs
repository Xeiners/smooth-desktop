//! A text field without the drawing. Positions count characters, not bytes.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preedit {
    /// Text being composed by an input method, shown inline at the caret.
    pub text: String,
    /// Caret position inside `text`, in characters.
    pub cursor: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextBox {
    pub text: String,
    pub caret: usize,
    /// The other end of the selection.
    pub anchor: usize,
    /// Active input-method composition, not yet committed to `text`.
    pub preedit: Option<Preedit>,
    /// It has room for more than one line.
    pub lines: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        let n = text.chars().count();
        Self { text: text.into(), caret: n, anchor: n, preedit: None, lines: false }
    }
    /// A text of any number of lines, to be read from its beginning.
    pub fn page(text: &str) -> Self {
        Self { text: Self::clean_page(text), caret: 0, anchor: 0, preedit: None, lines: true }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn composing(&self) -> bool {
        self.preedit.as_ref().is_some_and(|p| !p.text.is_empty())
    }
    pub fn set(&mut self, text: &str) {
        *self = Self { lines: self.lines, ..Self::new(text) };
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.text.chars().skip(a).take(b - a).collect()
    }
    /// The text before a position, for measuring.
    pub fn before(&self, at: usize) -> String {
        self.text.chars().take(at).collect()
    }
    /// Text as it should be drawn, with any active composition inserted at the caret.
    pub fn display_text(&self) -> String {
        let Some(p) = self.preedit.as_ref().filter(|p| !p.text.is_empty()) else {
            return self.text.clone();
        };
        let tail: String = self.text.chars().skip(self.caret).collect();
        self.before(self.caret) + &p.text + &tail
    }
    /// Caret position inside `display_text()`, in characters.
    pub fn display_caret(&self) -> usize {
        match self.preedit.as_ref().filter(|p| !p.text.is_empty()) {
            Some(p) => self.caret + p.cursor.min(p.text.chars().count()),
            None => self.caret,
        }
    }
    /// Character range of the active composition inside `display_text()`.
    pub fn preedit_range(&self) -> Option<(usize, usize)> {
        let p = self.preedit.as_ref().filter(|p| !p.text.is_empty())?;
        Some((self.caret, self.caret + p.text.chars().count()))
    }
    fn clean_line(s: &str) -> String {
        s.trim_end_matches(['\r', '\n']).replace("\r\n", " ").chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
    }
    fn clean_page(s: &str) -> String {
        s.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
    }
    /// Update the inline input-method composition. An empty string clears it.
    pub fn set_preedit(&mut self, s: &str, cursor: usize) {
        let clean = Self::clean_line(s);
        if clean.is_empty() {
            self.preedit = None;
            return;
        }
        let (a, b) = self.selection();
        if a != b {
            self.replace(a, b, "");
        }
        let n = clean.chars().count();
        self.preedit = Some(Preedit { text: clean, cursor: cursor.min(n) });
    }
    /// Commit composed text from an input method and end the composition.
    pub fn commit_preedit(&mut self, s: &str) {
        self.preedit = None;
        if !s.is_empty() {
            self.insert(s);
        }
    }
    pub fn end_preedit(&mut self) {
        self.preedit = None;
    }
    fn replace(&mut self, a: usize, b: usize, with: &str) {
        let tail: String = self.text.chars().skip(b).collect();
        self.text = self.before(a) + with + &tail;
        self.caret = a + with.chars().count();
        self.anchor = self.caret;
        self.preedit = None;
    }
    pub fn insert(&mut self, s: &str) {
        // On one line pasted line breaks become spaces.
        let clean = if self.lines { Self::clean_page(s) } else { Self::clean_line(s) };
        let (a, b) = self.selection();
        // Nothing that is typed on one is longer; a whole log pasted by mistake is.
        let most = if self.lines { LONGEST_PAGE } else { 2000 };
        let clean: String = clean.chars().take(most.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    fn to(&self, m: Move) -> usize {
        let c: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        match m {
            Move::Left => i.saturating_sub(1),
            Move::Right => (i + 1).min(c.len()),
            Move::Start => 0,
            Move::End => c.len(),
            Move::WordLeft => {
                while i > 0 && c[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !c[i - 1].is_whitespace() {
                    i -= 1;
                }
                i
            }
            Move::WordRight => {
                while i < c.len() && !c[i].is_whitespace() {
                    i += 1;
                }
                while i < c.len() && c[i].is_whitespace() {
                    i += 1;
                }
                i
            }
        }
    }
    pub fn go(&mut self, m: Move, select: bool) {
        self.preedit = None;
        let (a, b) = self.selection();
        self.caret = match m {
            // Arrow keys drop a selection at its edge.
            Move::Left if !select && a != b => a,
            Move::Right if !select && a != b => b,
            _ => self.to(m),
        };
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn place(&mut self, at: usize, select: bool) {
        self.preedit = None;
        self.caret = at.min(self.len());
        if !select {
            self.anchor = self.caret;
        }
    }
    /// Select the word at a place, or the gap between two of them.
    pub fn word(&mut self, at: usize) {
        self.preedit = None;
        let c: Vec<char> = self.text.chars().collect();
        let Some(on) = c.get(at.min(c.len().saturating_sub(1))) else { return };
        let kind = |c: &char| (c.is_alphanumeric() || *c == '_', c.is_whitespace(), *c == '\n');
        let same = |x: &&char| kind(x) == kind(on);
        let at = at.min(c.len() - 1);
        self.anchor = at - c[..at].iter().rev().take_while(same).count();
        self.caret = at + c[at..].iter().take_while(same).count();
    }
    pub fn select_all(&mut self) {
        self.preedit = None;
        (self.anchor, self.caret) = (0, self.len());
    }
    /// Delete the selection, or what `m` jumps over.
    pub fn delete(&mut self, m: Move) {
        self.preedit = None;
        let (a, b) = self.selection();
        if a != b {
            return self.replace(a, b, "");
        }
        let t = self.to(m);
        self.replace(t.min(self.caret), t.max(self.caret), "");
    }
}

/// So many characters are still written into without any delay.
pub const LONGEST_PAGE: usize = 40_000;

/// What a text was before each change. Typing is taken back by words, not by letters.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    past: Vec<TextBox>,
    next: Vec<TextBox>,
    /// Where the caret was after the last letter, while somebody types.
    typing: Option<usize>,
}
impl Steps {
    /// All of them together have no more characters than this.
    const MOST: usize = 2_000_000;
    /// `before` has become `now`.
    pub fn note(&mut self, before: TextBox, now: &TextBox) {
        if before.text == now.text {
            return;
        }
        let letter = now.len() == before.len() + 1 && now.caret == before.caret + 1 && before.caret == before.anchor;
        let word = letter && now.text.chars().nth(before.caret).is_some_and(|c| !c.is_whitespace());
        let goes_on = word && self.typing == Some(before.caret);
        self.typing = word.then_some(now.caret);
        self.next.clear();
        if !goes_on {
            self.past.push(before);
            let mut sum = 0;
            let keep = self.past.iter().rev().take_while(|t| (sum += t.text.len() + 100, sum <= Self::MOST).1).count().max(1);
            self.past.drain(..self.past.len() - keep);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.next.is_empty()
    }
    pub fn undo(&mut self, now: &mut TextBox) -> bool {
        Self::step(&mut self.past, &mut self.next, &mut self.typing, now)
    }
    pub fn redo(&mut self, now: &mut TextBox) -> bool {
        Self::step(&mut self.next, &mut self.past, &mut self.typing, now)
    }
    fn step(from: &mut Vec<TextBox>, to: &mut Vec<TextBox>, typing: &mut Option<usize>, now: &mut TextBox) -> bool {
        let Some(t) = from.pop() else { return false };
        *typing = None;
        to.push(std::mem::replace(now, t));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_keeps_its_lines() {
        let mut t = TextBox::page("one\r\ntwo\rthree\u{7}\tfour");
        assert_eq!((t.text.as_str(), t.caret), ("one\ntwo\nthree\tfour", 0));
        t.insert("\r\n");
        assert_eq!((t.text.chars().next(), t.caret), (Some('\n'), 1));
        t.insert(&"x".repeat(LONGEST_PAGE + 9));
        assert_eq!(t.len(), LONGEST_PAGE);
        t.set("a\nb");
        assert_eq!((t.text.as_str(), t.lines), ("a\nb", true));
    }
    #[test]
    fn two_clicks_take_a_word() {
        let mut t = TextBox::page("the old_pier,  east\nside");
        for (at, want) in [(5, "old_pier"), (12, ","), (14, "  "), (16, "east"), (19, "\n"), (99, "side"), (0, "the")] {
            t.word(at);
            assert_eq!(t.selected(), want);
        }
        TextBox::default().word(3);
    }
    #[test]
    fn typing_is_taken_back_by_words() {
        let (mut t, mut s) = (TextBox::page(""), Steps::default());
        let change = |t: &mut TextBox, s: &mut Steps, f: &dyn Fn(&mut TextBox)| {
            let before = t.clone();
            f(t);
            s.note(before, t);
        };
        for c in "two boats".chars() {
            change(&mut t, &mut s, &|t| t.insert(&c.to_string()));
        }
        change(&mut t, &mut s, &|t| t.go(Move::Start, false));
        change(&mut t, &mut s, &|t| t.delete(Move::WordRight));
        assert_eq!(t.text, "boats");
        let mut back = vec![];
        while s.undo(&mut t) {
            back.push(t.text.clone());
        }
        assert_eq!(back, ["two boats", "two ", "two", ""]);
        assert!(!s.can_undo() && s.can_redo());
        while s.redo(&mut t) {}
        assert_eq!(t.text, "boats");
        s.undo(&mut t);
        change(&mut t, &mut s, &|t| t.insert("!"));
        assert!(!s.can_redo(), "something else happened since");
    }
    #[test]
    fn what_can_be_taken_back_has_an_end() {
        let (mut t, mut s) = (TextBox::page(&"x".repeat(30_000)), Steps::default());
        for _ in 0..200 {
            let before = t.clone();
            t.insert(" ");
            s.note(before, &t);
        }
        assert!((60..70).contains(&s.past.len()), "{}", s.past.len());
    }
    #[test]
    fn typing_and_deleting_polish() {
        let mut t = TextBox::default();
        for s in ["ż", "ó", "ł", "w", "\n"] {
            t.insert(s);
        }
        assert_eq!((t.text.as_str(), t.caret), ("żółw", 4));
        t.delete(Move::Left);
        t.go(Move::Start, false);
        t.delete(Move::Right);
        assert_eq!((t.text.as_str(), t.caret), ("ół", 0));
    }
    #[test]
    fn selections() {
        let mut t = TextBox::new("one two three");
        t.go(Move::WordLeft, true);
        assert_eq!(t.selected(), "three");
        t.insert("3");
        assert_eq!(t.text, "one two 3");
        t.select_all();
        t.go(Move::Left, false);
        assert_eq!((t.caret, t.selected().as_str()), (0, ""));
        t.go(Move::WordRight, false);
        assert_eq!(t.caret, 4);
        t.delete(Move::WordRight);
        assert_eq!(t.text, "one 3");
        t.insert("a\r\nb");
        assert_eq!(t.text, "one a b3");
    }
    #[test]
    fn ime_composition_and_commit() {
        let mut t = TextBox::new("明天看牙");
        t.place(2, false);
        t.set_preedit("xia'wu", 6);
        assert!(t.composing());
        assert_eq!(t.text, "明天看牙");
        assert_eq!(t.display_text(), "明天xia'wu看牙");
        assert_eq!(t.display_caret(), 8);
        assert_eq!(t.preedit_range(), Some((2, 8)));

        t.commit_preedit("下午");
        assert!(!t.composing());
        assert_eq!(t.text, "明天下午看牙");
        assert_eq!(t.display_text(), "明天下午看牙");
        assert_eq!(t.caret, 4);
        assert_eq!(t.preedit_range(), None);
    }
    #[test]
    fn ime_replaces_selection_and_clears_on_cancel() {
        let mut t = TextBox::new("hello world");
        t.go(Move::WordLeft, true);
        t.set_preedit("shi'jie", 3);
        assert_eq!(t.text, "hello ");
        assert_eq!(t.display_text(), "hello shi'jie");
        assert_eq!(t.display_caret(), 9);
        t.end_preedit();
        assert!(!t.composing());
        assert_eq!(t.display_text(), "hello ");
        t.set_preedit("", 0);
        assert!(!t.composing());
    }
}
