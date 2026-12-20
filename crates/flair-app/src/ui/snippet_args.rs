//! Using a snippet: its placeholders evaluated off the interface thread,
//! then pasted or copied (`snippet_paste`). A snippet with
//! `{argument}` first opens the arguments screen (`PROMPT_SNIPPET.md`
//! section 6.4), laid out like the search: the header shows the snippet or
//! the macro, the list one row per argument (its name, its field), the
//! choices of the focused argument with `options` under it, and for a
//! snippet the live preview of the text below the list.
//!
//! Privacy: values, the clipboard and the expanded text are never logged.

use std::collections::HashMap;
use std::sync::Arc;

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::operation;
use iced::widget::{
    Id, column, container, mouse_area, row, scrollable, space, svg, text, text_input,
};
use iced::{Element, Fill, Length, Padding, Task, alignment};

use flair_core::macros::check::{Argument as MacroArgument, ArgumentKey as MacroArgumentKey};
use flair_core::result::{BuiltinIcon, SnippetMode};
use flair_core::snippets::SnippetIcon;
use flair_core::snippets::placeholder::ArgumentKey;
use flair_platform::expansion::Typed;
use flair_providers::calc::{Calculator, Clock, SystemClock};
use flair_providers::snippets::expand::{self, Argument, Env, Expanded};

use super::view::{INTER, INTER_MEDIUM};
use super::{Flair, INPUT_ID, Message};
use crate::assets;
use crate::design;
use crate::style::Palette;

/// The scrollable list of the arguments.
const LIST_ID: &str = "snippet-args-list";

/// Id of the field of an argument.
fn field_id(index: usize) -> Id {
    Id::from(format!("snippet-arg-{index}"))
}

#[derive(Debug, Clone)]
pub enum ArgsMsg {
    Input(usize, String),
    /// A choice of the focused argument, clicked.
    Pick(usize),
    /// The row of an argument under the pointer (a click in its field
    /// reaches only the field).
    Hover(Option<usize>),
    Scrolled(f32),
    /// A preview computed for a generation of the values.
    Preview(u64, String),
}

/// A row of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Argument(usize),
    /// A choice of the focused argument, under it.
    Choice(usize),
}

impl Line {
    fn height(self) -> f32 {
        match self {
            Self::Argument(_) => design::ROW_HEIGHT_SINGLE,
            Self::Choice(_) => design::ARGS_CHOICE_HEIGHT,
        }
    }
}

/// Names and texts of the snippets, for `{snippet name="…"}`.
type Library = Arc<Vec<(String, String)>>;

fn lookup(library: &Library) -> impl Fn(&str) -> Option<String> + '_ {
    move |name: &str| {
        let name = name.to_lowercase();
        library
            .iter()
            .find(|(n, _)| n.to_lowercase() == name)
            .map(|(_, t)| t.clone())
    }
}

/// What a background expansion needs (owned: it runs on its own thread).
struct Job {
    source: String,
    library: Library,
    clipboard: Option<String>,
    arguments: HashMap<ArgumentKey, String>,
    calculator: Option<Arc<Calculator>>,
    french: bool,
    plain_only: bool,
}

impl Job {
    fn run(self) -> Expanded {
        let snippet = lookup(&self.library);
        let calculator = self.calculator.clone();
        let calculate = move |e: &str| calculator.as_ref().and_then(|c| c.main_result(e));
        let env = Env {
            now: self
                .calculator
                .as_ref()
                .map_or_else(|| SystemClock.now(), |c| c.now()),
            french: self.calculator.as_ref().map_or(self.french, |c| c.french()),
            order: self
                .calculator
                .as_ref()
                .map_or(flair_core::lexicon::DateOrder::Dmy, |c| c.date_order()),
            clipboard: self.clipboard.as_deref(),
            arguments: &self.arguments,
            snippet: &snippet,
            calculate: &calculate,
        };
        expand::expand(&self.source, &env, self.plain_only)
    }
}

/// A snippet expanded, ready to paste or copy.
#[derive(Debug, Clone)]
pub struct Ready {
    pub expanded: Expanded,
    pub row: String,
    pub id: String,
    pub mode: SnippetMode,
    /// The keyword it replaces.
    pub typed: Option<Typed>,
}

/// The arguments screen.
pub struct Args {
    id: String,
    row: String,
    mode: SnippetMode,
    /// The keyword it replaces.
    typed: Option<Typed>,
    name: String,
    icon: SnippetIcon,
    source: String,
    library: Library,
    clipboard: Option<String>,
    questions: Vec<Argument>,
    values: Vec<String>,
    /// The argument with the focus.
    focus: usize,
    /// The choice of the focused argument selected with the arrows.
    choice: Option<usize>,
    /// The argument row under the pointer.
    hovered: Option<usize>,
    /// Offset of the list.
    scroll: f32,
    /// A required argument left empty at `Enter`.
    missing: Option<usize>,
    preview: String,
    generation: u64,
    /// A macro asks them: the keys of its arguments, in the order of the
    /// fields; no preview.
    for_macro: Option<Vec<MacroArgumentKey>>,
}

// The values and the preview may be private: never printed.
impl std::fmt::Debug for Args {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Args")
            .field("id", &self.id)
            .field("arguments", &self.questions.len())
            .field("focus", &self.focus)
            .finish_non_exhaustive()
    }
}

impl Args {
    pub(super) fn focused_field(&self) -> Id {
        field_id(self.focus)
    }

    /// A snippet shows the preview of its text; a macro does not.
    fn has_preview(&self) -> bool {
        self.for_macro.is_none()
    }

    #[cfg(test)]
    pub fn choice(&self) -> Option<usize> {
        self.choice
    }

    #[cfg(test)]
    pub fn missing(&self) -> Option<usize> {
        self.missing
    }

    #[cfg(test)]
    pub fn focus(&self) -> usize {
        self.focus
    }

    #[cfg(test)]
    pub fn values(&self) -> &[String] {
        &self.values
    }

    fn arguments(&self) -> HashMap<ArgumentKey, String> {
        self.questions
            .iter()
            .zip(&self.values)
            .map(|(q, v)| (q.key.clone(), v.clone()))
            .collect()
    }

    /// The choices of the focused argument matching what is typed (all of
    /// them when the value is one of them).
    fn choices(&self) -> Vec<&str> {
        let Some(q) = self.questions.get(self.focus) else {
            return Vec::new();
        };
        let typed = self.values[self.focus].to_lowercase();
        let all: Vec<&str> = q.choices.iter().map(String::as_str).collect();
        if typed.is_empty() || all.iter().any(|c| c.to_lowercase() == typed) {
            return all;
        }
        all.into_iter()
            .filter(|c| c.to_lowercase().contains(&typed))
            .collect()
    }

    /// The rows of the list: each argument, the choices of the focused one
    /// under it.
    fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::with_capacity(self.questions.len());
        for i in 0..self.questions.len() {
            lines.push(Line::Argument(i));
            if i == self.focus {
                lines.extend((0..self.choices().len()).map(Line::Choice));
            }
        }
        lines
    }

    /// The row selected: a choice, or the focused argument.
    fn selected(&self) -> Line {
        self.choice.map_or(Line::Argument(self.focus), Line::Choice)
    }

    /// The last argument: `Enter` there uses the snippet or plays the macro.
    fn on_last(&self) -> bool {
        self.focus + 1 >= self.questions.len()
    }

    /// `Argument 1` for an unnamed one.
    fn label(&self, index: usize, argument_word: &str) -> String {
        match &self.questions[index].name {
            Some(name) => name.clone(),
            None => format!("{argument_word} {}", index + 1),
        }
    }
}

impl Flair {
    fn library(&self) -> Library {
        let snippets = self
            .snippets
            .store()
            .map(|mut s| {
                s.snippets()
                    .iter()
                    .map(|x| (x.name.clone(), x.text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Arc::new(snippets)
    }

    fn calculator(&self) -> Option<Arc<Calculator>> {
        self.sources.as_ref().and_then(|s| s.calc.calculator())
    }

    /// An example evaluated now (picker, guide), as plain text: the value
    /// of `{name}`'s example from the language files, or the example itself
    /// when its value says nothing (clipboard, cursor, a missing snippet).
    pub(in crate::ui) fn placeholder_example(&self, name: &str) -> String {
        let source = self.i18n.t(&format!("placeholder-{name}-example"));
        if matches!(name, "clipboard" | "cursor") {
            return source;
        }
        let value = self.evaluate_now(&source);
        if value.trim().is_empty() {
            source
        } else {
            value
        }
    }

    /// The value of `{name}` alone, now (the picker): the date, the
    /// time…; empty for those that need more (clipboard, arguments…).
    pub(in crate::ui) fn placeholder_now(&self, name: &str) -> String {
        if matches!(name, "date" | "time" | "datetime" | "day" | "uuid") {
            self.evaluate_now(&format!("{{{name}}}"))
        } else {
            String::new()
        }
    }

    fn evaluate_now(&self, source: &str) -> String {
        Job {
            source: source.to_owned(),
            library: self.library(),
            clipboard: None,
            arguments: HashMap::new(),
            calculator: self.calculator(),
            french: self.i18n.lang() == flair_core::i18n::Lang::Fr,
            plain_only: true,
        }
        .run()
        .plain
    }

    /// Uses a snippet: the arguments screen when it has some, otherwise
    /// its expansion right away. Counted as a use (frecency) once expanded.
    pub(super) fn use_snippet(
        &mut self,
        row_id: &str,
        id: &str,
        mode: SnippetMode,
    ) -> Task<Message> {
        self.use_snippet_for(row_id, id, mode, None)
    }

    /// The same for a keyword typed in another application: arguments that
    /// all have a default are not asked.
    pub(super) fn use_snippet_for(
        &mut self,
        row_id: &str,
        id: &str,
        mode: SnippetMode,
        typed: Option<Typed>,
    ) -> Task<Message> {
        let found = self.snippets.store().and_then(|mut store| {
            store
                .get(id)
                .map(|s| (s.text.clone(), s.name.clone(), s.icon))
        });
        let Some((source, name, icon)) = found else {
            return Task::none();
        };
        let library = self.library();
        let questions = expand::arguments(&source, &lookup(&library));
        // Read once, and only when the snippet needs it.
        let clipboard = expand::reads_clipboard(&source, &lookup(&library))
            .then(flair_platform::clipboard::text)
            .flatten();
        if questions.is_empty() || (typed.is_some() && !questions.iter().any(Argument::required)) {
            return self.expand_snippet(
                Job {
                    source,
                    library,
                    clipboard,
                    arguments: HashMap::new(),
                    calculator: self.calculator(),
                    french: self.i18n.lang() == flair_core::i18n::Lang::Fr,
                    plain_only: mode == SnippetMode::PastePlain,
                },
                row_id,
                id,
                mode,
                typed,
            );
        }
        tracing::info!(%id, arguments = questions.len(), "snippet arguments asked");
        let values = vec![String::new(); questions.len()];
        self.args = Some(Box::new(Args {
            id: id.to_owned(),
            row: row_id.to_owned(),
            mode,
            typed,
            name,
            icon,
            source,
            library,
            clipboard,
            questions,
            values,
            focus: 0,
            choice: None,
            hovered: None,
            scroll: 0.0,
            missing: None,
            preview: String::new(),
            generation: 0,
            for_macro: None,
        }));
        Task::batch([
            operation::focus(field_id(0)),
            self.refresh_preview(),
            self.resize(),
        ])
    }

    /// The arguments of a macro, asked before it is played: the header
    /// shows the macro, the list its arguments.
    pub(super) fn ask_macro_arguments(
        &mut self,
        id: &str,
        name: &str,
        icon: SnippetIcon,
        arguments: Vec<MacroArgument>,
    ) -> Task<Message> {
        let keys: Vec<MacroArgumentKey> = arguments.iter().map(|a| a.key.clone()).collect();
        let questions: Vec<Argument> = arguments
            .into_iter()
            .enumerate()
            .map(|(i, a)| Argument {
                key: ArgumentKey::Unnamed(i + 1),
                name: Some(match a.key {
                    MacroArgumentKey::Named(name) => name,
                    MacroArgumentKey::Unnamed { snippet, index } => format!("{snippet} {index}"),
                }),
                default: a.default,
                choices: a.choices,
            })
            .collect();
        self.args = Some(Box::new(Args {
            id: id.to_owned(),
            row: format!("{}{id}", flair_providers::macros::ID_PREFIX),
            mode: SnippetMode::Paste,
            typed: None,
            name: name.to_owned(),
            icon,
            source: String::new(),
            library: Arc::new(Vec::new()),
            clipboard: None,
            values: vec![String::new(); questions.len()],
            questions,
            focus: 0,
            choice: None,
            hovered: None,
            scroll: 0.0,
            missing: None,
            preview: String::new(),
            generation: 0,
            for_macro: Some(keys),
        }));
        Task::batch([operation::focus(field_id(0)), self.resize()])
    }

    /// Expands off the interface thread; [`Message::SnippetReady`] pastes.
    fn expand_snippet(
        &mut self,
        job: Job,
        row: &str,
        id: &str,
        mode: SnippetMode,
        typed: Option<Typed>,
    ) -> Task<Message> {
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        let (row, id) = (row.to_owned(), id.to_owned());
        std::thread::spawn(move || {
            let expanded = job.run();
            let _ = tx.send(Ready {
                expanded,
                row,
                id,
                mode,
                typed,
            });
        });
        Task::perform(rx, |ready| match ready {
            Ok(ready) => Message::SnippetReady(Box::new(ready)),
            Err(_) => Message::DevRedraw,
        })
    }

    /// The expansion is done: pastes or copies it (as HTML and plain text
    /// when it has formatting), then hides.
    pub(super) fn snippet_ready(&mut self, ready: Ready) -> Task<Message> {
        let Ready {
            expanded,
            row,
            id,
            mode,
            typed,
        } = ready;
        tracing::info!(
            %id,
            ?mode,
            formatted = expanded.html.is_some(),
            chars = expanded.plain.chars().count(),
            "snippet used"
        );
        if let Some(sources) = &self.sources {
            sources.record_launch(&row);
        }
        self.args = None;
        match typed {
            Some(typed) => self.replace_keyword(expanded, typed),
            None => self.deliver_snippet(expanded, mode),
        }
    }

    /// Computes the preview of the values typed, off the interface thread.
    fn refresh_preview(&mut self) -> Task<Message> {
        let calculator = self.calculator();
        let french = self.i18n.lang() == flair_core::i18n::Lang::Fr;
        let Some(args) = self.args.as_deref_mut() else {
            return Task::none();
        };
        // A macro shows its script, not computed.
        if args.for_macro.is_some() {
            return Task::none();
        }
        args.generation += 1;
        let generation = args.generation;
        let job = Job {
            source: args.source.clone(),
            library: Arc::clone(&args.library),
            clipboard: args.clipboard.clone(),
            arguments: args.arguments(),
            calculator,
            french,
            plain_only: true,
        };
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job.run().plain);
        });
        Task::perform(rx, move |plain| {
            Message::Args(ArgsMsg::Preview(generation, plain.unwrap_or_default()))
        })
    }

    pub(super) fn on_args(&mut self, message: ArgsMsg) -> Task<Message> {
        let Some(args) = self.args.as_deref_mut() else {
            return Task::none();
        };
        match message {
            ArgsMsg::Input(i, value) => {
                if let Some(v) = args.values.get_mut(i) {
                    *v = value;
                    args.focus = i;
                    args.choice = None;
                    if args.missing == Some(i) {
                        args.missing = None;
                    }
                    return Task::batch([self.refresh_preview(), self.resize()]);
                }
                Task::none()
            }
            ArgsMsg::Pick(n) => {
                args.choice = Some(n);
                self.pick_choice();
                let next = self.next_argument();
                Task::batch([self.refresh_preview(), next])
            }
            ArgsMsg::Hover(hovered) => {
                args.hovered = hovered;
                Task::none()
            }
            ArgsMsg::Scrolled(y) => {
                args.scroll = y;
                Task::none()
            }
            ArgsMsg::Preview(generation, plain) => {
                if generation != args.generation {
                    return Task::none();
                }
                args.preview = plain;
                // The window follows the number of lines.
                self.resize()
            }
        }
    }

    /// The selected choice becomes the value of the focused argument.
    fn pick_choice(&mut self) -> bool {
        let Some(args) = self.args.as_deref_mut() else {
            return false;
        };
        let Some(choice) = args
            .choice
            .and_then(|n| args.choices().get(n).map(|c| (*c).to_owned()))
        else {
            return false;
        };
        args.values[args.focus] = choice;
        args.choice = None;
        if args.missing == Some(args.focus) {
            args.missing = None;
        }
        true
    }

    fn focus_argument(&mut self, index: usize) -> Task<Message> {
        if let Some(args) = self.args.as_deref_mut() {
            args.focus = index;
            args.choice = None;
        }
        Task::batch([
            operation::focus(field_id(index)),
            self.resize(),
            self.args_visible(),
        ])
    }

    /// To the next argument, if there is one.
    fn next_argument(&mut self) -> Task<Message> {
        match self.args.as_deref() {
            Some(args) if !args.on_last() => self.focus_argument(args.focus + 1),
            _ => self.resize(),
        }
    }

    /// A click on the row of an argument (or in its field) focuses it.
    pub(super) fn args_clicked(&mut self) -> Task<Message> {
        match self.args.as_deref().and_then(|a| a.hovered) {
            Some(i) => self.focus_argument(i),
            None => Task::none(),
        }
    }

    /// Scrolls the list so the selected row is visible.
    fn args_visible(&self) -> Task<Message> {
        let Some(args) = self.args.as_deref() else {
            return Task::none();
        };
        let lines = args.lines();
        let selected = args.selected();
        let Some(index) = lines.iter().position(|l| *l == selected) else {
            return Task::none();
        };
        let top: f32 = lines[..index].iter().map(|l| l.height()).sum();
        let bottom = top + selected.height();
        let viewport =
            design::args_list_height(lines.iter().map(|l| l.height())) - 2.0 * design::LIST_PADDING;
        let y = if top < args.scroll {
            top
        } else if bottom > args.scroll + viewport {
            bottom - viewport
        } else {
            return Task::none();
        };
        operation::scroll_to(
            Id::new(LIST_ID),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// The argument field with the focus (development screenshots).
    pub(super) fn args_focus(&self) -> usize {
        self.args.as_deref().map_or(0, |a| a.focus)
    }

    /// Back to the search, as it was (or to the application of the keyword).
    pub(super) fn close_args(&mut self) -> Task<Message> {
        // Opened by a keyword: back to the application, its text untouched.
        if self.args.take().is_some_and(|a| a.typed.is_some()) {
            return self.hide();
        }
        Task::batch([operation::focus(Id::new(INPUT_ID)), self.resize()])
    }

    pub(super) fn args_key(&mut self, key: &Key, modifiers: Modifiers) -> Task<Message> {
        let Some(args) = self.args.as_deref_mut() else {
            return Task::none();
        };
        let count = args.questions.len();
        let choices = args.choices().len();
        match key {
            Key::Named(Named::Escape) => self.close_args(),
            Key::Named(Named::Tab) => {
                let next = if modifiers.shift() {
                    (args.focus + count - 1) % count
                } else {
                    (args.focus + 1) % count
                };
                self.focus_argument(next)
            }
            // The rows one after the other: an argument, its choices, the
            // next argument.
            Key::Named(Named::ArrowDown) => match args.choice {
                None if choices > 0 => {
                    args.choice = Some(0);
                    self.args_visible()
                }
                Some(n) if n + 1 < choices => {
                    args.choice = Some(n + 1);
                    self.args_visible()
                }
                _ if args.focus + 1 < count => {
                    let next = args.focus + 1;
                    self.focus_argument(next)
                }
                _ => Task::none(),
            },
            Key::Named(Named::ArrowUp) => match args.choice {
                Some(n) => {
                    args.choice = n.checked_sub(1);
                    self.args_visible()
                }
                None if args.focus > 0 => {
                    let previous = args.focus - 1;
                    self.focus_argument(previous)
                }
                None => Task::none(),
            },
            // `Enter` picks the selected choice and goes on to the next
            // argument, the last one uses; `Ctrl+Enter` uses from anywhere.
            Key::Named(Named::Enter) => {
                let picked = self.pick_choice();
                let last = self.args.as_deref().is_some_and(Args::on_last);
                if modifiers.control() || last {
                    return self.submit_args();
                }
                let next = self.next_argument();
                if picked {
                    Task::batch([self.refresh_preview(), next])
                } else {
                    next
                }
            }
            _ => Task::none(),
        }
    }

    /// `Enter`: expands, unless a required argument is empty (its field
    /// then gets the focus and says so in accent).
    fn submit_args(&mut self) -> Task<Message> {
        let calculator = self.calculator();
        let french = self.i18n.lang() == flair_core::i18n::Lang::Fr;
        let Some(args) = self.args.as_deref_mut() else {
            return Task::none();
        };
        let empty = args
            .questions
            .iter()
            .zip(&args.values)
            .position(|(q, v)| q.required() && v.trim().is_empty());
        if let Some(i) = empty {
            args.missing = Some(i);
            return self.focus_argument(i);
        }
        if let Some(keys) = &args.for_macro {
            // An argument left empty takes its default (`arg(name, default)`).
            let values: HashMap<MacroArgumentKey, String> = keys
                .iter()
                .cloned()
                .zip(args.values.iter().cloned())
                .collect();
            let id = args.id.clone();
            self.args = None;
            return self.start_macro(&id, values);
        }
        let job = Job {
            source: args.source.clone(),
            library: Arc::clone(&args.library),
            clipboard: args.clipboard.clone(),
            arguments: args.arguments(),
            calculator,
            french,
            plain_only: args.mode == SnippetMode::PastePlain,
        };
        let (row, id, mode) = (args.row.clone(), args.id.clone(), args.mode);
        let typed = args.typed.clone();
        self.expand_snippet(job, &row, &id, mode, typed)
    }

    /// Height of the arguments screen: the list (up to
    /// `ARGS_VISIBLE_ROWS` rows, the rest scrolls) and for a snippet its
    /// preview, as tall as its lines.
    pub(super) fn args_height(&self) -> f32 {
        let Some(a) = self.args.as_deref() else {
            return design::window_height([]);
        };
        let preview = a.has_preview().then(|| {
            super::fit::wrapped_lines(
                &a.preview,
                INTER,
                design::TITLE_SIZE,
                design::ARGS_PREVIEW_LINE_HEIGHT,
                design::args_preview_width(),
            )
        });
        design::args_window_height(a.lines().iter().map(|l| l.height()), preview)
    }

    /// `Ctrl+↵ Coller` in the header, the action of the screen.
    fn args_action(&self, args: &Args) -> String {
        let id = match (&args.for_macro, args.mode) {
            (Some(_), _) => "action-play",
            (None, SnippetMode::Copy) => "action-copy",
            (None, _) => "action-paste",
        };
        self.i18n.t(id)
    }

    pub(super) fn args_view<'a>(&'a self, args: &'a Args, p: Palette) -> Element<'a, Message> {
        let action = self.args_action(args);
        let icon = svg(assets::builtin(BuiltinIcon::Snippet(args.icon)))
            .width(design::LOGO_SIZE)
            .height(design::LOGO_SIZE)
            .style(move |_, _| Palette::tint(p.accent));
        let name = text(&args.name)
            .size(design::INPUT_TEXT_SIZE)
            .font(INTER_MEDIUM)
            .color(p.text)
            .wrapping(iced::widget::text::Wrapping::None);
        let use_hint = text(format!("Ctrl+↵ {action}"))
            .size(design::HINT_SIZE)
            .font(INTER)
            .color(p.text_muted);
        let header = container(
            row![icon, container(name).width(Fill).clip(true), use_hint]
                .spacing(design::INPUT_GAP)
                .align_y(alignment::Vertical::Center),
        )
        .padding(
            Padding::ZERO
                .left(design::INPUT_PADDING_X)
                .right(design::INPUT_PADDING_X),
        )
        .height(design::INPUT_HEIGHT)
        .center_y(design::INPUT_HEIGHT);
        let separator = || {
            container(space())
                .width(Fill)
                .height(design::SEPARATOR_HEIGHT)
                .style(move |_| p.separator())
        };

        let lines = args.lines();
        let list_height = design::args_list_height(lines.iter().map(|l| l.height()));
        let selected = args.selected();
        let word = self.i18n.t("snippet-args-argument");
        let hint = |label: String| {
            text(format!("↵ {label}"))
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text_secondary)
        };
        let next = if args.on_last() {
            action
        } else {
            self.i18n.t("snippet-args-next")
        };
        let choices = args.choices();
        let rows = lines.iter().map(|line| -> Element<'a, Message> {
            let is_selected = *line == selected;
            match *line {
                Line::Argument(i) => {
                    let missing = args.missing == Some(i);
                    let label = text(args.label(i, &word))
                        .size(design::TITLE_SIZE)
                        .font(INTER_MEDIUM)
                        .color(if missing { p.accent } else { p.text_secondary })
                        .wrapping(iced::widget::text::Wrapping::None);
                    let placeholder = args.questions[i].default.clone().unwrap_or_default();
                    let field = text_input(&placeholder, &args.values[i])
                        .id(field_id(i))
                        .on_input(move |v| Message::Args(ArgsMsg::Input(i, v)))
                        .size(design::TITLE_SIZE)
                        .font(INTER)
                        .padding(0)
                        .style(move |_, _| p.input());
                    let mut cells = row![
                        container(label).width(design::ARGS_LABEL_WIDTH).clip(true),
                        field
                    ]
                    .spacing(design::ROW_GAP)
                    .align_y(alignment::Vertical::Center);
                    if is_selected {
                        cells = cells.push(hint(next.clone()));
                    }
                    // The focused argument stays marked while one of its
                    // choices is selected.
                    let marked =
                        (i == args.focus && args.choice.is_some()) || args.hovered == Some(i);
                    let row = container(cells)
                        .padding(
                            Padding::ZERO
                                .left(design::ROW_PADDING)
                                .right(design::ROW_PADDING),
                        )
                        .width(Fill)
                        .height(design::ROW_HEIGHT_SINGLE)
                        .center_y(Length::Fixed(design::ROW_HEIGHT_SINGLE))
                        .style(move |_| p.row(is_selected, marked));
                    mouse_area(row)
                        .on_enter(Message::Args(ArgsMsg::Hover(Some(i))))
                        .on_exit(Message::Args(ArgsMsg::Hover(None)))
                        .into()
                }
                Line::Choice(n) => {
                    let mut cells = row![
                        text(choices.get(n).copied().unwrap_or_default().to_owned())
                            .size(design::TITLE_SIZE)
                            .font(INTER)
                            .color(p.text)
                            .width(Fill)
                    ]
                    .align_y(alignment::Vertical::Center);
                    if is_selected {
                        cells = cells.push(hint(self.i18n.t("snippet-args-pick")));
                    }
                    let row = container(cells)
                        .padding(
                            Padding::ZERO
                                .left(design::args_choice_indent())
                                .right(design::ROW_PADDING),
                        )
                        .width(Fill)
                        .height(design::ARGS_CHOICE_HEIGHT)
                        .center_y(Length::Fixed(design::ARGS_CHOICE_HEIGHT))
                        .style(move |_| p.row(is_selected, false));
                    mouse_area(row)
                        .on_press(Message::Args(ArgsMsg::Pick(n)))
                        .into()
                }
            }
        });
        let list = scrollable(column(rows).padding(design::LIST_PADDING))
            .id(Id::new(LIST_ID))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(design::SCROLLBAR_WIDTH)
                    .scroller_width(design::SCROLLBAR_WIDTH),
            ))
            .on_scroll(|viewport| Message::Args(ArgsMsg::Scrolled(viewport.absolute_offset().y)))
            .height(list_height)
            .style(move |_, status| p.scrollable(status));
        let mut screen = column![header, separator(), list];

        // A snippet: the live preview of its text under the list. Wrapped
        // like `fit::wrapped_lines` counts it: the window is as tall as the
        // lines drawn; past `ARGS_PREVIEW_LINES` lines, the rest scrolls.
        if args.has_preview() {
            let preview = text(args.preview.clone())
                .size(design::TITLE_SIZE)
                .line_height(iced::widget::text::LineHeight::Absolute(
                    design::ARGS_PREVIEW_LINE_HEIGHT.into(),
                ))
                .font(INTER)
                .color(p.text_secondary)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph);
            let preview = container(preview)
                .padding(
                    Padding::ZERO
                        .top(design::ARGS_PREVIEW_PADDING)
                        .bottom(design::ARGS_PREVIEW_PADDING)
                        .left(design::INPUT_PADDING_X)
                        .right(design::INPUT_PADDING_X),
                )
                .width(Fill);
            let preview = scrollable(preview)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(design::SCROLLBAR_WIDTH)
                        .scroller_width(design::SCROLLBAR_WIDTH),
                ))
                .height(Fill)
                .style(move |_, status| p.scrollable(status));
            screen = screen.push(separator()).push(preview);
        }
        screen.into()
    }
}
