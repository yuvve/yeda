use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Down, Up, HalfDown, HalfUp, First, Last, Open { at_start: bool }, Add, Delete, Filter, Save, Close, Other,
}

pub fn nav(k: &KeyEvent, pending_d: &mut bool) -> Nav {
    let pending = std::mem::take(pending_d);
    if k.modifiers.contains(KeyModifiers::CONTROL) {
        return match k.code {
            KeyCode::Char('d') => Nav::HalfDown,
            KeyCode::Char('u') => Nav::HalfUp,
            KeyCode::Char('a') => Nav::Add,
            KeyCode::Char('s') => Nav::Save,
            _ => Nav::Other,
        };
    }
    if k.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::SUPER) {
        return Nav::Other;
    }
    match k.code {
        KeyCode::Down | KeyCode::Char('j') => Nav::Down,
        KeyCode::Up | KeyCode::Char('k') => Nav::Up,
        KeyCode::Home | KeyCode::Char('g') => Nav::First,
        KeyCode::End | KeyCode::Char('G') => Nav::Last,
        KeyCode::Enter | KeyCode::Char('a') => Nav::Open { at_start: false },
        KeyCode::Char('i') => Nav::Open { at_start: true },
        KeyCode::Esc | KeyCode::Char('q') => Nav::Close,
        KeyCode::Char('/') => Nav::Filter,
        KeyCode::Char('d') if pending => Nav::Delete,
        KeyCode::Char('d') => {
            *pending_d = true;
            Nav::Other
        }
        _ => Nav::Other,
    }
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
        assert_eq!(nav(&d, &mut pending), Nav::Other);
        assert_eq!(nav(&KeyEvent::from(KeyCode::Tab), &mut pending), Nav::Other);
        assert_eq!(nav(&d, &mut pending), Nav::Other);
        assert_eq!(nav(&d, &mut pending), Nav::Delete);
        assert_eq!(nav(&d, &mut pending), Nav::Other);
    }
}
