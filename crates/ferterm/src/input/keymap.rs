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

    /// Removes the binding that `presses` lead to from here and returns its
    /// command, or does nothing if they do not lead to one. A prefix that
    /// was left with no binding below it is removed as well; this branch
    /// itself may end up empty.
    fn remove(&mut self, presses: &[KeyPress]) -> Option<Command> {
        let (&first, rest) = presses.split_first()?;
        let index = self.position(first)?;
        let command = match (&mut self.0[index].1, rest) {
            (Node::Command(command), []) => *command,
            (Node::Prefix(next), [_, ..]) => {
                let command = next.remove(rest)?;
                if !next.0.is_empty() {
                    return Some(command);
                }
                command
            }
            // A prefix where the presses end, or a binding before they do.
            _ => return None,
        };
        // Not `swap_remove`: the entries that stay keep their binding order.
        self.0.remove(index);
        Some(command)
    }

    /// Adds to `bindings` every binding from here down, each with the keys
    /// that lead to it: those in `path`, which lead here, and the ones
    /// below. `path` is left as it was.
    fn list(&self, path: &mut Vec<KeyPress>, bindings: &mut Vec<(String, Command)>) {
        for (press, node) in &self.0 {
            path.push(*press);
            match node {
                Node::Command(command) => bindings.push((sequence_notation(path), *command)),
                Node::Prefix(next) => next.list(path, bindings),
            }
            path.pop();
        }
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
    /// by spaces: `"G"`, `"g g"`, `"ctrl+x c"`. If the sequence is already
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

    /// Removes the binding of a key sequence in one mode and returns the
    /// command it had, or `None`, having changed nothing, if the sequence is
    /// not bound there.
    ///
    /// `keys` is written as for [`Keymap::bind`]. Only a binding of exactly
    /// these keys is removed: the start of longer bindings is not itself
    /// bound, so unbinding `g` leaves `g g` alone, and so does unbinding
    /// `g g g`.
    ///
    /// When the last binding behind a prefix goes, the prefix goes with it:
    /// once `g g` and `g t` are both unbound, `g` is an unbound key like any
    /// other and can be bound itself. If that prefix was being typed, the
    /// presses swallowed so far are dropped, as they are when a press breaks
    /// a sequence.
    ///
    /// # Errors
    ///
    /// A [`KeyParseError`] if `keys` is not valid notation. The keymap is
    /// unchanged.
    pub fn unbind(&mut self, mode: Mode, keys: &str) -> Result<Option<Command>, KeyParseError> {
        let presses = parse_sequence(keys)?;
        let removed = self
            .roots
            .get_mut(&mode)
            .and_then(|root| root.remove(&presses));
        if removed.is_some() && !self.pending_leads_to_a_prefix() {
            self.pending.clear();
        }
        Ok(removed)
    }

    /// Every binding of `mode`: its keys, written the way [`Keymap::bind`]
    /// reads them and a user writes them in the config file, and the
    /// command they run. Binding each of them, in this order, in a keymap
    /// that has none for the mode gives that keymap the same bindings.
    ///
    /// A command bound to several key sequences is listed once for each.
    /// The order is the one the bindings were made in, except that those
    /// which start with the same press stand together, where the first of
    /// them was made. It does not depend on what has been typed.
    pub fn bindings(&self, mode: Mode) -> Vec<(String, Command)> {
        let mut bindings = Vec::new();
        if let Some(root) = self.roots.get(&mode) {
            root.list(&mut Vec::new(), &mut bindings);
        }
        bindings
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
        self.branch_after_pending()?.get(press)
    }

    /// Whether the pending presses still spell a path to a prefix, which is
    /// what `pending` promises. Removing bindings can take that path away.
    fn pending_leads_to_a_prefix(&self) -> bool {
        self.pending.is_empty() || self.branch_after_pending().is_some()
    }

    /// The presses that can follow the pending ones, if the pending ones
    /// lead to a prefix.
    fn branch_after_pending(&self) -> Option<&Branch> {
        let mut branch = self.roots.get(&self.mode)?;
        for &pending in &self.pending {
            match branch.get(pending)? {
                Node::Prefix(next) => branch = next,
                Node::Command(_) => return None,
            }
        }
        Some(branch)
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
        /// the one bound first. Once a binding has been unbound it can be
        /// a later one, behind the keys the unbound one started with; it
        /// is still the same one every time.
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
    fn unbinding_removes_the_binding_and_returns_its_command() {
        let mut keymap = normal(&[("j", DOWN), ("x", QUIT), ("g g", TOP)]);
        assert_eq!(keymap.unbind(Mode::Normal, "j"), Ok(Some(DOWN)));
        assert_eq!(keymap.unbind(Mode::Normal, "g g"), Ok(Some(TOP)));
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "x"), Outcome::Command(QUIT));
        assert!(keymap.pending().is_empty());
    }

    #[test]
    fn unbinding_one_binding_behind_a_prefix_keeps_the_others() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("ctrl+w a b", DOWN)]);
        assert_eq!(keymap.unbind(Mode::Normal, "g g"), Ok(Some(TOP)));

        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "t"),
            Outcome::Command(NEXT_TAB)
        );
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Command(DOWN));
        // `g` is still the start of `g t`, so it still cannot be bound.
        assert_eq!(
            keymap.bind(Mode::Normal, "g", QUIT),
            Err(conflict("g", "g t"))
        );
    }

    #[test]
    fn unbinding_the_last_binding_behind_a_prefix_frees_the_prefix() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("ctrl+w a b", DOWN)]);
        assert_eq!(keymap.unbind(Mode::Normal, "g g"), Ok(Some(TOP)));
        assert_eq!(keymap.unbind(Mode::Normal, "g t"), Ok(Some(NEXT_TAB)));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Unbound);
        assert_eq!(keymap.bind(Mode::Normal, "g", QUIT), Ok(()));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(QUIT));

        // Every level that is left empty goes, however deep the binding was.
        assert_eq!(keymap.unbind(Mode::Normal, "ctrl+w a b"), Ok(Some(DOWN)));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Unbound);
        assert_eq!(keymap.bind(Mode::Normal, "ctrl+w", TOP), Ok(()));
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "ctrl+w"),
            Outcome::Command(TOP)
        );
    }

    #[test]
    fn a_freed_prefix_goes_no_further_up_than_it_is_empty() {
        let mut keymap = normal(&[("ctrl+w a b", DOWN), ("ctrl+w c", QUIT)]);
        assert_eq!(keymap.unbind(Mode::Normal, "ctrl+w a b"), Ok(Some(DOWN)));
        // `ctrl+w a` is free, `ctrl+w` is not.
        assert_eq!(keymap.bind(Mode::Normal, "ctrl+w a", TOP), Ok(()));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Command(TOP));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "c"), Outcome::Command(QUIT));
    }

    #[test]
    fn unbinding_what_is_not_bound_changes_nothing() {
        let mut keymap = normal(&[("j", DOWN), ("g g", TOP), ("ctrl+w a b", QUIT)]);
        // No such key, the start of a binding, and more than a binding.
        for keys in ["x", "g", "ctrl+w", "ctrl+w a", "j j", "g g g", "g x", "x y"] {
            assert_eq!(keymap.unbind(Mode::Normal, keys), Ok(None), "{keys}");
        }
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Command(QUIT));

        // Twice is once: the second time there is nothing left to remove.
        assert_eq!(keymap.unbind(Mode::Normal, "j"), Ok(Some(DOWN)));
        assert_eq!(keymap.unbind(Mode::Normal, "j"), Ok(None));
        assert_eq!(Keymap::new().unbind(Mode::Normal, "j"), Ok(None));
    }

    #[test]
    fn unbinding_in_one_mode_leaves_the_others_alone() {
        let mut keymap = normal(&[("j", DOWN), ("g g", TOP)]);
        keymap.bind(Mode::Visual, "j", QUIT).unwrap();
        keymap.bind(Mode::Visual, "g g", NEXT_TAB).unwrap();

        assert_eq!(keymap.unbind(Mode::Insert, "j"), Ok(None));
        assert_eq!(keymap.unbind(Mode::Visual, "j"), Ok(Some(QUIT)));
        assert_eq!(keymap.unbind(Mode::Visual, "g g"), Ok(Some(NEXT_TAB)));

        assert_eq!(feed(&mut keymap, Mode::Visual, "j"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Visual, "g"), Outcome::Unbound);
        assert_eq!(feed(&mut keymap, Mode::Normal, "j"), Outcome::Command(DOWN));
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
    }

    #[test]
    fn the_same_binding_in_other_notation_is_unbound_too() {
        let mut keymap = normal(&[("G", TOP), ("ctrl+shift+c", QUIT)]);
        assert_eq!(keymap.unbind(Mode::Normal, "shift+g"), Ok(Some(TOP)));
        assert_eq!(keymap.unbind(Mode::Normal, " ctrl+C "), Ok(Some(QUIT)));
        assert_eq!(feed(&mut keymap, Mode::Normal, "G"), Outcome::Unbound);
    }

    #[test]
    fn keys_that_do_not_parse_cannot_be_unbound() {
        let mut keymap = normal(&[("x", QUIT)]);
        assert_eq!(keymap.unbind(Mode::Normal, ""), Err(KeyParseError::Empty));
        assert_eq!(
            keymap.unbind(Mode::Normal, "x shift+1"),
            Err(KeyParseError::ShiftedCharacter('1'))
        );
        assert_eq!(
            keymap.unbind(Mode::Normal, "nope"),
            Err(KeyParseError::UnknownKey("nope".to_owned()))
        );
        assert_eq!(feed(&mut keymap, Mode::Normal, "x"), Outcome::Command(QUIT));
    }

    /// A conflict names the first binding in the way. Taking a binding away
    /// must not shuffle the ones that stay behind the same keys.
    #[test]
    fn unbinding_keeps_the_order_of_the_other_bindings() {
        let mut keymap = normal(&[("g a", TOP), ("g b", DOWN), ("g c", QUIT)]);
        assert_eq!(keymap.unbind(Mode::Normal, "g a"), Ok(Some(TOP)));
        assert_eq!(
            keymap.bind(Mode::Normal, "g", TOP),
            Err(conflict("g", "g b"))
        );
        assert_eq!(keymap.unbind(Mode::Normal, "g b"), Ok(Some(DOWN)));
        assert_eq!(
            keymap.bind(Mode::Normal, "g", TOP),
            Err(conflict("g", "g c"))
        );

        // A prefix keeps its place for as long as a binding is behind it.
        // The binding named here is therefore not the oldest that is left,
        // `g b`, but it is the same one every time.
        let mut keymap = normal(&[("g a x", TOP), ("g b", DOWN), ("g a y", QUIT)]);
        assert_eq!(keymap.unbind(Mode::Normal, "g a x"), Ok(Some(TOP)));
        for _ in 0..2 {
            assert_eq!(
                keymap.bind(Mode::Normal, "g", TOP),
                Err(conflict("g", "g a y"))
            );
        }
    }

    /// What a refused binding names as being in the way can be unbound as it
    /// is named, until nothing is in the way.
    #[test]
    fn unbinding_what_a_conflict_names_makes_room_for_the_binding() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("y", DOWN)]);
        let mut removed = Vec::new();
        while let Err(BindError::Conflict { existing, .. }) = keymap.bind(Mode::Normal, "g", QUIT) {
            assert!(keymap.unbind(Mode::Normal, &existing).unwrap().is_some());
            removed.push(existing);
        }
        assert_eq!(removed, ["g g", "g t"]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(QUIT));

        // And the other way round: a binding that is the start of the new one.
        let Err(BindError::Conflict { existing, .. }) = keymap.bind(Mode::Normal, "y y", TOP)
        else {
            panic!("`y y` was bound behind `y`");
        };
        assert_eq!(keymap.unbind(Mode::Normal, &existing), Ok(Some(DOWN)));
        assert_eq!(keymap.bind(Mode::Normal, "y y", TOP), Ok(()));
    }

    #[test]
    fn unbinding_keeps_a_sequence_in_progress_that_still_leads_somewhere() {
        let mut keymap = normal(&[("g g", TOP), ("g t", NEXT_TAB), ("j", DOWN)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        keymap.unbind(Mode::Normal, "j").unwrap();
        keymap.unbind(Mode::Normal, "g g").unwrap();
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(
            feed(&mut keymap, Mode::Normal, "t"),
            Outcome::Command(NEXT_TAB)
        );
    }

    #[test]
    fn unbinding_drops_a_sequence_in_progress_that_leads_nowhere_now() {
        let mut keymap = normal(&[("ctrl+w a b", TOP), ("b", DOWN)]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Pending);
        keymap.unbind(Mode::Normal, "ctrl+w a b").unwrap();
        assert!(keymap.pending().is_empty());
        // The next press starts over, as after a press that broke a sequence.
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Command(DOWN));

        // A sequence in another mode than the one unbound in is not touched.
        let mut keymap = normal(&[("g g", TOP)]);
        keymap.bind(Mode::Visual, "g g", QUIT).unwrap();
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Pending);
        keymap.unbind(Mode::Visual, "g g").unwrap();
        assert_eq!(keymap.pending(), [press("g")]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "g"), Outcome::Command(TOP));
    }

    // Listing.

    const MODES: [Mode; 3] = [Mode::Insert, Mode::Normal, Mode::Visual];

    /// The bindings of a mode as they are listed, with the keys borrowed.
    fn listed(keymap: &Keymap, mode: Mode) -> Vec<(String, Command)> {
        keymap.bindings(mode)
    }

    fn rows(bindings: &[(&str, Command)]) -> Vec<(String, Command)> {
        let row = |&(keys, command): &(&str, Command)| (keys.to_owned(), command);
        bindings.iter().map(row).collect()
    }

    #[test]
    fn a_keymap_without_bindings_lists_none() {
        let keymap = Keymap::new();
        for mode in MODES {
            assert_eq!(listed(&keymap, mode), []);
        }
        // Nor does a mode that has none in a keymap that has some.
        let keymap = normal(&[("j", DOWN)]);
        assert_eq!(listed(&keymap, Mode::Insert), []);
        assert_eq!(listed(&keymap, Mode::Visual), []);
    }

    #[test]
    fn bindings_are_listed_in_the_order_they_were_made() {
        let bound = [("j", DOWN), ("x", QUIT), ("G", TOP), ("ctrl+w", NEXT_TAB)];
        assert_eq!(listed(&normal(&bound), Mode::Normal), rows(&bound));
    }

    #[test]
    fn bindings_that_start_alike_are_listed_together() {
        let keymap = normal(&[
            ("g g", TOP),
            ("j", DOWN),
            ("g t", NEXT_TAB),
            ("ctrl+w a b", QUIT),
            ("x", QUIT),
            ("ctrl+w a c", DOWN),
            ("ctrl+w q", TOP),
        ]);
        assert_eq!(
            listed(&keymap, Mode::Normal),
            rows(&[
                ("g g", TOP),
                ("g t", NEXT_TAB),
                ("j", DOWN),
                ("ctrl+w a b", QUIT),
                ("ctrl+w a c", DOWN),
                ("ctrl+w q", TOP),
                ("x", QUIT),
            ])
        );
    }

    #[test]
    fn a_command_bound_to_several_keys_is_listed_for_each() {
        let keymap = normal(&[("j", DOWN), ("down", DOWN), ("ctrl+n", DOWN)]);
        let listed = listed(&keymap, Mode::Normal);
        assert_eq!(
            listed,
            rows(&[("j", DOWN), ("down", DOWN), ("ctrl+n", DOWN)])
        );
    }

    #[test]
    fn keys_are_listed_as_the_notation_writes_them() {
        let keymap = normal(&[
            ("shift+g", TOP),
            ("ctrl+C", QUIT),
            ("  g   space ", DOWN),
            ("super+alt+x shift+tab", NEXT_TAB),
            ("ctrl++", TOP),
        ]);
        let keys: Vec<String> = listed(&keymap, Mode::Normal)
            .into_iter()
            .map(|(keys, _)| keys)
            .collect();
        assert_eq!(
            keys,
            [
                "G",
                "ctrl+shift+c",
                "g space",
                "alt+super+x shift+tab",
                "ctrl++"
            ]
        );
    }

    #[test]
    fn each_mode_lists_its_own_bindings() {
        let mut keymap = normal(&[("j", DOWN), ("g g", TOP)]);
        keymap.bind(Mode::Visual, "j", QUIT).unwrap();
        keymap.bind(Mode::Insert, "ctrl+shift+c", NEXT_TAB).unwrap();
        assert_eq!(
            listed(&keymap, Mode::Normal),
            rows(&[("j", DOWN), ("g g", TOP)])
        );
        assert_eq!(listed(&keymap, Mode::Visual), rows(&[("j", QUIT)]));
        assert_eq!(
            listed(&keymap, Mode::Insert),
            rows(&[("ctrl+shift+c", NEXT_TAB)])
        );
    }

    #[test]
    fn the_list_follows_binding_again_and_unbinding() {
        let mut keymap = normal(&[("j", DOWN), ("g g", TOP), ("g t", NEXT_TAB), ("x", QUIT)]);
        // A binding made again keeps its place and has the new command.
        keymap.bind(Mode::Normal, "j", QUIT).unwrap();
        keymap.unbind(Mode::Normal, "g g").unwrap();
        assert_eq!(
            listed(&keymap, Mode::Normal),
            rows(&[("j", QUIT), ("g t", NEXT_TAB), ("x", QUIT)])
        );
        // The last binding behind a prefix takes the prefix with it.
        keymap.unbind(Mode::Normal, "g t").unwrap();
        assert_eq!(
            listed(&keymap, Mode::Normal),
            rows(&[("j", QUIT), ("x", QUIT)])
        );
        keymap.unbind(Mode::Normal, "j").unwrap();
        keymap.unbind(Mode::Normal, "x").unwrap();
        assert_eq!(listed(&keymap, Mode::Normal), []);
    }

    #[test]
    fn a_refused_binding_is_not_listed() {
        let mut keymap = normal(&[("a", DOWN), ("b c", TOP)]);
        let before = listed(&keymap, Mode::Normal);
        assert!(keymap.bind(Mode::Normal, "a x y", QUIT).is_err());
        assert!(keymap.bind(Mode::Normal, "b", QUIT).is_err());
        assert!(keymap.bind(Mode::Normal, "q nope", QUIT).is_err());
        assert_eq!(listed(&keymap, Mode::Normal), before);
    }

    #[test]
    fn the_list_does_not_depend_on_what_has_been_typed() {
        let mut keymap = normal(&[("ctrl+w a b", TOP), ("g g", DOWN), ("j", QUIT)]);
        let before = listed(&keymap, Mode::Normal);
        assert_eq!(feed(&mut keymap, Mode::Normal, "ctrl+w"), Outcome::Pending);
        assert_eq!(feed(&mut keymap, Mode::Normal, "a"), Outcome::Pending);
        assert_eq!(listed(&keymap, Mode::Normal), before);
        // Nor does listing take the typed keys away.
        assert_eq!(keymap.pending(), [press("ctrl+w"), press("a")]);
        assert_eq!(feed(&mut keymap, Mode::Normal, "b"), Outcome::Command(TOP));
    }

    /// Types `keys` in `mode` and returns what the last press comes to,
    /// having checked that the presses before it were swallowed.
    fn typed(keymap: &mut Keymap, mode: Mode, keys: &str) -> Outcome {
        let presses = parse_sequence(keys).unwrap();
        let (last, prefix) = presses.split_last().unwrap();
        for &press in prefix {
            assert_eq!(keymap.feed(mode, press), Outcome::Pending, "`{keys}`");
        }
        keymap.feed(mode, *last)
    }

    /// Checks that what `keymap` lists is what it does: every binding
    /// listed runs its command when its keys are typed, the keys are in the
    /// one form the notation has for them, and binding the list over again
    /// gives a keymap that lists the same.
    fn assert_the_list_binds_back(keymap: &Keymap) {
        let mut typing = keymap.clone();
        let mut again = Keymap::new();
        for mode in MODES {
            for (keys, command) in keymap.bindings(mode) {
                assert_eq!(
                    typed(&mut typing, mode, &keys),
                    Outcome::Command(command),
                    "`{keys}` in {mode:?}"
                );
                let presses = parse_sequence(&keys).unwrap();
                assert_eq!(sequence_notation(&presses), keys, "in {mode:?}");
                assert_eq!(again.bind(mode, &keys, command), Ok(()), "`{keys}`");
            }
        }
        for mode in MODES {
            assert_eq!(again.bindings(mode), keymap.bindings(mode), "{mode:?}");
        }
    }

    #[test]
    fn what_is_listed_binds_back_to_the_same_bindings() {
        let mut keymap = normal(&[
            ("g g", TOP),
            ("shift+g", DOWN),
            ("ctrl+w a b", QUIT),
            ("j", DOWN),
            ("ctrl+w a c", NEXT_TAB),
            ("ctrl+shift+space", TOP),
            ("$", DOWN),
            ("+", QUIT),
            ("ctrl++", TOP),
            ("alt+é", DOWN),
            ("f12 shift+tab esc", QUIT),
        ]);
        keymap.bind(Mode::Insert, "ctrl+shift+c", QUIT).unwrap();
        keymap.bind(Mode::Visual, "g g", DOWN).unwrap();
        keymap.unbind(Mode::Normal, "j").unwrap();
        assert_the_list_binds_back(&keymap);
        assert_eq!(keymap.bindings(Mode::Normal).len(), 10);
    }

    /// The bindings a user starts with are the ones a list of them is for.
    #[test]
    fn the_built_in_bindings_are_listed_and_bind_back() {
        let keymap = Keymap::default();
        assert_the_list_binds_back(&keymap);

        let keys_of = |mode: Mode, command: Command| -> Vec<String> {
            let bindings = keymap.bindings(mode).into_iter();
            let keys = bindings.filter(|(_, bound)| *bound == command);
            keys.map(|(keys, _)| keys).collect()
        };
        assert_eq!(keys_of(Mode::Normal, DOWN), ["j", "down"]);
        assert_eq!(keys_of(Mode::Normal, TOP), ["g g"]);
        assert_eq!(keys_of(Mode::Normal, NEXT_TAB), ["ctrl+tab", "g t"]);
        assert_eq!(keys_of(Mode::Normal, QUIT), ["Z Z"]);
        assert_eq!(keys_of(Mode::Insert, Command::Copy), ["ctrl+shift+c"]);
        assert_eq!(keys_of(Mode::Insert, QUIT), [] as [&str; 0]);
        // Every command can be found in the list of some mode.
        for &command in Command::ALL {
            if crate::input::defaults::PALETTE_ONLY.contains(&command.name()) {
                continue;
            }
            let bound = MODES.iter().any(|&mode| !keys_of(mode, command).is_empty());
            assert!(bound, "`{}` is in no list", command.name());
        }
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
