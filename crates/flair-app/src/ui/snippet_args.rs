//! Using a snippet: its placeholders evaluated off the interface thread,
//! then pasted or copied (`snippet_paste`). A snippet with
//! `{argument}` first opens the arguments screen (`PROMPT_SNIPPET.md`
//! section 6.4): the field row shows the snippet and up to three small
//! fields, the list below the live preview of the text, or the choices of
//! an argument with `options`.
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

/// Ids of the argument fields.
pub const FIELD_IDS: [&str; 3] = ["snippet-arg-0", "snippet-arg-1", "snippet-arg-2"];

#[derive(Debug, Clone)]
pub enum ArgsMsg {
    Input(usize, String),
    /// A choice of the list, clicked.
    Pick(usize),
    /// A preview computed for a generation of the values.
    Preview(u64, String),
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
    /// The field with the focus.
    focus: usize,
    /// Selected choice in the list of the focused argument.
    choice: usize,
    /// A required argument left empty at `Enter`.
    missing: Option<usize>,
    preview: String,
    generation: u64,
    /// A macro asks them: the keys of its arguments, in the order of the
    /// fields; the preview is the start of its script.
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
        Id::new(FIELD_IDS[self.focus.min(FIELD_IDS.len() - 1)])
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
            choice: 0,
            missing: None,
            preview: String::new(),
            generation: 0,
            for_macro: None,
        }));
        Task::batch([
            operation::focus(Id::new(FIELD_IDS[0])),
            self.refresh_preview(),
            self.resize(),
        ])
    }

    /// The arguments of a macro, asked before it is played: the field row
    /// shows the macro, the list below the start of its script.
    pub(super) fn ask_macro_arguments(
        &mut self,
        id: &str,
        name: &str,
        icon: SnippetIcon,
        script: &str,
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
        let preview: Vec<&str> = script
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(design::ARGS_PREVIEW_LINES)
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
            choice: 0,
            missing: None,
            preview: preview.join("\n"),
            generation: 0,
            for_macro: Some(keys),
        }));
        Task::batch([operation::focus(Id::new(FIELD_IDS[0])), self.resize()])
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
                    args.choice = 0;
                    if args.missing == Some(i) {
                        args.missing = None;
                    }
                    return Task::batch([self.refresh_preview(), self.resize()]);
                }
                Task::none()
            }
            ArgsMsg::Pick(n) => {
                args.choice = n;
                self.pick_choice();
                Task::batch([self.refresh_preview(), self.resize()])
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
        let Some(choice) = args.choices().get(args.choice).map(|c| (*c).to_owned()) else {
            return false;
        };
        args.values[args.focus] = choice;
        if args.missing == Some(args.focus) {
            args.missing = None;
        }
        true
    }

    fn focus_argument(&mut self, index: usize) -> Task<Message> {
        if let Some(args) = self.args.as_deref_mut() {
            args.focus = index;
            args.choice = 0;
        }
        Task::batch([operation::focus(Id::new(FIELD_IDS[index])), self.resize()])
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
            Key::Named(Named::ArrowDown) if choices > 0 => {
                args.choice = (args.choice + 1).min(choices - 1);
                Task::none()
            }
            Key::Named(Named::ArrowUp) if choices > 0 => {
                args.choice = args.choice.saturating_sub(1);
                Task::none()
            }
            Key::Named(Named::Enter) => {
                if choices > 0 {
                    self.pick_choice();
                }
                self.submit_args()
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

    /// Height of the arguments screen: the choices of the focused argument,
    /// or the preview, as tall as its lines (no empty space under it).
    pub(super) fn args_height(&self) -> f32 {
        let Some(a) = self.args.as_deref() else {
            return design::window_height([]);
        };
        let choices = a.choices().len();
        if choices > 0 {
            design::window_height(std::iter::repeat_n(
                design::ROW_HEIGHT_SINGLE,
                choices.min(design::MAX_VISIBLE_ROWS),
            ))
        } else {
            design::args_preview_window_height(super::fit::wrapped_lines(
                &a.preview,
                INTER,
                design::TITLE_SIZE,
                design::ARGS_PREVIEW_LINE_HEIGHT,
                design::args_preview_width(),
            ))
        }
    }

    pub(super) fn args_view<'a>(&'a self, args: &'a Args, p: Palette) -> Element<'a, Message> {
        let icon = svg(assets::builtin(BuiltinIcon::Snippet(args.icon)))
            .width(design::LOGO_SIZE)
            .height(design::LOGO_SIZE)
            .style(move |_, _| Palette::tint(p.accent));
        let name = text(&args.name)
            .size(design::TITLE_SIZE)
            .font(INTER_MEDIUM)
            .color(p.text)
            .wrapping(iced::widget::text::Wrapping::None);
        let mut line = row![icon, container(name).width(Fill).clip(true)]
            .spacing(design::INPUT_GAP)
            .align_y(alignment::Vertical::Center);
        let word = self.i18n.t("snippet-args-argument");
        // A field as tall as those of the editor.
        let pad_y = ((design::EDITOR_FIELD_HEIGHT - design::TITLE_SIZE * 1.3) / 2.0).max(0.0);
        for (i, q) in args.questions.iter().enumerate() {
            let hint = q.default.clone().unwrap_or_else(|| args.label(i, &word));
            let missing = args.missing == Some(i);
            let field = text_input(&hint, &args.values[i])
                .id(Id::new(FIELD_IDS[i]))
                .on_input(move |v| Message::Args(ArgsMsg::Input(i, v)))
                .size(design::TITLE_SIZE)
                .font(INTER)
                .padding(
                    Padding::ZERO
                        .top(pad_y)
                        .bottom(pad_y)
                        .left(design::EDITOR_FIELD_PADDING)
                        .right(design::EDITOR_FIELD_PADDING),
                )
                .width(design::ARGS_FIELD_WIDTH)
                .style(move |_, status| {
                    let mut style = p.field_input(status);
                    if missing {
                        style.border.color = p.accent;
                        style.placeholder = p.accent;
                    }
                    style
                });
            line = line.push(
                container(field)
                    .height(design::EDITOR_FIELD_HEIGHT)
                    .center_y(design::EDITOR_FIELD_HEIGHT),
            );
        }
        let header = container(line)
            .padding(
                Padding::ZERO
                    .left(design::INPUT_PADDING_X)
                    .right(design::INPUT_PADDING_X),
            )
            .height(design::INPUT_HEIGHT)
            .center_y(design::INPUT_HEIGHT);
        let separator = container(space())
            .width(Fill)
            .height(design::SEPARATOR_HEIGHT)
            .style(move |_| p.separator());

        let choices = args.choices();
        let below: Element<'a, Message> = if choices.is_empty() {
            // Wrapped like `fit::wrapped_lines` counts it: the window is as
            // tall as the lines drawn.
            let preview = text(args.preview.clone())
                .size(design::TITLE_SIZE)
                .line_height(iced::widget::text::LineHeight::Absolute(
                    design::ARGS_PREVIEW_LINE_HEIGHT.into(),
                ))
                .font(INTER)
                .color(p.text_secondary)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph);
            // Past `ARGS_PREVIEW_LINES` lines, the rest scrolls.
            let preview = container(preview)
                .padding(
                    Padding::ZERO
                        .top(design::ARGS_PREVIEW_PADDING)
                        .bottom(design::ARGS_PREVIEW_PADDING)
                        .left(design::INPUT_PADDING_X)
                        .right(design::INPUT_PADDING_X),
                )
                .width(Fill);
            scrollable(preview)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(design::SCROLLBAR_WIDTH)
                        .scroller_width(design::SCROLLBAR_WIDTH),
                ))
                .height(Fill)
                .style(move |_, status| p.scrollable(status))
                .into()
        } else {
            let rows = choices.into_iter().enumerate().map(|(n, c)| {
                let selected = n == args.choice;
                let label = text(c.to_owned())
                    .size(design::TITLE_SIZE)
                    .font(INTER)
                    .color(p.text);
                let row = container(label)
                    .padding(
                        Padding::ZERO
                            .left(design::ROW_PADDING)
                            .right(design::ROW_PADDING),
                    )
                    .width(Fill)
                    .height(design::ROW_HEIGHT_SINGLE)
                    .center_y(Length::Fixed(design::ROW_HEIGHT_SINGLE))
                    .style(move |_| p.row(selected, false));
                mouse_area(row)
                    .on_press(Message::Args(ArgsMsg::Pick(n)))
                    .into()
            });
            scrollable(column(rows).padding(design::LIST_PADDING))
                .height(Fill)
                .style(move |_, status| p.scrollable(status))
                .into()
        };
        column![header, separator, below].into()
    }
}
