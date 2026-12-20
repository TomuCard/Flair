//! The snippet editor (snippets spec, section 4): the text on the left
//! with its formatting bar, name and icon, keyword and tags on the right.
//! It replaces the search field and the list, in the same window.
//!
//! It edits macros too (macros spec, section 4), with what [`MacroPart`]
//! adds: the fields in one line above the code, the global shortcut, the
//! check of the script drawn on its lines. Header, footer, fields, icon grid, tags,
//! undo, `Escape` and the draft are shared.
//!
//! The text is edited as its source (no WYSIWYG), highlighted. The text
//! widget of Iced has no undo: [`Undo`] keeps the states. The draft lives
//! as long as Flair: hiding the window keeps it, saving or abandoning it
//! ends it.

mod code_layout;
mod flow;
pub mod highlight;
mod macro_flow;
mod macro_tools;
mod macro_view;
pub mod view;

use std::sync::Arc;

use flair_core::i18n::I18n;
use flair_core::macros::{Field, Macro, code, complete};
use flair_core::rank::{Prepared, Ranker, fold_text};
use flair_core::settings::Hotkey;
use flair_core::snippets::catalog;
use flair_core::snippets::editing::{self, Change, Snapshot, Undo};
use flair_core::snippets::markup::Style;
use flair_core::snippets::{MAX_TEXT_CHARS, Snippet, SnippetIcon};
use iced::widget::Id;
use iced::widget::text_editor::{Action, Content, Cursor, Edit, Motion, Position};

use crate::design;

/// Widget ids of the fields.
pub const TEXT_ID: &str = "snippet-text";
/// The scrolling area around the code of a macro.
pub const CODE_SCROLL_ID: &str = "macro-code-scroll";
pub const NAME_ID: &str = "snippet-name";
pub const KEYWORD_ID: &str = "snippet-keyword";
pub const TAGS_ID: &str = "snippet-tags";
pub const ICON_FILTER_ID: &str = "snippet-icon-filter";
/// The global shortcut of a macro.
pub const HOTKEY_ID: &str = "macro-hotkey";
/// The filter of the application list of a macro (`Ctrl+Shift+L`).
pub const APP_FILTER_ID: &str = "macro-app-filter";
/// Lines of `print` kept from a trial.
pub const CONSOLE_LINES: usize = 20;

#[derive(Debug, Clone)]
pub enum Msg {
    Text(Action),
    Tool(Tool),
    Undo,
    Redo,
    Name(String),
    Keyword(String),
    TagInput(String),
    RemoveTag(usize),
    PickTag(usize),
    ToggleIcons,
    IconFilter(String),
    PickIcon(SnippetIcon),
    Save,
    Back,
    /// The field that has the focus, after a click or `Tab`.
    Focused(Id),
    /// After a click: the widgets that think they have the focus, and the
    /// field that had it before.
    Clicked(Vec<Id>, Option<Id>),
    /// Opens the placeholder picker (`{}`, `Ctrl+Shift+P`).
    Placeholders,
    /// A line of the picker, clicked.
    PickPlaceholder(usize),
    /// Opens the guide of the placeholders.
    Guide,
    /// Macros: `Tab` (`false`) or `Shift+Tab` (`true`) in the code.
    Indent(bool),
    /// Macros: `Ctrl+/`.
    Comment,
    /// Macros: `Ctrl+G`, the cursor on the next problem.
    GoToProblem,
    /// Macros: what is typed in the shortcut field (it records keys).
    HotkeyTyped,
    /// Macros: a line of the completion, clicked.
    PickCompletion(usize),
    /// Macros: the filter of the application list.
    AppFilter(String),
    /// Macros: a line of the application list, clicked.
    PickApp(usize),
    /// Macros: « Essayer » (`Ctrl+Shift+Enter`).
    Try,
    /// Macros: opens or closes the console (`Ctrl+Shift+O`).
    ToggleConsole,
    /// The pointer entered (`Some`) or left (`None`) a popup, or the
    /// button that opens it: a click anywhere else closes the popups.
    PointerIn(Option<Popup>),
    /// The pointer entered (`Some`) or left (`None`) a button of the footer.
    Hover(Option<FooterButton>),
    /// Macros: the code scrolled to this offset.
    CodeScrolled(f32),
}

/// The popups of the editors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    Icons,
    Tags,
    Placeholders,
    Completion,
    Apps,
}

/// A button of the footer, brighter and bolder under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterButton {
    Console,
    Try,
    Save,
}

/// What a macro editor adds to the shared one.
#[derive(Debug, Clone, Default)]
pub struct MacroPart {
    /// The macro modified; `None` for a new one.
    pub original: Option<Macro>,
    pub hotkey: Option<Hotkey>,
    /// The problems of the check, on their lines (one per line, errors
    /// first), recomputed at each change.
    pub marks: Vec<Mark>,
    /// The error of the last trial, on its line until the next edit.
    pub trial_mark: Option<Mark>,
    /// What a field does wrong (name, keyword or shortcut taken…): a `!`
    /// on the field, the message in its tooltip.
    pub field_problem: Option<(Field, String)>,
    /// The rows of the code once wrapped, recomputed at each change.
    pub layout: Arc<code_layout::CodeLayout>,
    /// How far the code is scrolled.
    pub scroll: f32,
    pub completion: Option<Completion>,
    pub listening: Listening,
    /// The application list (`Ctrl+Shift+L`), its filter and selection.
    pub apps: Option<AppList>,
    /// What `print` said in the last trial (memory only, never logged).
    pub console: Vec<String>,
    pub console_open: bool,
}

impl MacroPart {
    /// The marks drawn: the error of the trial, then those of the check
    /// on other lines, in the order of the lines.
    pub fn shown_marks(&self) -> Vec<&Mark> {
        let mut marks: Vec<&Mark> = self.trial_mark.iter().collect();
        for mark in &self.marks {
            if marks.iter().all(|m| m.line != mark.line) {
                marks.push(mark);
            }
        }
        marks.sort_by_key(|m| m.line);
        marks
    }
}

/// The completion list, open under the cursor.
#[derive(Debug, Clone)]
pub struct Completion {
    pub request: complete::Request,
    pub items: Vec<complete::Item>,
    pub selected: usize,
    /// Opened by `Ctrl+Space`: stays open on an empty name.
    pub explicit: bool,
}

/// `Ctrl+Shift+K`: the next combination pressed is written as `key(…)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Listening {
    #[default]
    Off,
    On,
    /// `Alt+F4` was just recorded: the close request it makes is not one.
    AfterAltF4,
}

#[derive(Debug, Clone, Default)]
pub struct AppList {
    pub filter: String,
    pub selected: usize,
    /// The applications for the filter, best first.
    pub items: Vec<flair_core::ResultItem>,
}

/// A problem of the code, drawn on its line: the line tinted (errors red,
/// warnings yellow), the message after its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// 1-based.
    pub line: usize,
    pub error: bool,
    pub text: String,
}

/// A button of the formatting bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Style(Style),
    Link,
    Clear,
}

/// A line of the tag list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagChoice {
    Existing(String),
    Create(String),
}

/// The icon grid, open under the name field.
#[derive(Debug, Clone, Default)]
pub struct IconGrid {
    pub filter: String,
    pub selected: usize,
}

/// The placeholder picker, open over the text.
#[derive(Debug, Clone, Default)]
pub struct Picker {
    pub selected: usize,
    /// Byte offset of the `{` whose typing opened it: what follows it
    /// filters the list, and the insertion replaces both.
    pub brace: Option<usize>,
    /// Example value of each catalog entry, computed when opened.
    pub examples: Vec<String>,
}

/// A line of the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerItem {
    Placeholder(&'static catalog::Entry),
    /// `{snippet name="…"}` of another snippet.
    Snippet(String),
}

/// What can change, to know whether leaving loses something.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    name: String,
    text: String,
    icon: SnippetIcon,
    keyword: String,
    tags: Vec<String>,
    hotkey: Option<Hotkey>,
}

pub struct Editor {
    /// The snippet modified; `None` for a new one (a duplicate too).
    pub original: Option<Snippet>,
    pub content: Content,
    pub name: String,
    pub icon: SnippetIcon,
    pub keyword: String,
    pub tags: Vec<String>,
    /// Tag being typed, and the line selected in its list.
    pub tag_input: String,
    pub tag_selected: usize,
    /// Its list, computed when it changes.
    pub tag_list: Vec<TagChoice>,
    /// The last change of the tags field emptied it: the `Backspace` that
    /// did it must not also remove a tag.
    pub tag_emptied: bool,
    pub icons: Option<IconGrid>,
    pub picker: Option<Picker>,
    /// The guide is shown (in the search screen); `Escape` comes back.
    pub guide: bool,
    pub undo: Undo,
    /// `Escape` once with changes: a second one abandons them.
    pub escape_armed: bool,
    /// Error or confirmation, in the footer.
    pub footer: Option<String>,
    /// What prevents saving, shown under the fields while typing.
    pub warning: Option<String>,
    /// The field that has the focus (`None`: none, or not known yet).
    pub focus: Option<Id>,
    /// Highlighting of the text, recomputed at each change.
    pub generation: u64,
    pub lines: Arc<highlight::Lines>,
    /// Where to go back: the query and the selected row.
    pub back_input: String,
    pub back_row: Option<String>,
    /// Editing a macro.
    pub macro_part: Option<Box<MacroPart>>,
    /// The footer button under the pointer.
    pub hover: Option<FooterButton>,
    /// The popup under the pointer (with the button that opens it).
    pub pointer_in: Option<Popup>,
    initial: Draft,
}

impl std::fmt::Debug for Editor {
    // Never prints the text (privacy).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("editing", &self.original.as_ref().map(|s| &s.id))
            .finish_non_exhaustive()
    }
}

/// Line breaks as `\n` (a paste may bring `\r\n`).
fn normalize(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

impl Editor {
    /// An editor on `start`; `original` is the snippet it modifies.
    pub fn new(
        original: Option<Snippet>,
        start: &Snippet,
        back_input: String,
        back_row: Option<String>,
    ) -> Self {
        let text = normalize(start.text.clone());
        let mut editor = Self {
            original,
            content: Content::with_text(&text),
            name: start.name.clone(),
            icon: start.icon,
            keyword: start.keyword.clone().unwrap_or_default(),
            tags: start.tags.clone(),
            tag_input: String::new(),
            tag_selected: 0,
            tag_list: Vec::new(),
            tag_emptied: false,
            icons: None,
            picker: None,
            guide: false,
            undo: Undo::default(),
            escape_armed: false,
            footer: None,
            warning: None,
            focus: Some(Id::new(TEXT_ID)),
            generation: 0,
            lines: Arc::default(),
            back_input,
            back_row,
            macro_part: None,
            hover: None,
            pointer_in: None,
            initial: Draft {
                name: String::new(),
                text: String::new(),
                icon: SnippetIcon::default(),
                keyword: String::new(),
                tags: Vec::new(),
                hotkey: None,
            },
        };
        editor.initial = editor.draft();
        editor.highlight(&text);
        editor
    }

    /// An editor on the macro `start`; `original` is the macro it modifies.
    pub fn for_macro(
        original: Option<Macro>,
        start: &Macro,
        back_input: String,
        back_row: Option<String>,
    ) -> Self {
        let fields = Snippet {
            icon: start.icon,
            keyword: start.keyword.clone(),
            tags: start.tags.clone(),
            ..Snippet::new(&start.name, &start.script)
        };
        let mut editor = Self::new(None, &fields, back_input, back_row);
        editor.macro_part = Some(Box::new(MacroPart {
            original,
            hotkey: start.hotkey.clone(),
            ..MacroPart::default()
        }));
        editor.initial = editor.draft();
        let text = editor.text();
        editor.highlight(&text);
        editor
    }

    pub fn is_macro(&self) -> bool {
        self.macro_part.is_some()
    }

    /// The shortcut chosen for the macro.
    pub fn hotkey(&self) -> Option<&Hotkey> {
        self.macro_part.as_ref().and_then(|m| m.hotkey.as_ref())
    }

    /// The macro to save.
    pub fn macro_candidate(&self) -> Macro {
        let original = self.macro_part.as_ref().and_then(|m| m.original.clone());
        let mut m = original.unwrap_or_else(|| Macro {
            // No id: the store gives one.
            id: String::new(),
            ..Macro::new("", "")
        });
        m.name.clone_from(&self.name);
        m.script = self.text();
        m.icon = self.icon;
        m.keyword = Some(self.keyword.trim().to_owned()).filter(|k| !k.is_empty());
        m.tags.clone_from(&self.tags);
        m.hotkey = self.hotkey().cloned();
        m
    }

    /// Puts the cursor at the start of a line (1-based) of the code.
    pub fn go_to_line(&mut self, line: usize) {
        let text = self.text();
        let row = line.saturating_sub(1);
        let indent = text
            .split('\n')
            .nth(row)
            .map_or(0, |l| l.len() - l.trim_start().len());
        self.undo.cut();
        self.content.move_to(Cursor {
            position: Position {
                line: row,
                column: indent,
            },
            selection: None,
        });
        self.focus = Some(Id::new(TEXT_ID));
    }

    /// An edit of the code computed on its text and selection (indent,
    /// comment), recorded for undo.
    pub fn edit_code(&mut self, edit: impl FnOnce(&Snapshot) -> Snapshot) {
        let before = self.snapshot();
        let after = edit(&before);
        if after != before {
            self.undo.record(&before, Change::Other);
            self.restore(&after);
        }
    }

    /// `Enter` in the code: the line break keeps the indentation. Done with
    /// the actions of the widget, which keep its scroll.
    fn code_line_break(&mut self) {
        let before = self.snapshot();
        let (first, second) = code::line_break(&before);
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(first))));
        if let Some(second) = second {
            self.content
                .perform(Action::Edit(Edit::Paste(Arc::new(second))));
            self.content.perform(Action::Move(Motion::Up));
            self.content.perform(Action::Move(Motion::End));
        }
        self.edited(&before, Change::Other);
    }

    /// A bracket or a quote typed: closed, wrapped around the selection,
    /// or stepped over ([`code::pairing`]); `false` when typed as is.
    fn code_pair(&mut self, c: char) -> bool {
        let before = self.snapshot();
        match code::pairing(&before, c) {
            code::Pairing::Plain => return false,
            code::Pairing::Skip => {
                self.undo.cut();
                self.content.perform(Action::Move(Motion::Right));
                return true;
            }
            code::Pairing::Open(close) => {
                self.content
                    .perform(Action::Edit(Edit::Paste(Arc::new(format!("{c}{close}")))));
                self.content.perform(Action::Move(Motion::Left));
            }
            code::Pairing::Wrap(after) => {
                self.undo.record(&before, Change::Other);
                self.restore(&after);
                return true;
            }
        }
        self.edited(&before, Change::Other);
        true
    }

    /// `Backspace` in an empty pair: both chars go.
    fn code_unpair(&mut self) -> bool {
        let before = self.snapshot();
        if !code::deletes_pair(&before) {
            return false;
        }
        self.content.perform(Action::Edit(Edit::Backspace));
        self.content.perform(Action::Edit(Edit::Delete));
        self.edited(&before, Change::Delete);
        true
    }

    /// A `}` typed after the spaces of a line only: one level less.
    fn code_closing(&mut self, c: char) -> bool {
        let before = self.snapshot();
        let Some(removed) = code::closing_spaces(&before, c) else {
            return false;
        };
        for _ in 0..removed {
            self.content.perform(Action::Edit(Edit::Backspace));
        }
        self.content.perform(Action::Edit(Edit::Insert(c)));
        self.edited(&before, Change::Other);
        true
    }

    /// What the completion would replace at the cursor (nothing with a
    /// selection).
    pub fn completion_request(&self) -> Option<complete::Request> {
        let s = self.snapshot();
        if s.anchor != s.cursor {
            return None;
        }
        complete::request(&s.text, s.cursor)
    }

    /// Replaces what the completion was opened on by `item`; the cursor
    /// goes inside the parentheses of a function.
    pub fn insert_completion(&mut self, request: &complete::Request, item: &complete::Item) {
        let before = self.snapshot();
        if request.start > before.cursor || !before.text.is_char_boundary(request.start) {
            return;
        }
        let inserted = match item.kind {
            complete::ItemKind::App | complete::ItemKind::Snippet => complete::quoted(&item.insert),
            _ => item.insert.clone(),
        };
        let mut text = before.text.clone();
        text.replace_range(request.start..before.cursor, &inserted);
        let cursor = request.start + inserted.len() - item.back.min(inserted.len());
        self.undo.record(&before, Change::Other);
        self.restore(&Snapshot::new(text, cursor, cursor));
    }

    /// Writes `code` at the cursor, in place of the selection.
    pub fn insert_code(&mut self, code: &str) {
        let before = self.snapshot();
        self.content
            .perform(Action::Edit(Edit::Paste(Arc::new(code.to_owned()))));
        self.edited(&before, Change::Other);
    }

    /// After an edit: recorded for undo, highlighted.
    fn edited(&mut self, before: &Snapshot, change: Change) {
        let text = self.text();
        if text != before.text {
            self.undo.record(before, change);
            self.highlight(&text);
            self.touched();
        }
    }

    /// The text, line breaks as `\n`.
    pub fn text(&self) -> String {
        normalize(self.content.text())
    }

    fn draft(&self) -> Draft {
        Draft {
            name: self.name.clone(),
            text: self.text(),
            icon: self.icon,
            keyword: self.keyword.clone(),
            tags: self.tags.clone(),
            hotkey: self.hotkey().cloned(),
        }
    }

    /// Whether the field `id` has the focus.
    pub fn has_focus(&self, id: &'static str) -> bool {
        self.focus.as_ref() == Some(&Id::new(id))
    }

    /// Whether leaving now would lose changes.
    pub fn is_dirty(&self) -> bool {
        self.draft() != self.initial
    }

    fn highlight(&mut self, text: &str) {
        self.generation += 1;
        self.lines = Arc::new(if self.is_macro() {
            highlight::code_spans(text)
        } else {
            highlight::spans(text)
        });
    }

    /// Something changed: the footer and a pending `Escape` no longer apply.
    pub fn touched(&mut self) {
        self.escape_armed = false;
        self.footer = None;
    }

    pub fn snapshot(&self) -> Snapshot {
        let text = self.text();
        let c = self.content.cursor();
        let cursor = editing::offset(&text, c.position.line, c.position.column);
        let anchor = c
            .selection
            .map_or(cursor, |p| editing::offset(&text, p.line, p.column));
        Snapshot::new(text, anchor, cursor)
    }

    pub fn restore(&mut self, s: &Snapshot) {
        let position = |offset: usize| {
            let (line, column) = editing::position(&s.text, offset);
            Position { line, column }
        };
        self.content = Content::with_text(&s.text);
        self.content.move_to(Cursor {
            position: position(s.cursor),
            selection: (s.anchor != s.cursor).then(|| position(s.anchor)),
        });
        self.highlight(&s.text);
        self.touched();
    }

    /// An action of the text widget, recorded for undo when it edits.
    pub fn perform(&mut self, action: Action) {
        let Action::Edit(edit) = &action else {
            if matches!(action, Action::Click(_)) {
                self.focus = Some(Id::new(TEXT_ID));
            }
            if !matches!(action, Action::Scroll { .. }) {
                self.undo.cut();
            }
            self.content.perform(action);
            return;
        };
        if self.is_macro() {
            match edit {
                Edit::Enter => return self.code_line_break(),
                Edit::Insert(c) if self.code_pair(*c) || self.code_closing(*c) => return,
                Edit::Backspace if self.code_unpair() => return,
                _ => {}
            }
        }
        let change = match edit {
            Edit::Insert(c) => Change::Insert(*c),
            Edit::Enter => Change::Insert('\n'),
            Edit::Backspace | Edit::Delete => Change::Delete,
            Edit::Paste(_) | Edit::Indent | Edit::Unindent => Change::Other,
        };
        let before = self.snapshot();
        // Replacing a selection is a step of its own.
        let change = if before.range().is_empty() {
            change
        } else {
            Change::Other
        };
        self.content.perform(action);
        self.edited(&before, change);
    }

    /// A button or shortcut of the formatting bar.
    pub fn tool(&mut self, tool: Tool) {
        let before = self.snapshot();
        let after = match tool {
            Tool::Style(style) => editing::toggle(&before, style),
            Tool::Link => editing::link(&before),
            Tool::Clear => editing::clear_formatting(&before),
        };
        if after != before {
            self.undo.record(&before, Change::Other);
            self.restore(&after);
        }
    }

    /// What follows the `{` that opened the picker, up to the cursor;
    /// `None` when the picker no longer applies (cursor moved before it,
    /// something else than a name typed).
    pub fn picker_filter(&self) -> Option<String> {
        let picker = self.picker.as_ref()?;
        let Some(brace) = picker.brace else {
            return Some(String::new());
        };
        let s = self.snapshot();
        let typed = s.text.get(brace..s.cursor)?.strip_prefix('{')?;
        (s.anchor == s.cursor
            && typed
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .then(|| typed.to_owned())
    }

    /// Lines of the picker: the catalog entries matching the filter, then
    /// the other snippets to cite.
    pub fn picker_items(&self, snippets: &[String]) -> Vec<PickerItem> {
        let filter = self.picker_filter().unwrap_or_default();
        let mut items: Vec<PickerItem> = catalog::PLACEHOLDERS
            .iter()
            .filter(|e| e.name.contains(&filter))
            .map(PickerItem::Placeholder)
            .collect();
        let own = fold_text(&self.name);
        let folded = fold_text(&filter);
        items.extend(
            snippets
                .iter()
                .filter(|n| fold_text(n) != own)
                .filter(|n| {
                    filter.is_empty()
                        || "snippet".starts_with(&filter)
                        || filter.starts_with("snippet")
                        || fold_text(n).contains(&folded)
                })
                .map(|n| PickerItem::Snippet(n.clone())),
        );
        items
    }

    /// Inserts a line of the picker at the cursor (in place of the `{` that
    /// opened it and what follows): its simple form, or with its options
    /// (`Tab`), the value to replace selected.
    pub fn insert_placeholder(&mut self, item: &PickerItem, with_options: bool) {
        let before = self.snapshot();
        let range = match self.picker.as_ref().and_then(|p| p.brace) {
            Some(brace) if self.picker_filter().is_some() => brace..before.cursor,
            _ => before.range(),
        };
        let (inserted, selected) = match item {
            PickerItem::Placeholder(e) if with_options => (e.form.to_owned(), e.form_value()),
            PickerItem::Placeholder(e) => (e.base(), None),
            PickerItem::Snippet(name) => {
                let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
                (format!("{{snippet name=\"{escaped}\"}}"), None)
            }
        };
        let mut text = before.text.clone();
        text.replace_range(range.clone(), &inserted);
        let (anchor, cursor) = match selected {
            Some(v) => (range.start + v.start, range.start + v.end),
            None => {
                let end = range.start + inserted.len();
                (end, end)
            }
        };
        let after = Snapshot::new(text, anchor, cursor);
        self.picker = None;
        self.undo.record(&before, Change::Other);
        self.restore(&after);
    }

    pub fn undo(&mut self) {
        let current = self.snapshot();
        if let Some(previous) = self.undo.undo(current) {
            self.restore(&previous);
        }
    }

    pub fn redo(&mut self) {
        let current = self.snapshot();
        if let Some(next) = self.undo.redo(current) {
            self.restore(&next);
        }
    }

    /// The snippet to save.
    pub fn candidate(&self) -> Snippet {
        let mut s = match &self.original {
            Some(original) => original.clone(),
            // No id: the store gives one.
            None => Snippet {
                id: String::new(),
                ..Snippet::new("", "")
            },
        };
        s.name.clone_from(&self.name);
        s.text = self.text();
        s.icon = self.icon;
        s.keyword = Some(self.keyword.trim().to_owned()).filter(|k| !k.is_empty());
        s.tags.clone_from(&self.tags);
        s
    }

    /// Number of chars of the text, when close to the limit (shown then).
    pub fn counter(&self) -> Option<usize> {
        let chars = self.text().chars().count();
        (chars * 10 >= MAX_TEXT_CHARS * 9).then_some(chars)
    }

    /// The tag list for what is typed: existing tags not chosen yet, ranked,
    /// then « create » when no tag has this name.
    pub fn tag_choices(&self, existing: &[String]) -> Vec<TagChoice> {
        let typed = self.tag_input.trim();
        if typed.is_empty() {
            return Vec::new();
        }
        let chosen = |tag: &str| {
            self.tags
                .iter()
                .any(|t| t.to_lowercase() == tag.to_lowercase())
        };
        let prepared = Prepared::new(typed);
        let mut ranker = Ranker::new();
        let mut found: Vec<(f32, &String)> = existing
            .iter()
            .filter(|t| !chosen(t))
            .filter_map(|t| ranker.match_text(&prepared, t).map(|m| (m.score, t)))
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let exists = existing
            .iter()
            .any(|t| t.to_lowercase() == typed.to_lowercase());
        let create = !exists && !chosen(typed);
        let room = design::EDITOR_POPUP_ROWS - usize::from(create);
        let mut choices: Vec<TagChoice> = found
            .into_iter()
            .take(room)
            .map(|(_, t)| TagChoice::Existing(t.clone()))
            .collect();
        if create {
            choices.push(TagChoice::Create(typed.to_owned()));
        }
        choices
    }

    /// Adds a tag from the list; the field empties.
    pub fn add_tag(&mut self, choice: &TagChoice) {
        let tag = match choice {
            TagChoice::Existing(t) | TagChoice::Create(t) => t.trim().to_owned(),
        };
        if !tag.is_empty()
            && !self
                .tags
                .iter()
                .any(|t| t.to_lowercase() == tag.to_lowercase())
        {
            self.tags.push(tag);
        }
        self.tag_input.clear();
        self.tag_selected = 0;
        self.tag_list.clear();
        self.touched();
    }

    /// Icons of the grid, filtered by their name (Lucide or translated).
    pub fn icon_choices(&self, i18n: &I18n) -> Vec<SnippetIcon> {
        let filter = fold_text(self.icons.as_ref().map_or("", |g| g.filter.trim()));
        SnippetIcon::ALL
            .into_iter()
            .filter(|icon| {
                filter.is_empty()
                    || fold_text(icon.name()).contains(&filter)
                    || fold_text(&i18n.t(&format!("snippet-icon-{}", icon.name())))
                        .contains(&filter)
            })
            .collect()
    }

    /// Moves the selection of the icon grid (arrows).
    pub fn move_icon(&mut self, dx: isize, dy: isize, count: usize) {
        let Some(grid) = &mut self.icons else { return };
        if count == 0 {
            return;
        }
        #[allow(clippy::cast_possible_wrap)]
        let columns = design::EDITOR_ICON_COLUMNS as isize;
        #[allow(clippy::cast_possible_wrap)]
        let next = grid.selected.min(count - 1) as isize + dx + dy * columns;
        #[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
        if (0..count as isize).contains(&next) {
            grid.selected = next as usize;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        let mut s = Snippet::new("Adresse", text);
        s.tags = vec!["travail".into()];
        Editor::new(Some(s.clone()), &s, "> snippets".into(), None)
    }

    fn type_text(e: &mut Editor, text: &str) {
        for c in text.chars() {
            e.perform(Action::Edit(Edit::Insert(c)));
        }
    }

    #[test]
    fn typing_is_undone_by_word_and_redone() {
        let mut e = editor("");
        assert!(!e.is_dirty());
        type_text(&mut e, "Bonjour Jeanne");
        assert!(e.is_dirty());
        e.undo();
        assert_eq!(e.text(), "Bonjour");
        e.undo();
        assert_eq!(e.text(), "");
        assert!(!e.is_dirty());
        e.redo();
        e.redo();
        assert_eq!(e.text(), "Bonjour Jeanne");
    }

    #[test]
    fn formatting_applies_to_the_selection_and_is_undone() {
        let mut e = editor("un mot");
        e.content.move_to(Cursor {
            position: Position { line: 0, column: 6 },
            selection: Some(Position { line: 0, column: 3 }),
        });
        e.tool(Tool::Style(Style::Bold));
        assert_eq!(e.text(), "un **mot**");
        let s = e.snapshot();
        assert_eq!(&s.text[s.range()], "mot");
        // Highlighted: markers and bold text.
        assert_eq!(
            e.lines[0],
            vec![
                (3..5, highlight::Kind::BoldMarker),
                (5..8, highlight::Kind::Bold),
                (8..10, highlight::Kind::BoldMarker)
            ]
        );
        e.tool(Tool::Style(Style::Bold));
        assert_eq!(e.text(), "un mot");
        e.undo();
        assert_eq!(e.text(), "un **mot**");
        e.undo();
        assert_eq!(e.text(), "un mot");
    }

    #[test]
    fn multi_line_text_keeps_its_positions() {
        let mut e = editor("é\nligne deux");
        e.content.move_to(Cursor {
            position: Position { line: 1, column: 5 },
            selection: Some(Position { line: 1, column: 0 }),
        });
        e.tool(Tool::Style(Style::Italic));
        assert_eq!(e.text(), "é\n*ligne* deux");
        // As the arrows do: the selection ends, then the line start.
        e.perform(Action::Move(Motion::Left));
        e.perform(Action::Move(Motion::Home));
        type_text(&mut e, "x");
        assert_eq!(e.text(), "é\nx*ligne* deux");
    }

    #[test]
    fn the_candidate_has_the_fields() {
        let mut e = editor("texte");
        e.name = "Adresse pro".into();
        e.keyword = " ;adr ".into();
        e.icon = SnippetIcon::MapPin;
        let s = e.candidate();
        assert_eq!(
            s.id,
            e.original
                .as_ref()
                .map(|o| o.id.clone())
                .unwrap_or_default()
        );
        assert_eq!(
            (
                s.name.as_str(),
                s.text.as_str(),
                s.keyword.as_deref(),
                s.icon
            ),
            ("Adresse pro", "texte", Some(";adr"), SnippetIcon::MapPin)
        );
        let new = Editor::new(None, &Snippet::default(), String::new(), None);
        assert!(new.candidate().id.is_empty());
        assert!(new.candidate().created > 0);
    }

    #[test]
    fn tags_are_chosen_from_a_ranked_list_or_created() {
        let mut e = editor("");
        let existing = [
            "travail".to_owned(),
            "perso".to_owned(),
            "Personnel".to_owned(),
        ];
        e.tag_input = "per".into();
        let choices = e.tag_choices(&existing);
        assert_eq!(choices.len(), 3);
        assert!(choices.contains(&TagChoice::Existing("perso".into())));
        assert!(choices.contains(&TagChoice::Existing("Personnel".into())));
        assert_eq!(choices[2], TagChoice::Create("per".into()));
        // Already chosen, or existing with another case: not offered again.
        e.tag_input = "TRAVAIL".into();
        assert_eq!(e.tag_choices(&existing), []);
        // An existing tag with this name: nothing to create.
        e.tag_input = "Perso".into();
        let choices = e.tag_choices(&existing);
        assert!(choices.contains(&TagChoice::Existing("perso".into())));
        assert!(!choices.iter().any(|c| matches!(c, TagChoice::Create(_))));
        e.add_tag(&TagChoice::Existing("perso".into()));
        assert_eq!(e.tags, ["travail", "perso"]);
        assert!(e.tag_input.is_empty());
    }

    #[test]
    fn the_icon_grid_moves_within_bounds() {
        let mut e = editor("");
        e.icons = Some(IconGrid::default());
        let count = SnippetIcon::ALL.len();
        e.move_icon(0, -1, count);
        assert_eq!(e.icons.as_ref().map(|g| g.selected), Some(0));
        e.move_icon(1, 1, count);
        assert_eq!(
            e.icons.as_ref().map(|g| g.selected),
            Some(design::EDITOR_ICON_COLUMNS + 1)
        );
        e.move_icon(0, 100, count);
        assert_eq!(
            e.icons.as_ref().map(|g| g.selected),
            Some(design::EDITOR_ICON_COLUMNS + 1)
        );
    }

    #[test]
    fn the_counter_shows_near_the_limit() {
        assert_eq!(editor("abc").counter(), None);
        let long = "a".repeat(MAX_TEXT_CHARS * 9 / 10 + 1);
        assert_eq!(editor(&long).counter(), Some(long.len()));
    }
}
