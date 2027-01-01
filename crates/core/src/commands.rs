//! What the menu bar asks the program in front to do. Every program knows these by their keys, but not all by the same ones.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    Open,
    Save,
    Print,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    ZoomIn,
    ZoomOut,
    ActualSize,
    FullScreen,
}
impl Command {
    pub const ALL: [Command; 15] = [
        Command::New,
        Command::Open,
        Command::Save,
        Command::Print,
        Command::Undo,
        Command::Redo,
        Command::Cut,
        Command::Copy,
        Command::Paste,
        Command::SelectAll,
        Command::Find,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::ActualSize,
        Command::FullScreen,
    ];
}

/// How a program takes its commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// Made of web pages, or an editor. There may be a terminal in it.
    Web,
    /// Here Ctrl+C ends what is running, and other keys go to it too.
    Terminal,
}
impl Kind {
    /// By the class of its window.
    pub fn of(class: &str) -> Kind {
        match class {
            "CASCADIA_HOSTING_WINDOW_CLASS"
            | "ConsoleWindowClass"
            | "PseudoConsoleWindow"
            | "mintty"
            | "VirtualConsoleClass"
            | "PuTTY"
            | "Alacritty"
            | "org.wezfurlong.wezterm"
            | "KiTTY"
            | "VTWin32" => Kind::Terminal,
            // The editors of JetBrains, and Zed.
            "MozillaWindowClass" | "SunAwtFrame" | "SunAwtDialog" | "Zed::Window" => Kind::Web,
            c if c.starts_with("Chrome_WidgetWin_") => Kind::Web,
            _ => Kind::Plain,
        }
    }
}

/// Keys that are pressed together: the number Windows has for the last of them, and what is held meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub key: u16,
}
const INSERT: u16 = 0x2D;
const F11: u16 = 0x7A;
const PLUS: u16 = 0xBB;
const MINUS: u16 = 0xBD;

/// The keys for it in such a program, if it has any that do no harm.
pub fn chord(c: Command, k: Kind) -> Option<Chord> {
    let ctrl = |key: u8| Chord { ctrl: true, shift: false, key: key as u16 };
    Some(match (c, k) {
        // The older keys for these two mean nothing else anywhere, not even in a terminal.
        (Command::Copy, Kind::Web | Kind::Terminal) => Chord { ctrl: true, shift: false, key: INSERT },
        (Command::Paste, Kind::Web | Kind::Terminal) => Chord { ctrl: false, shift: true, key: INSERT },
        (Command::FullScreen, _) => Chord { ctrl: false, shift: false, key: F11 },
        (_, Kind::Terminal) => return None,
        (Command::New, _) => ctrl(b'N'),
        (Command::Open, _) => ctrl(b'O'),
        (Command::Save, _) => ctrl(b'S'),
        (Command::Print, _) => ctrl(b'P'),
        (Command::Undo, _) => ctrl(b'Z'),
        (Command::Redo, _) => ctrl(b'Y'),
        (Command::Cut, _) => ctrl(b'X'),
        (Command::Copy, _) => ctrl(b'C'),
        (Command::Paste, _) => ctrl(b'V'),
        (Command::SelectAll, _) => ctrl(b'A'),
        (Command::Find, _) => ctrl(b'F'),
        (Command::ActualSize, _) => ctrl(b'0'),
        (Command::ZoomIn, _) => Chord { ctrl: true, shift: false, key: PLUS },
        (Command::ZoomOut, _) => Chord { ctrl: true, shift: false, key: MINUS },
    })
}

impl Chord {
    /// As it is written in a menu.
    pub fn name(self) -> String {
        let key = match self.key {
            INSERT => "Ins".to_string(),
            F11 => "F11".into(),
            PLUS => "+".into(),
            MINUS => "−".into(),
            k => char::from(k as u8).to_string(),
        };
        format!("{}{}{key}", if self.ctrl { "Ctrl+" } else { "" }, if self.shift { "Shift+" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_terminal_never_gets_keys_that_end_something() {
        let t = Kind::of("CASCADIA_HOSTING_WINDOW_CLASS");
        assert_eq!(t, Kind::Terminal);
        for c in Command::ALL {
            let k = chord(c, t);
            assert!(k.is_none_or(|k| k.key == INSERT || k.key == F11), "{c:?}");
        }
        // Editors have terminals inside.
        for editor in ["Chrome_WidgetWin_1", "SunAwtFrame", "Zed::Window"] {
            assert!(chord(Command::Copy, Kind::of(editor)).is_some_and(|k| k.key == INSERT));
        }
    }
    #[test]
    fn no_two_commands_share_their_keys() {
        for k in [Kind::Plain, Kind::Web, Kind::Terminal] {
            let all: Vec<_> = Command::ALL.iter().filter_map(|c| chord(*c, k)).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(!all[i + 1..].contains(a), "{a:?}");
            }
        }
    }
    #[test]
    fn names_are_what_programs_write() {
        let n = |c, k| chord(c, k).unwrap().name();
        assert_eq!([n(Command::Save, Kind::Plain), n(Command::Paste, Kind::Web), n(Command::FullScreen, Kind::Plain), n(Command::ZoomIn, Kind::Plain)], ["Ctrl+S", "Shift+Ins", "F11", "Ctrl++"]);
    }
}
