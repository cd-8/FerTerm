//! Bindings from key sequences to commands, and the matching of presses
//! against them.

use std::collections::HashMap;
use std::fmt;

use super::press::{KeyParseError, KeyPress, parse_sequence, sequence_notation};
use crate::command::{Command, Mode};

/// The key bindings of every mode, and the keys typed so far towards a
/// multi-key binding.
///
/// [`Keymap::new`] is empty; [`Keymap::default`] holds the built-in bindings.
#[derive(Clone, Debug)]
pub struct Keymap {
    /// The bindings of each mode, as a tree with one level per press.
    roots: HashMap<Mode, Branch>,
    /// The presses swallowed since the last command, in `mode`. They always
    /// spell a path from that mode's root to a `Node::Prefix`.
    pending: Vec<KeyPress>,
    /// The mode of the latest `feed`.
    mode: Mode,
}

/// What a key sequence leads to. It is either bound or the start of longer
/// bindings, never both: with no timeout to tell `g` from `g g`, a sequence
/// that was both would hide the longer bindings for good.
#[derive(Clone, Debug)]
enum Node {
    Command(Command),
    Prefix(Branch),
}

/// The presses that can come next at one point of a sequence, each with what
/// it leads to.
///
/// A list in binding order rather than a map: a branch holds a few dozen
/// entries at most, and a fixed order makes error messages repeatable.
#[derive(Clone, Debug, Default)]
struct Branch(Vec<(KeyPress, Node)>);

impl Branch {
    fn position(&self, press: KeyPress) -> Option<usize> {
        self.0.iter().position(|(key, _)| *key == press)
    }

    fn get(&self, press: KeyPress) -> Option<&Node> {
        self.position(press).map(|index| &self.0[index].1)
    }

    /// Appends to `sequence` the presses that lead from here to the first
    /// binding below.
    fn extend_to_first_binding(&self, sequence: &mut Vec<KeyPress>) {
        let mut branch = self;
        while let Some((press, node)) = branch.0.first() {
            sequence.push(*press);
            match node {
                Node::Prefix(next) => branch = next,
                Node::Command(_) => break,
            }
        }
    }
}

/// What to do with a key press, as decided by [`Keymap::feed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The press completed a binding: run the command.
    Command(Command),
    /// The press is part of a longer binding. It has been swallowed; wait for
    /// the next press.
    Pending,
    /// The press is not bound. In insert mode it belongs to the shell; in the
    /// other modes it does nothing.
    Unbound,
}

impl Keymap {
    /// A keymap with no bindings.
    pub fn new() -> Self {
        Keymap {
            roots: HashMap::new(),
            pending: Vec::new(),
            mode: Mode::default(),
        }
    }

    /// Binds a key sequence to a command in one mode.
    ///
    /// `keys` is one or more presses in the notation of [`KeyPress`], separated
    /// by spaces: `"G"`, `"g g"`, `"ctrl+w v"`. If the sequence is already
    /// bound in `mode`, the new command replaces the old one.
    ///
    /// # Errors
    ///
    /// On an error the keymap is unchanged.
    ///
    /// - [`BindError::Keys`] if `keys` is not valid notation.
    /// - [`BindError::Conflict`] if `keys` is the start of an existing binding
    ///   in `mode`, or an existing binding is the start of `keys`, as with `g`
    ///   and `g g`. There is no timeout to tell the two apart, so the longer
    ///   one could never be reached. Bindings in other modes never conflict.
    pub fn bind(&mut self, mode: Mode, keys: &str, command: Command) -> Result<(), BindError> {
        let presses = parse_sequence(keys)?;
        let (&last, path) = presses
            .split_last()
            .expect("a parsed key sequence has at least one press");
        let conflict_with = |existing: &[KeyPress]| BindError::Conflict {
            keys: keys.to_owned(),
            existing: sequence_notation(existing),
        };

        // Walking down creates the missing prefixes on the way. That cannot
        // leave debris behind a failure: both failures need a node that
        // already existed, and nothing exists below a prefix created here.
        let mut branch = self.roots.entry(mode).or_default();
        for (depth, &press) in path.iter().enumerate() {
            let index = branch.position(press).unwrap_or_else(|| {
                branch.0.push((press, Node::Prefix(Branch::default())));
                branch.0.len() - 1
            });
            branch = match &mut branch.0[index].1 {
                Node::Prefix(next) => next,
                Node::Command(_) => return Err(conflict_with(&presses[..=depth])),
            };
        }
        match branch.position(last) {
            None => branch.0.push((last, Node::Command(command))),
            Some(index) => match &mut branch.0[index].1 {
                Node::Command(bound) => *bound = command,
                Node::Prefix(longer) => {
                    let mut existing = presses.clone();
                    longer.extend_to_first_binding(&mut existing);
                    return Err(conflict_with(&existing));
                }
            },
        }
        Ok(())
    }

    /// Takes the next key press in `mode` and says what to do with it.
    ///
    /// Presses that start a multi-key binding are swallowed and reported as
    /// [`Outcome::Pending`] until the binding is complete; there is no timeout.
    /// If a press does not continue the sequence in progress, the swallowed
    /// presses are dropped for good (they are not handed back, even in insert
    /// mode) and the press is treated as the first of a new sequence, so it
    /// may itself come back as any of the three outcomes. Calling with a mode
    /// different from the previous call's also drops the swallowed presses.
    pub fn feed(&mut self, mode: Mode, press: KeyPress) -> Outcome {
        if mode != self.mode {
            self.mode = mode;
            self.pending.clear();
        }
        loop {
            match self.node_after_pending(press) {
                Some(Node::Command(command)) => {
                    let command = *command;
                    self.pending.clear();
                    return Outcome::Command(command);
                }
                Some(Node::Prefix(_)) => {
                    self.pending.push(press);
                    return Outcome::Pending;
                }
                None if self.pending.is_empty() => return Outcome::Unbound,
                // The press broke a sequence: forget the sequence and try the
                // press on its own.
                None => self.pending.clear(),
            }
        }
    }

    /// The presses swallowed so far towards a multi-key binding, oldest first,
    /// as of the latest [`Keymap::feed`]. Empty when no sequence is in
    /// progress.
    pub fn pending(&self) -> &[KeyPress] {
        &self.pending
    }

    /// What `press` leads to when it follows the pending presses.
    fn node_after_pending(&self, press: KeyPress) -> Option<&Node> {
        let mut branch = self.roots.get(&self.mode)?;
        for &pending in &self.pending {
            match branch.get(pending)? {
                Node::Prefix(next) => branch = next,
                Node::Command(_) => return None,
            }
        }
        branch.get(press)
    }
}

/// Why [`Keymap::bind`] refused a binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    /// The keys are not valid notation.
    Keys(KeyParseError),
    /// The keys are the start of an existing binding in the same mode, or the
    /// other way round, so one of the two could never be reached.
    Conflict {
        /// The keys that were to be bound, as given.
        keys: String,
        /// The binding in the way, in key notation. When there are several,
        /// the one bound first.
        existing: String,
    },
}

impl From<KeyParseError> for BindError {
    fn from(error: KeyParseError) -> Self {
        BindError::Keys(error)
    }
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BindError::Keys(error) => error.fmt(f),
            BindError::Conflict { keys, existing } => write!(
                f,
                "`{keys}` conflicts with the binding `{existing}`: one is the start of the \
                 other, so the longer one could never be reached"
            ),
        }
    }
}

impl std::error::Error for BindError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            BindError::Keys(error) => Some(error),
            BindError::Conflict { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Direction, Motion};
    use ferterm_core::{Key, Mods};

    const TOP: Command = Command::Move(Motion::Top);
    const DOWN: Command = Command::Move(Motion::Down);
    const NEXT_TAB: Command = Command::NextTab;
    const QUIT: Command = Command::Quit;

    fn press(text: &str) -> KeyPress {
        text.parse().unwrap()
    }

    /// A keymap with the given normal-mode bindings.
    fn normal(bindings: &[(&str, Command)]) -> Keymap {
        let mut keymap = Keymap::new();
        for &(keys, command) in bindings {
            keymap.bind(Mode::Normal, keys, command).unwrap();
        }
        keymap
    }

    fn feed(keymap: &mut Keymap, mode: Mode, key: &str) -> Outcome {
        keymap.feed(mode, press(key))
    }

    fn conflict(keys: &str, existing: &str) -> BindError {
        BindError::Conflict {
            keys: keys.to_owned(),
            existing: existing.to_owned(),
        }
    }

    #[test]
    fn an_empty_keymap_binds_nothing() {
        let mut keymap = Keymap::new();
        for mode in [Mode::Insert, Mode::Normal, Mode::Visual] {
            assert_eq!(feed(&mut keymap, mode, "j"), Outcome::Unbound);
            assert_eq!(feed(&mut keymap, mode, "esc"), Outcome::Unbound);
        }
        assert!(keymap.pending().is_empty());
    }

    /// Almost every key typed in insert mode takes this path, so it must not
    /// allocate. The one buffer `feed` can grow is `pending`.
    #[test]
    fn an_unbound_key_grows_no_buffer() {
        let mut keymap = normal(&[("g g", TOP)]);
        keymap.bind(Mode::Insert, "ctrl+shift+c", QUIT).unwrap();
        for key in ["a", "enter", "ctrl+c", "g"] {
            assert_eq!(feed(&mut keymap, Mode::Insert, key), Outcome::Unbound);
        }
        assert_eq!(keymap.pending.capacity(), 0);
    }

    #[test]
    fn a_single_key_binding_runs_at_once() {
        let mut keymap = normal(&[("j", DOWN), ("ctrl+w", QUIT)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "ctrl+w"),
            Outcome::Command(QUIT)
        );
        assert_eq!(feed(&mut keymap, Mode::Normal, "w"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "k"), Outcome::Unbound);
        assert!(keymap.pending().is_empty());
    }

    #[test]
    fn bindings_belong_to_one_mode() {
        let mut keymap = normal(&[("j", DOWN)]);
        keymap.bind(Mode::Visual, "j", QUIT).unwrap();
        assert_eq!(feed(&mut keymap, Mode::Insert, "j"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Visual, "j"), Outcome::Command(QUIT));
    }

    #[test]
    fn a_key_event_matches_the_binding_written_for_it() {
        let mut keymap = normal(&[("G", TOP), ("ctrl+shift+c", QUIT), ("shift+tab", DOWN)]);
        let ctrl_shift = Mods::CTRL | Mods::SHIFT;
        let events = [
            (KeyPress::new(Key::Char('G'), Mods::SHIFT), TOP),
            (KeyPress::new(Key::Char('C'), ctrl_shift), QUIT),
            (KeyPress::new(Key::Tab, Mods::SHIFT), DOWN),
        ];
        for (event, command) in events {
            assert_eq!(keymap.feed(Mode::Normal, event), Outcome::Command(command));
        }
        let unbound = [
            KeyPress::new(Key::Char('g'), Mods::empty()),
            KeyPress::new(Key::Char('c'), Mods::CTRL),
            KeyPress::new(Key::Tab, Mods::empty()),
        ];
        for event in unbound {
            assert_eq!(keymap.feed(Mode::Normal, event), Outcome::Unbound);
        }
    }

    #[test]
    fn a_multi_key_binding_is_pending_until_complete() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("ctrl+w z z", QUIT)]);

        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
        assert!(keymap.pending().is_empty());

        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "t"),
            Outcome::Command(NEXT_TAB)
        );

        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "z"), Outcome::Pending);
        assert_eq!(keymap.pending(), [press("ctrl+w"), press("z")]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "z"), Outcome::Command(QUIT));
        assert!(keymap.pending().is_empty());
    }

    #[test]
    fn a_key_only_bound_inside_a_sequence_is_unbound_on_its_own() {
        let mut keymap = normal(&[("g t", NEXT_TAB)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "t"), Outcome::Unbound);
    }

    #[test]
    fn an_unbound_key_breaks_a_sequence_and_is_unbound() {
        let mut keymap = normal(&[("g g", TOP), ("x", QUIT)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "q"), Outcome::Unbound);
        assert!(keymap.pending().is_empty());
        // The broken sequence left nothing behind: `g` starts over.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
    }

    #[test]
    fn a_bound_key_breaks_a_sequence_and_runs() {
        let mut keymap = normal(&[("g g", TOP), ("j", DOWN)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert!(keymap.pending().is_empty());
    }

    #[test]
    fn a_prefix_key_breaks_a_sequence_and_starts_a_new_one() {
        let mut keymap = normal(&[("g t", NEXT_TAB), ("ctrl+w q", QUIT), ("ctrl+w g x", TOP)]);

        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(keymap.pending(), [press("ctrl+w")]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "q"), Outcome::Command(QUIT));

        // The breaking key may be the very prefix that was pending.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "t"),
            Outcome::Command(NEXT_TAB)
        );

        // Breaking two levels down still starts from the top: `t` is not
        // looked up under `ctrl+w`.
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "t"), Outcome::Unbound);
        assert!(keymap.pending().is_empty());
    }

    #[test]
    fn a_mode_change_discards_pending_keys() {
        let mut keymap = normal(&[("g g", TOP)]);
        keymap.bind(Mode::Visual, "g g", QUIT).unwrap();
        keymap.bind(Mode::Visual, "x", DOWN).unwrap();

        // Into a mode where the key is a prefix too: it starts over there.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Visual, "g"), Outcome::Pending);
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(feed(&mut keymap, Mode::Visual, "g"), Outcome::Command(QUIT));

        // Into a mode where the next key is bound or unbound on its own.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Visual, "x"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Insert, "g"), Outcome::Unbound);
        assert!(keymap.pending().is_empty());

        // And back: the first `g` in normal mode is long forgotten.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Insert, "a"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
    }

    #[test]
    fn binding_the_same_keys_again_replaces_the_command() {
        let mut keymap = normal(&[("j", DOWN), ("g g", TOP)]);
        assert_eq!(keymap.bind(Mode::Normal, "j", QUIT), Ok(()));
        assert_eq!(keymap.bind(Mode::Normal, "g g", NEXT_TAB), Ok(()));
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(QUIT));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "g"),
            Outcome::Command(NEXT_TAB)
        );
    }

    #[test]
    fn the_same_binding_in_other_notation_replaces_too() {
        let mut keymap = normal(&[("G", TOP)]);
        assert_eq!(keymap.bind(Mode::Normal, "shift+g", QUIT), Ok(()));
        assert_eq!(feed(&mut keymap, Mode::Normal, "G"), Outcome::Command(QUIT));
    }

    #[test]
    fn a_prefix_of_an_existing_binding_cannot_be_bound() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("ctrl+w a b", DOWN)]);
        assert_eq!(
            keymap.bind(Mode::Normal, "g", QUIT),
            Err(conflict("g", "g g"))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "ctrl+w", QUIT),
            Err(conflict("ctrl+w", "ctrl+w a b"))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "ctrl+w a", QUIT),
            Err(conflict("ctrl+w a", "ctrl+w a b"))
        );

        // The existing bindings still work.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Command(DOWN));
    }

    #[test]
    fn an_extension_of_an_existing_binding_cannot_be_bound() {
        let mut keymap = normal(&[("g", TOP), ("ctrl+w a", DOWN)]);
        assert_eq!(
            keymap.bind(Mode::Normal, "g g", QUIT),
            Err(conflict("g g", "g"))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "g x y z", QUIT),
            Err(conflict("g x y z", "g"))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "ctrl+w a b c", QUIT),
            Err(conflict("ctrl+w a b c", "ctrl+w a"))
        );

        // The existing bindings still run at once.
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Command(DOWN));
    }

    #[test]
    fn bindings_in_other_modes_do_not_conflict() {
        let mut keymap = normal(&[("g g", TOP)]);
        assert_eq!(keymap.bind(Mode::Visual, "g", QUIT), Ok(()));
        assert_eq!(keymap.bind(Mode::Insert, "g g g", DOWN), Ok(()));
        assert_eq!(feed(&mut keymap, Mode::Visual, "g"), Outcome::Command(QUIT));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
    }

    #[test]
    fn keys_that_do_not_parse_cannot_be_bound() {
        let mut keymap = Keymap::new();
        assert_eq!(
            keymap.bind(Mode::Normal, "", QUIT),
            Err(BindError::Keys(KeyParseError::Empty))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "x shift+1", QUIT),
            Err(BindError::Keys(KeyParseError::ShiftedCharacter('1')))
        );
        assert_eq!(
            keymap.bind(Mode::Normal, "x nope", QUIT),
            Err(BindError::Keys(KeyParseError::UnknownKey(
                "nope".to_owned()
            )))
        );
        // Nothing was bound on the way to the error.
        assert_eq!(feed(&mut keymap, Mode::Normal, "x"), Outcome::Unbound);
    }

    #[test]
    fn a_refused_binding_leaves_no_trace() {
        let mut keymap = normal(&[("a", DOWN), ("b c", TOP)]);
        assert!(keymap.bind(Mode::Normal, "a x y", QUIT).is_err());
        assert!(keymap.bind(Mode::Normal, "b", QUIT).is_err());
        assert!(keymap.bind(Mode::Normal, "b c d e", QUIT).is_err());

        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Normal, "x"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "c"), Outcome::Command(TOP));
        assert_eq!(feed(&mut keymap, Mode::Normal, "d"), Outcome::Unbound);
    }

    #[test]
    fn binding_keeps_a_sequence_in_progress() {
        let mut keymap = normal(&[("g g", TOP)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        keymap.bind(Mode::Normal, "g t", NEXT_TAB).unwrap();
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "t"),
            Outcome::Command(NEXT_TAB)
        );
    }

    #[test]
    fn errors_explain_themselves() {
        let message = conflict("g", "g g").to_string();
        assert!(message.contains("`g`"), "{message}");
        assert!(message.contains("`g g`"), "{message}");

        let unparsed = BindError::from(KeyParseError::UnknownKey("nope".to_owned()));
        assert!(unparsed.to_string().contains("nope"), "{unparsed}");
    }

    #[test]
    fn typed_arguments_come_back_intact() {
        let left = Command::FocusPane(Direction::Left);
        let mut keymap = normal(&[("ctrl+w h", left)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "h"), Outcome::Command(left));
    }
}
