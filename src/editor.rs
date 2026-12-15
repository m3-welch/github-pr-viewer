//! A minimal multi-line text input with soft wrapping, for composing comments.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, Default)]
pub struct TextArea {
    lines: Vec<Vec<char>>,
    row: usize,
    col: usize,
}

impl TextArea {
    pub fn new() -> Self {
        TextArea {
            lines: vec![Vec::new()],
            row: 0,
            col: 0,
        }
    }

    pub fn with_text(s: &str) -> Self {
        let mut t = TextArea {
            lines: s.split('\n').map(|l| l.chars().collect()).collect(),
            row: 0,
            col: 0,
        };
        if t.lines.is_empty() {
            t.lines.push(Vec::new());
        }
        t.row = t.lines.len() - 1;
        t.col = t.lines[t.row].len();
        t
    }

    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_blank(&self) -> bool {
        self.lines
            .iter()
            .all(|l| l.iter().all(|c| c.is_whitespace()))
    }

    pub fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            match c {
                '\n' => self.newline(),
                '\r' => {}
                '\t' => {
                    for _ in 0..4 {
                        self.insert(' ')
                    }
                }
                c if !c.is_control() => self.insert(c),
                _ => {}
            }
        }
    }

    fn insert(&mut self, c: char) {
        self.lines[self.row].insert(self.col, c);
        self.col += 1;
    }

    fn newline(&mut self) {
        let rest = self.lines[self.row].split_off(self.col);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    /// Handle an editing key. Returns false if the key was not used.
    pub fn handle(&mut self, k: KeyEvent) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('u') if ctrl => {
                self.lines[self.row].drain(..self.col);
                self.col = 0;
            }
            KeyCode::Char('a') if ctrl => self.col = 0,
            KeyCode::Char('e') if ctrl => self.col = self.lines[self.row].len(),
            KeyCode::Char('w') if ctrl => self.delete_word(),
            KeyCode::Char(c) if !ctrl => self.insert(c),
            KeyCode::Enter => self.newline(),
            KeyCode::Tab => self.insert_str("\t"),
            KeyCode::Backspace => {
                if self.col > 0 {
                    self.col -= 1;
                    self.lines[self.row].remove(self.col);
                } else if self.row > 0 {
                    let cur = self.lines.remove(self.row);
                    self.row -= 1;
                    self.col = self.lines[self.row].len();
                    self.lines[self.row].extend(cur);
                }
            }
            KeyCode::Delete => {
                if self.col < self.lines[self.row].len() {
                    self.lines[self.row].remove(self.col);
                } else if self.row + 1 < self.lines.len() {
                    let next = self.lines.remove(self.row + 1);
                    self.lines[self.row].extend(next);
                }
            }
            KeyCode::Left => {
                if self.col > 0 {
                    self.col -= 1;
                } else if self.row > 0 {
                    self.row -= 1;
                    self.col = self.lines[self.row].len();
                }
            }
            KeyCode::Right => {
                if self.col < self.lines[self.row].len() {
                    self.col += 1;
                } else if self.row + 1 < self.lines.len() {
                    self.row += 1;
                    self.col = 0;
                }
            }
            KeyCode::Up => {
                if self.row > 0 {
                    self.row -= 1;
                    self.col = self.col.min(self.lines[self.row].len());
                }
            }
            KeyCode::Down => {
                if self.row + 1 < self.lines.len() {
                    self.row += 1;
                    self.col = self.col.min(self.lines[self.row].len());
                }
            }
            KeyCode::Home => self.col = 0,
            KeyCode::End => self.col = self.lines[self.row].len(),
            _ => return false,
        }
        true
    }

    fn delete_word(&mut self) {
        let line = &mut self.lines[self.row];
        let mut i = self.col;
        while i > 0 && line[i - 1] == ' ' {
            i -= 1;
        }
        while i > 0 && line[i - 1] != ' ' {
            i -= 1;
        }
        line.drain(i..self.col);
        self.col = i;
    }

    /// Soft-wrapped display rows and the cursor's (row, col) among them.
    pub fn layout(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        let width = width.max(2);
        let mut rows = Vec::new();
        let mut cursor = (0, 0);
        for (li, line) in self.lines.iter().enumerate() {
            let mut cur = String::new();
            let mut w = 0;
            let start_row = rows.len();
            let mut placed = false;
            for (ci, &c) in line.iter().enumerate() {
                let cw = c.width().unwrap_or(0);
                if w + cw > width - 1 {
                    rows.push(std::mem::take(&mut cur));
                    w = 0;
                }
                if li == self.row && ci == self.col {
                    cursor = (rows.len(), w);
                    placed = true;
                }
                cur.push(c);
                w += cw;
            }
            if li == self.row && !placed {
                cursor = (rows.len(), w);
            }
            rows.push(cur);
            let _ = start_row;
        }
        (rows, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn edits() {
        let mut t = TextArea::new();
        t.insert_str("hello\nworld");
        t.handle(key(KeyCode::Backspace));
        t.handle(key(KeyCode::Up));
        t.handle(key(KeyCode::End));
        t.handle(key(KeyCode::Char('!')));
        assert_eq!(t.text(), "hello!\nworl");
        t.handle(key(KeyCode::Down));
        t.handle(key(KeyCode::Home));
        t.handle(key(KeyCode::Backspace));
        assert_eq!(t.text(), "hello!worl");
        assert!(!t.is_blank());
        assert!(TextArea::with_text(" \n ").is_blank());
    }

    #[test]
    fn layout_wraps_and_tracks_cursor() {
        let t = TextArea::with_text("abcdefgh");
        let (rows, cur) = t.layout(5);
        assert_eq!(rows, vec!["abcd", "efgh"]);
        assert_eq!(cur, (1, 4));
    }
}
