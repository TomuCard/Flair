//! Files embedded in the binary: fonts and monochrome SVG icons.

use std::sync::LazyLock;

use flair_core::result::BuiltinIcon;
use flair_core::snippets::SnippetIcon;
use iced::widget::svg;

pub const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
pub const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");
/// The functions of Flair in the macro editor.
pub const JETBRAINS_MONO_SEMIBOLD: &[u8] =
    include_bytes!("../../../assets/fonts/JetBrainsMono-SemiBold.ttf");

pub fn fonts() -> [&'static [u8]; 5] {
    [
        INTER_REGULAR,
        INTER_MEDIUM,
        INTER_SEMIBOLD,
        JETBRAINS_MONO,
        JETBRAINS_MONO_SEMIBOLD,
    ]
}

/// Fixed color of the application icon (executable, Start menu, `.desktop`).
pub const APP_ICON_COLOR: &str = "#AD50D4";

/// Logo sources (single color, `currentColor`), for rendering outside Iced (tray).
pub const LOGO_SVG: &str = include_str!("../../../assets/icons/flair.svg");
/// Simplified logo for 16 px.
pub const LOGO_TINY_SVG: &str = include_str!("../../../assets/icons/flair-tiny.svg");

macro_rules! svg_handle {
    ($name:ident, $path:literal) => {
        static $name: LazyLock<svg::Handle> =
            LazyLock::new(|| svg::Handle::from_memory(include_bytes!($path).as_slice()));
    };
}

svg_handle!(LOGO, "../../../assets/icons/flair.svg");
svg_handle!(APP, "../../../assets/ui-icons/app-window.svg");
svg_handle!(FILE, "../../../assets/ui-icons/file.svg");
svg_handle!(FOLDER, "../../../assets/ui-icons/folder.svg");
svg_handle!(EQUAL, "../../../assets/ui-icons/equal.svg");
svg_handle!(GLOBE, "../../../assets/ui-icons/globe.svg");
svg_handle!(TERMINAL, "../../../assets/ui-icons/terminal.svg");
svg_handle!(SETTINGS, "../../../assets/ui-icons/settings.svg");
svg_handle!(LOCK, "../../../assets/ui-icons/lock.svg");
svg_handle!(MOON, "../../../assets/ui-icons/moon.svg");
svg_handle!(POWER, "../../../assets/ui-icons/power.svg");
svg_handle!(RESTART, "../../../assets/ui-icons/rotate-ccw.svg");
svg_handle!(LOG_OUT, "../../../assets/ui-icons/log-out.svg");
svg_handle!(TRASH, "../../../assets/ui-icons/trash-2.svg");
svg_handle!(KEYBOARD, "../../../assets/ui-icons/keyboard.svg");
svg_handle!(KEY, "../../../assets/ui-icons/key-round.svg");

// Icons a snippet or a macro can have (`SnippetIcon`).
svg_handle!(SNIPPET_FILE_TEXT, "../../../assets/ui-icons/file-text.svg");
svg_handle!(SNIPPET_MAIL, "../../../assets/ui-icons/mail.svg");
svg_handle!(SNIPPET_AT_SIGN, "../../../assets/ui-icons/at-sign.svg");
svg_handle!(SNIPPET_PHONE, "../../../assets/ui-icons/phone.svg");
svg_handle!(SNIPPET_MAP_PIN, "../../../assets/ui-icons/map-pin.svg");
svg_handle!(SNIPPET_USER, "../../../assets/ui-icons/user.svg");
svg_handle!(
    SNIPPET_BUILDING_2,
    "../../../assets/ui-icons/building-2.svg"
);
svg_handle!(SNIPPET_CALENDAR, "../../../assets/ui-icons/calendar.svg");
svg_handle!(SNIPPET_CLOCK, "../../../assets/ui-icons/clock.svg");
svg_handle!(SNIPPET_CODE, "../../../assets/ui-icons/code.svg");
svg_handle!(SNIPPET_LINK, "../../../assets/ui-icons/link.svg");
svg_handle!(
    SNIPPET_MESSAGE_SQUARE,
    "../../../assets/ui-icons/message-square.svg"
);
svg_handle!(SNIPPET_PEN_LINE, "../../../assets/ui-icons/pen-line.svg");
svg_handle!(SNIPPET_HASH, "../../../assets/ui-icons/hash.svg");
svg_handle!(SNIPPET_BRIEFCASE, "../../../assets/ui-icons/briefcase.svg");
svg_handle!(SNIPPET_HOUSE, "../../../assets/ui-icons/house.svg");
svg_handle!(SNIPPET_HEART, "../../../assets/ui-icons/heart.svg");
svg_handle!(SNIPPET_STAR, "../../../assets/ui-icons/star.svg");
svg_handle!(SNIPPET_SMILE, "../../../assets/ui-icons/smile.svg");
svg_handle!(SNIPPET_CLIPBOARD, "../../../assets/ui-icons/clipboard.svg");
svg_handle!(SNIPPET_BRACES, "../../../assets/ui-icons/braces.svg");
svg_handle!(SNIPPET_SPARKLES, "../../../assets/ui-icons/sparkles.svg");
svg_handle!(
    SNIPPET_LIST_CHECKS,
    "../../../assets/ui-icons/list-checks.svg"
);
svg_handle!(SNIPPET_QUOTE, "../../../assets/ui-icons/quote.svg");
svg_handle!(SNIPPET_LANGUAGES, "../../../assets/ui-icons/languages.svg");
svg_handle!(SNIPPET_RECEIPT, "../../../assets/ui-icons/receipt.svg");
svg_handle!(SNIPPET_BUG, "../../../assets/ui-icons/bug.svg");
svg_handle!(SNIPPET_BOOK_OPEN, "../../../assets/ui-icons/book-open.svg");
svg_handle!(SNIPPET_ZAP, "../../../assets/ui-icons/zap.svg");
svg_handle!(SNIPPET_PLAY, "../../../assets/ui-icons/play.svg");
svg_handle!(SNIPPET_ROCKET, "../../../assets/ui-icons/rocket.svg");

// Snippet editor.
svg_handle!(ARROW_LEFT, "../../../assets/ui-icons/arrow-left.svg");
svg_handle!(BOLD, "../../../assets/ui-icons/bold.svg");
svg_handle!(ITALIC, "../../../assets/ui-icons/italic.svg");
svg_handle!(UNDERLINE, "../../../assets/ui-icons/underline.svg");
svg_handle!(STRIKETHROUGH, "../../../assets/ui-icons/strikethrough.svg");
svg_handle!(
    REMOVE_FORMATTING,
    "../../../assets/ui-icons/remove-formatting.svg"
);
svg_handle!(CHEVRON_DOWN, "../../../assets/ui-icons/chevron-down.svg");

// Password vault.
svg_handle!(EYE, "../../../assets/ui-icons/eye.svg");
svg_handle!(EYE_OFF, "../../../assets/ui-icons/eye-off.svg");
svg_handle!(COPY, "../../../assets/ui-icons/copy.svg");
svg_handle!(REFRESH, "../../../assets/ui-icons/refresh-cw.svg");
svg_handle!(SHIELD_CHECK, "../../../assets/ui-icons/shield-check.svg");
svg_handle!(SHIELD_ALERT, "../../../assets/ui-icons/shield-alert.svg");

/// Icons of the editors (Lucide).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorIcon {
    Back,
    Bold,
    Italic,
    Underline,
    Strike,
    Link,
    ClearFormatting,
    ChevronDown,
    Eye,
    EyeOff,
    Copy,
    Refresh,
    ShieldCheck,
    ShieldAlert,
}

pub fn editor(icon: EditorIcon) -> svg::Handle {
    let handle = match icon {
        EditorIcon::Back => &ARROW_LEFT,
        EditorIcon::Bold => &BOLD,
        EditorIcon::Italic => &ITALIC,
        EditorIcon::Underline => &UNDERLINE,
        EditorIcon::Strike => &STRIKETHROUGH,
        EditorIcon::Link => &SNIPPET_LINK,
        EditorIcon::ClearFormatting => &REMOVE_FORMATTING,
        EditorIcon::ChevronDown => &CHEVRON_DOWN,
        EditorIcon::Eye => &EYE,
        EditorIcon::EyeOff => &EYE_OFF,
        EditorIcon::Copy => &COPY,
        EditorIcon::Refresh => &REFRESH,
        EditorIcon::ShieldCheck => &SHIELD_CHECK,
        EditorIcon::ShieldAlert => &SHIELD_ALERT,
    };
    (*handle).clone()
}

/// The Flair logo (≥ 20 px version), shown in the search field.
pub fn logo() -> svg::Handle {
    LOGO.clone()
}

/// Monochrome UI icon (Lucide).
pub fn builtin(icon: BuiltinIcon) -> svg::Handle {
    let handle = match icon {
        BuiltinIcon::App => &APP,
        BuiltinIcon::File => &FILE,
        BuiltinIcon::Folder => &FOLDER,
        BuiltinIcon::Calculator => &EQUAL,
        BuiltinIcon::Web => &GLOBE,
        BuiltinIcon::Command => &TERMINAL,
        BuiltinIcon::Settings => &SETTINGS,
        BuiltinIcon::Lock => &LOCK,
        BuiltinIcon::Sleep => &MOON,
        BuiltinIcon::Power => &POWER,
        BuiltinIcon::Restart => &RESTART,
        BuiltinIcon::LogOut => &LOG_OUT,
        BuiltinIcon::Trash => &TRASH,
        BuiltinIcon::Keyboard => &KEYBOARD,
        BuiltinIcon::Key => &KEY,
        BuiltinIcon::Snippet(icon) => snippet_icon(icon),
    };
    (*handle).clone()
}

fn snippet_icon(icon: SnippetIcon) -> &'static LazyLock<svg::Handle> {
    match icon {
        SnippetIcon::FileText => &SNIPPET_FILE_TEXT,
        SnippetIcon::Mail => &SNIPPET_MAIL,
        SnippetIcon::AtSign => &SNIPPET_AT_SIGN,
        SnippetIcon::Phone => &SNIPPET_PHONE,
        SnippetIcon::MapPin => &SNIPPET_MAP_PIN,
        SnippetIcon::User => &SNIPPET_USER,
        SnippetIcon::Building => &SNIPPET_BUILDING_2,
        SnippetIcon::Calendar => &SNIPPET_CALENDAR,
        SnippetIcon::Clock => &SNIPPET_CLOCK,
        SnippetIcon::Code => &SNIPPET_CODE,
        SnippetIcon::Terminal => &TERMINAL,
        SnippetIcon::Link => &SNIPPET_LINK,
        SnippetIcon::Globe => &GLOBE,
        SnippetIcon::Message => &SNIPPET_MESSAGE_SQUARE,
        SnippetIcon::Pen => &SNIPPET_PEN_LINE,
        SnippetIcon::Hash => &SNIPPET_HASH,
        SnippetIcon::Briefcase => &SNIPPET_BRIEFCASE,
        SnippetIcon::House => &SNIPPET_HOUSE,
        SnippetIcon::Heart => &SNIPPET_HEART,
        SnippetIcon::Star => &SNIPPET_STAR,
        SnippetIcon::Smile => &SNIPPET_SMILE,
        SnippetIcon::Clipboard => &SNIPPET_CLIPBOARD,
        SnippetIcon::Braces => &SNIPPET_BRACES,
        SnippetIcon::Sparkles => &SNIPPET_SPARKLES,
        SnippetIcon::ListChecks => &SNIPPET_LIST_CHECKS,
        SnippetIcon::Quote => &SNIPPET_QUOTE,
        SnippetIcon::Languages => &SNIPPET_LANGUAGES,
        SnippetIcon::Receipt => &SNIPPET_RECEIPT,
        SnippetIcon::Bug => &SNIPPET_BUG,
        SnippetIcon::BookOpen => &SNIPPET_BOOK_OPEN,
        SnippetIcon::Zap => &SNIPPET_ZAP,
        SnippetIcon::Play => &SNIPPET_PLAY,
        SnippetIcon::Rocket => &SNIPPET_ROCKET,
    }
}
