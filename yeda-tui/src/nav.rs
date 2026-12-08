use crate::keys::Scheme;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Down, Up, HalfDown, HalfUp, First, Last, Open { at_start: bool }, Add, Delete, Filter, Save, Close, Other,
}

pub fn nav(k: &KeyEvent, pending_d: &mut bool, scheme: Scheme) -> Nav {
    let pending = std::mem::take(pending_d);
    if k.modifiers.contains(KeyModifiers::CONTROL) {
        return match k.code {
            KeyCode::Char('d') => Nav::HalfDown,
            KeyCode::Char('u') => Nav::HalfUp,
            KeyCode::Char('a') => Nav::Add,
            KeyCode::Char('s') => Nav::Save,
            KeyCode::Char('f') => Nav::Filter,
            _ => Nav::Other,
        };
    }
    if k.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::SUPER) {
        return Nav::Other;
    }
    match k.code {
        KeyCode::Down => Nav::Down,
        KeyCode::Up => Nav::Up,
        KeyCode::PageDown => Nav::HalfDown,
        KeyCode::PageUp => Nav::HalfUp,
        KeyCode::Home => Nav::First,
        KeyCode::End => Nav::Last,
        KeyCode::Enter => Nav::Open { at_start: false },
        KeyCode::Esc => Nav::Close,
        KeyCode::Delete => Nav::Delete,
        KeyCode::Char(c) if scheme == Scheme::Vim => match c {
            'j' => Nav::Down,
            'k' => Nav::Up,
            'g' => Nav::First,
            'G' => Nav::Last,
            'a' => Nav::Open { at_start: false },
            'i' => Nav::Open { at_start: true },
            'q' => Nav::Close,
            '/' => Nav::Filter,
            'd' if pending => Nav::Delete,
            'd' => {
                *pending_d = true;
                Nav::Other
            }
            _ => Nav::Other,
        },
        _ => Nav::Other,
    }
}

pub fn is_yes(k: &KeyEvent, scheme: Scheme) -> bool {
    match scheme {
        Scheme::Vim => k.code == KeyCode::Char('y') && k.modifiers.is_empty(),
        Scheme::NonVim => k.code == KeyCode::Enter,
    }
}

pub fn is_mark(k: &KeyEvent, scheme: Scheme) -> bool {
    match scheme {
        Scheme::Vim => k.code == KeyCode::Char('v') && !k.modifiers.contains(KeyModifiers::CONTROL),
        Scheme::NonVim => k.code == KeyCode::Char(' ') && k.modifiers.is_empty(),
    }
}

pub fn is_close(k: &KeyEvent, scheme: Scheme) -> bool {
    k.code == KeyCode::Esc || (scheme == Scheme::Vim && k.code == KeyCode::Char('q'))
}

pub fn option_move(k: &KeyEvent) -> Option<Nav> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match (k.code, ctrl) {
        (KeyCode::Down, _) | (KeyCode::Char('n'), true) => Some(Nav::Down),
        (KeyCode::PageDown, _) | (KeyCode::Char('d'), true) => Some(Nav::HalfDown),
        (KeyCode::PageUp, _) | (KeyCode::Char('u'), true) => Some(Nav::HalfUp),
        (KeyCode::Up, _) | (KeyCode::Char('p'), true) => Some(Nav::Up),
        _ => None,
    }
}

pub fn half(page: usize) -> usize {
    (page / 2).max(1)
}

pub fn step(sel: usize, len: usize, nav: &Nav, page: usize) -> usize {
    if len == 0 { return 0; }
    let last = len - 1;
    match nav {
        Nav::Down => if sel >= last { 0 } else { sel + 1 },
        Nav::Up => if sel == 0 { last } else { sel - 1 },
        Nav::HalfDown => sel.saturating_add(half(page)).min(last),
        Nav::HalfUp => sel.saturating_sub(half(page)),
        Nav::First => 0,
        Nav::Last => last,
        _ => sel,
    }
}

pub fn step_selectable<T>(sel: usize, rows: &[T], nav: &Nav, page: usize, selectable: impl Fn(&T) -> bool) -> usize {
    let mut choices = rows.iter().enumerate().filter_map(|(i, row)| selectable(row).then_some(i));
    let current = choices.clone().position(|i| i == sel).unwrap_or(0);
    let next = step(current, choices.clone().count(), nav, page);
    choices.nth(next).unwrap_or(sel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_pages_clamp_and_single_steps_wrap() {
        assert_eq!(step(8, 10, &Nav::HalfDown, 6), 9);
        assert_eq!(step(1, 10, &Nav::HalfUp, 6), 0);
        assert_eq!(step(2, 10, &Nav::HalfDown, 1), 3);
        assert_eq!(step(9, 10, &Nav::Down, 6), 0);
        assert_eq!(step(0, 10, &Nav::Up, 6), 9);
    }

    #[test]
    fn delete_requires_consecutive_plain_d_keys() {
        let mut pending = false;
        let d = KeyEvent::from(KeyCode::Char('d'));
        assert_eq!(nav(&d, &mut pending, Scheme::Vim), Nav::Other);
        assert_eq!(nav(&KeyEvent::from(KeyCode::Tab), &mut pending, Scheme::Vim), Nav::Other);
        assert_eq!(nav(&d, &mut pending, Scheme::Vim), Nav::Other);
        assert_eq!(nav(&d, &mut pending, Scheme::Vim), Nav::Delete);
        assert_eq!(nav(&d, &mut pending, Scheme::Vim), Nav::Other);
    }

    #[test]
    fn non_vim_browses_and_deletes_without_letters() {
        let mut pending = false;
        let mut go = |code, modifiers, scheme| nav(&KeyEvent::new(code, modifiers), &mut pending, scheme);
        let plain = KeyModifiers::NONE;
        assert_eq!(go(KeyCode::Char('j'), plain, Scheme::Vim), Nav::Down);
        assert_eq!(go(KeyCode::PageDown, plain, Scheme::Vim), Nav::HalfDown);
        for code in [KeyCode::Char('j'), KeyCode::Char('d'), KeyCode::Char('d')] {
            assert_eq!(go(code, plain, Scheme::NonVim), Nav::Other);
        }
        assert_eq!(go(KeyCode::Delete, plain, Scheme::NonVim), Nav::Delete);
        assert_eq!(go(KeyCode::Char('f'), KeyModifiers::CONTROL, Scheme::NonVim), Nav::Filter);
        assert_eq!(go(KeyCode::Down, plain, Scheme::NonVim), Nav::Down);
        assert!(!pending);
    }
}
