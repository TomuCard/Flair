//! Keeps the global shortcut's key out of the field while it may still be
//! down after the shortcut showed the window.
//!
//! The shortcut shows the window on its press, so its key is often still down
//! when the window gets the focus. On GNOME the window goes through XWayland:
//! Xwayland then counts that key as held and repeats it itself after the
//! repeat delay. GNOME also keeps the key's release for itself when it is
//! released before the modifiers (the end of the shortcut), so that repeat
//! may never stop: the field filled up with spaces. Windows' key repeat goes
//! to the focused window as well.
//!
//! So after a show by the shortcut, presses of its key are dropped until the
//! key is released or another key is pressed (X only repeats the last key
//! pressed). At worst, a first `Space` typed right away is lost.

use flair_core::settings::Hotkey;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{self, Key, Modifiers};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// The key of a shortcut (`Alt+Space` → `Space`), as Iced reports it.
pub fn shortcut_key(hotkey: &str) -> Option<Key> {
    const F: [Named; 24] = [
        Named::F1,
        Named::F2,
        Named::F3,
        Named::F4,
        Named::F5,
        Named::F6,
        Named::F7,
        Named::F8,
        Named::F9,
        Named::F10,
        Named::F11,
        Named::F12,
        Named::F13,
        Named::F14,
        Named::F15,
        Named::F16,
        Named::F17,
        Named::F18,
        Named::F19,
        Named::F20,
        Named::F21,
        Named::F22,
        Named::F23,
        Named::F24,
    ];
    let hotkey = Hotkey::parse(hotkey).ok()?;
    let named = match hotkey.key.as_str() {
        "Space" => Named::Space,
        "Enter" => Named::Enter,
        "Tab" => Named::Tab,
        "Escape" => Named::Escape,
        "Backspace" => Named::Backspace,
        "Insert" => Named::Insert,
        "Delete" => Named::Delete,
        "Home" => Named::Home,
        "End" => Named::End,
        "PageUp" => Named::PageUp,
        "PageDown" => Named::PageDown,
        "Up" => Named::ArrowUp,
        "Down" => Named::ArrowDown,
        "Left" => Named::ArrowLeft,
        "Right" => Named::ArrowRight,
        "Backquote" => return Some(Key::Character("`".into())),
        k if k.chars().count() == 1 => return Some(Key::Character(k.to_lowercase().into())),
        k => {
            let n: usize = k.strip_prefix('F')?.parse().ok()?;
            *F.get(n.checked_sub(1)?)?
        }
    };
    Some(Key::Named(named))
}

/// Same key, whatever the case (`Ctrl+Shift+K` reports `K`).
pub fn same_key(a: &Key, b: &Key) -> bool {
    match (a.as_ref(), b.as_ref()) {
        (Key::Character(a), Key::Character(b)) => a.to_lowercase() == b.to_lowercase(),
        (a, b) => a == b,
    }
}

/// Modifiers (still down from the shortcut) and lock keys.
pub fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            Named::Alt
                | Named::AltGraph
                | Named::Control
                | Named::Shift
                | Named::Super
                | Named::Meta
                | Named::Hyper
                | Named::Fn
                | Named::FnLock
                | Named::Symbol
                | Named::SymbolLock
                | Named::CapsLock
                | Named::NumLock
                | Named::ScrollLock
        )
    )
}

/// Wraps `content` (the field): drops the presses of `key`, and produces
/// `on_release` when it is released.
pub fn key_guard<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    key: Option<Key>,
    on_release: Message,
) -> KeyGuard<'a, Message, Theme, Renderer> {
    KeyGuard {
        content: content.into(),
        held: key.map(|key| (key, on_release)),
        kept: None,
    }
}

/// Wraps `content`: it never sees the presses `kept` says true for. The
/// window gets them as any other key, and does what they mean.
pub fn keep_keys<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    kept: Kept,
) -> KeyGuard<'a, Message, Theme, Renderer> {
    KeyGuard {
        content: content.into(),
        held: None,
        kept: Some(kept),
    }
}

impl<Message, Theme, Renderer> KeyGuard<'_, Message, Theme, Renderer> {
    /// The content never sees the presses `kept` says true for either.
    pub fn keep(mut self, kept: Kept) -> Self {
        self.kept = Some(kept);
        self
    }
}

/// Which presses a widget must not see.
pub type Kept = fn(&Key, Physical, Modifiers) -> bool;

/// `Ctrl` and this letter, where it is printed on the keyboard (`to_latin`:
/// by its place on a Cyrillic or Greek one).
pub fn ctrl_letter(key: &Key, physical: Physical, modifiers: Modifiers) -> Option<char> {
    modifiers
        .command()
        .then(|| key.to_latin(physical))
        .flatten()
        .map(|c| c.to_ascii_lowercase())
}

pub struct KeyGuard<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    /// The key held, and what its release produces.
    held: Option<(Key, Message)>,
    kept: Option<Kept>,
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for KeyGuard<'_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
    Message: Clone,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
            && self
                .kept
                .is_some_and(|kept| kept(key, *physical_key, *modifiers))
        {
            return;
        }
        if let Some((held, on_release)) = &self.held {
            match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if same_key(key, held) => {
                    shell.capture_event();
                    return;
                }
                Event::Keyboard(keyboard::Event::KeyReleased { key, .. })
                    if same_key(key, held) =>
                {
                    shell.publish(on_release.clone());
                }
                _ => {}
            }
        }
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message, Theme, Renderer> From<KeyGuard<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a + Clone,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(guard: KeyGuard<'a, Message, Theme, Renderer>) -> Self {
        Element::new(guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_keys_as_iced_reports_them() {
        assert_eq!(shortcut_key("Alt+Space"), Some(Key::Named(Named::Space)));
        assert_eq!(shortcut_key("Super+Enter"), Some(Key::Named(Named::Enter)));
        assert_eq!(
            shortcut_key("Ctrl+Shift+K"),
            Some(Key::Character("k".into()))
        );
        assert_eq!(shortcut_key("Ctrl+7"), Some(Key::Character("7".into())));
        assert_eq!(shortcut_key("Ctrl+`"), Some(Key::Character("`".into())));
        assert_eq!(shortcut_key("F12"), Some(Key::Named(Named::F12)));
        assert_eq!(shortcut_key("Alt+Up"), Some(Key::Named(Named::ArrowUp)));
        assert_eq!(shortcut_key("nonsense"), None);
    }

    #[test]
    fn keys_compare_without_case() {
        let k = Key::Character("k".into());
        assert!(same_key(&Key::Character("K".into()), &k));
        assert!(!same_key(&Key::Named(Named::Space), &k));
        assert!(is_modifier(&Key::Named(Named::Alt)));
        assert!(!is_modifier(&Key::Named(Named::Space)));
    }

    /// Through the widget itself, with Iced's null renderer (`()`), which
    /// only exists in debug builds (`cargo bench` builds the tests optimized).
    #[cfg(debug_assertions)]
    mod widget {
        use super::*;

        /// Stands for the text field: reports what is typed in it.
        struct Field;

        #[derive(Debug, Clone, PartialEq)]
        enum Msg {
            Typed(String),
            Released,
        }

        impl Widget<Msg, (), ()> for Field {
            fn size(&self) -> Size<Length> {
                Size::new(Length::Shrink, Length::Shrink)
            }

            fn layout(&mut self, _: &mut Tree, _: &(), _: &layout::Limits) -> layout::Node {
                layout::Node::new(Size::ZERO)
            }

            fn draw(
                &self,
                _: &Tree,
                _: &mut (),
                _: &(),
                _: &renderer::Style,
                _: Layout<'_>,
                _: mouse::Cursor,
                _: &Rectangle,
            ) {
            }

            fn update(
                &mut self,
                _: &mut Tree,
                event: &Event,
                _: Layout<'_>,
                _: mouse::Cursor,
                _: &(),
                _: &mut dyn Clipboard,
                shell: &mut Shell<'_, Msg>,
                _: &Rectangle,
            ) {
                if let Event::Keyboard(keyboard::Event::KeyPressed {
                    text: Some(text), ..
                }) = event
                {
                    shell.publish(Msg::Typed(text.to_string()));
                }
            }
        }

        fn key_event(pressed: bool, key: Key) -> Event {
            let (physical_key, location, modifiers) = (
                keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
                keyboard::Location::Standard,
                keyboard::Modifiers::empty(),
            );
            Event::Keyboard(if pressed {
                keyboard::Event::KeyPressed {
                    text: match key.as_ref() {
                        Key::Named(Named::Space) => Some(" ".into()),
                        Key::Character(c) => Some(c.into()),
                        _ => None,
                    },
                    key: key.clone(),
                    modified_key: key,
                    physical_key,
                    location,
                    modifiers,
                    repeat: false,
                }
            } else {
                keyboard::Event::KeyReleased {
                    key: key.clone(),
                    modified_key: key,
                    physical_key,
                    location,
                    modifiers,
                }
            })
        }

        /// Sends `(held, pressed, key)` events through a guard of `Space` around
        /// the field, the view being rebuilt for each like in the app.
        fn run(steps: &[(bool, bool, &str)]) -> Vec<Msg> {
            let key = |name: &str| match name {
                " " => Key::Named(Named::Space),
                c => Key::Character(c.into()),
            };
            let guard = |held: bool| -> Element<'static, Msg, (), ()> {
                let held = held.then(|| key(" "));
                key_guard(Element::new(Field), held, Msg::Released).into()
            };
            let mut tree = Tree::new(guard(false));
            let node = layout::Node::new(Size::ZERO);
            let mut messages = Vec::new();
            for &(held, pressed, name) in steps {
                let mut element = guard(held);
                tree.diff(&element);
                element.as_widget_mut().update(
                    &mut tree,
                    &key_event(pressed, key(name)),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &(),
                    &mut iced::advanced::clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &Rectangle::default(),
                );
            }
            messages
        }

        #[test]
        fn kept_keys_never_reach_the_content() {
            let no_a: Kept = |key, _, _| same_key(key, &Key::Character("a".into()));
            let mut messages = Vec::new();
            let mut element: Element<'static, Msg, (), ()> =
                keep_keys(Element::new(Field), no_a).into();
            let mut tree = Tree::new(&element);
            let node = layout::Node::new(Size::ZERO);
            for name in ["a", "b", "A"] {
                element.as_widget_mut().update(
                    &mut tree,
                    &key_event(true, Key::Character(name.into())),
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &(),
                    &mut iced::advanced::clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &Rectangle::default(),
                );
            }
            assert_eq!(messages, vec![Msg::Typed("b".into())]);
        }

        #[test]
        fn the_held_shortcut_key_is_dropped_until_released() {
            let (held, free) = (true, false);
            let (down, up) = (true, false);
            // Xwayland's repeats of the held key, then its release.
            let repeats = [(held, down, " "), (held, down, " "), (held, up, " ")];
            assert_eq!(run(&repeats), vec![Msg::Released]);
            // Typing as usual.
            let typing = [(free, down, "v"), (free, up, "v"), (free, down, " ")];
            let typed = vec![Msg::Typed("v".into()), Msg::Typed(" ".into())];
            assert_eq!(run(&typing), typed);
        }
    }
}
