//! Tests of what the row of tabs holds besides panes: the names, the
//! colours, the order and the activity of the tabs, and going back to the
//! tab that was shown before.

use super::testing::Dice;
use super::*;

const BLUE: Rgb = Rgb(0x02, 0x75, 0xd8);
const RED: Rgb = Rgb(0xd9, 0x53, 0x4f);

fn pane(number: u32) -> PaneId {
    PaneId(number)
}

fn numbers(panes: Vec<PaneId>) -> Vec<u32> {
    panes.iter().map(|pane| pane.0).collect()
}

/// `count` tabs of one pane each, panes 0 up from there, with the last
/// active.
fn tabs_of(count: u32) -> Tabs {
    let mut tabs = Tabs::new(pane(0));
    for number in 1..count {
        let _ = tabs.new_tab(pane(number));
    }
    tabs
}

/// The row of tabs, each as the number of its pane.
fn row(tabs: &Tabs) -> Vec<u32> {
    tabs.tab_focuses().map(|pane| pane.0).collect()
}

/// The number of the pane that the tab on show has the focus in.
fn shown(tabs: &Tabs) -> Option<u32> {
    tabs.focused().map(|pane| pane.0)
}

/// What closing the panes `numbers` changes when the tab on show is not
/// among them.
fn closed_apart(panes: &[u32]) -> Change {
    Change {
        closed: panes.iter().copied().map(pane).collect(),
        ..Change::NONE
    }
}

#[test]
fn a_tab_is_named_after_its_shell_until_the_user_names_it() {
    let mut tabs = tabs_of(3);
    assert!(tabs.tab_marks().all(|mark| mark.name.is_none()));

    assert!(tabs.rename_tab(1, "build"));
    let names: Vec<Option<&str>> = tabs.tab_marks().map(|mark| mark.name).collect();
    assert_eq!(names, [None, Some("build"), None]);
    // What it was called already is no change.
    assert!(!tabs.rename_tab(1, "build"));
    // Whatever else happens to the tabs, the name stays with its tab.
    assert!(tabs.move_tab(1, 2));
    assert_eq!(tabs.tab_marks().nth(2).unwrap().name, Some("build"));
    let _ = tabs.new_tab(pane(3));
    assert_eq!(row(&tabs), [0, 2, 3, 1]);
    assert_eq!(tabs.tab_marks().nth(3).unwrap().name, Some("build"));

    // A blank name is none, and the tab is named after its shell again.
    assert!(tabs.rename_tab(3, "   "));
    assert_eq!(tabs.tab_marks().nth(3).unwrap().name, None);
    assert!(!tabs.rename_tab(3, ""));
    // Around a name there is no space.
    assert!(tabs.rename_tab(0, "  two words \t"));
    assert_eq!(tabs.tab_marks().next().unwrap().name, Some("two words"));
}

#[test]
fn a_tab_that_is_not_there_is_not_named_or_coloured() {
    let mut tabs = tabs_of(2);
    for missing in [2, 3, usize::MAX] {
        assert!(!tabs.rename_tab(missing, "x"), "{missing}");
        assert!(!tabs.set_tab_color(missing, Some(BLUE)), "{missing}");
    }
    assert!(
        tabs.tab_marks()
            .all(|mark| mark.name.is_none() && mark.color.is_none())
    );
    let mut none = Tabs::new(pane(0));
    let _ = none.close_tab();
    assert!(!none.rename_tab(0, "x"));
    assert!(!none.set_tab_color(0, Some(RED)));
    assert_eq!(none.tab_marks().len(), 0);
}

#[test]
fn a_tab_has_the_colour_it_was_given_until_it_is_given_none() {
    let mut tabs = tabs_of(3);
    assert!(tabs.set_tab_color(0, Some(BLUE)));
    assert!(tabs.set_tab_color(2, Some(RED)));
    assert!(!tabs.set_tab_color(2, Some(RED)), "the same colour");
    let colors: Vec<Option<Rgb>> = tabs.tab_marks().map(|mark| mark.color).collect();
    assert_eq!(colors, [Some(BLUE), None, Some(RED)]);

    // The colour goes with its tab.
    assert!(tabs.move_tab(0, 2));
    let colors: Vec<Option<Rgb>> = tabs.tab_marks().map(|mark| mark.color).collect();
    assert_eq!(colors, [None, Some(RED), Some(BLUE)]);

    assert!(tabs.set_tab_color(2, None));
    assert!(!tabs.set_tab_color(2, None), "no colour already");
    assert_eq!(tabs.tab_marks().last().unwrap().color, None);
}

#[test]
fn naming_and_colouring_change_no_pane_and_no_place() {
    let mut tabs = tabs_of(3);
    let panes = tabs.panes();
    let active = tabs.active();
    let layout = tabs.layout(Size::new(20, 8));
    assert!(tabs.rename_tab(0, "one"));
    assert!(tabs.set_tab_color(1, Some(BLUE)));
    assert_eq!((tabs.panes(), tabs.active()), (panes, active));
    assert_eq!(tabs.layout(Size::new(20, 8)), layout);
}

#[test]
fn the_active_tab_moves_one_place_and_stops_at_the_ends() {
    let mut tabs = tabs_of(4);
    assert_eq!(tabs.active(), Some(3));
    assert!(!tabs.move_tab_right(), "the last tab does not go round");
    assert!(tabs.move_tab_left());
    assert_eq!((row(&tabs), tabs.active()), (vec![0, 1, 3, 2], Some(2)));
    assert!(tabs.move_tab_left());
    assert!(tabs.move_tab_left());
    assert_eq!((row(&tabs), tabs.active()), (vec![3, 0, 1, 2], Some(0)));
    assert!(!tabs.move_tab_left(), "the first tab does not go round");
    assert_eq!(row(&tabs), [3, 0, 1, 2]);
    assert!(tabs.move_tab_right());
    assert_eq!((row(&tabs), tabs.active()), (vec![0, 3, 1, 2], Some(1)));
    // It is the same tab on show, with the same pane in focus.
    assert_eq!(shown(&tabs), Some(3));

    let mut alone = tabs_of(1);
    assert!(!alone.move_tab_left() && !alone.move_tab_right());
    let mut none = tabs_of(1);
    let _ = none.close_tab();
    assert!(!none.move_tab_left() && !none.move_tab_right());
}

#[test]
fn a_tab_moved_to_a_place_takes_the_tabs_between_one_place_back() {
    let mut tabs = tabs_of(5);
    assert!(tabs.move_tab(0, 3));
    assert_eq!(row(&tabs), [1, 2, 3, 0, 4]);
    assert!(tabs.move_tab(4, 1));
    assert_eq!(row(&tabs), [1, 4, 2, 3, 0]);
    assert!(!tabs.move_tab(2, 2), "to where it is");
    assert!(
        !tabs.move_tab(5, 0) && !tabs.move_tab(0, 5),
        "to or from nowhere"
    );
    assert!(!tabs.move_tab(usize::MAX, 0));
    assert_eq!(row(&tabs), [1, 4, 2, 3, 0]);
}

#[test]
fn whichever_tab_moves_the_active_tab_stays_the_one_on_show() {
    for active in 0..4 {
        for from in 0..4 {
            for to in 0..4 {
                let mut tabs = tabs_of(4);
                let _ = tabs.select_tab(active);
                let on_show = shown(&tabs);
                let moved = row(&tabs)[from];
                assert_eq!(tabs.move_tab(from, to), from != to);
                let now = row(&tabs);
                assert_eq!(now[to], moved, "{from} to {to}");
                // The same tabs, and the one on show is the one that was.
                let mut sorted = now.clone();
                sorted.sort_unstable();
                assert_eq!(sorted, [0, 1, 2, 3]);
                assert_eq!(
                    shown(&tabs),
                    on_show,
                    "{from} to {to} with {active} on show"
                );
                assert_eq!(now[tabs.active().unwrap()], on_show.unwrap());
            }
        }
    }
}

#[test]
fn the_tab_that_was_shown_before_is_gone_back_to() {
    let mut tabs = tabs_of(4);
    // Nothing was shown before the first tab that there was, but the tab
    // that was opened from it.
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(tabs.active(), Some(2));
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(tabs.active(), Some(3));

    let _ = tabs.select_tab(0);
    let _ = tabs.next_tab();
    assert_eq!(tabs.active(), Some(1));
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(tabs.active(), Some(0));
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(tabs.active(), Some(1));

    // A tab that is selected again is no other tab shown.
    assert_eq!(tabs.select_tab(1), Change::NONE);
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(tabs.active(), Some(0));
}

#[test]
fn the_last_tab_is_the_same_one_whichever_way_the_tabs_are_moved() {
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(2);
    assert!(tabs.move_tab(0, 1));
    assert_eq!(row(&tabs), [1, 0, 2]);
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(0));
    assert_eq!(tabs.active(), Some(1));
}

#[test]
fn there_is_no_going_back_to_a_tab_that_is_closed() {
    let mut tabs = tabs_of(3);
    // Nothing was shown before the one tab of a model that is new.
    assert_eq!(Tabs::new(pane(0)).toggle_last_tab(), Change::NONE);

    let _ = tabs.select_tab(1);
    assert_eq!(
        tabs.close_tab(),
        Change {
            closed: vec![pane(1)],
            ..Change::SHOWN
        }
    );
    // The tab after the one closed is shown, and the tab before it was the
    // last one, which is where the last tab is gone to.
    assert_eq!(shown(&tabs), Some(2));
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);

    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(1);
    // The last tab is closed with its pane, from another tab.
    assert_eq!(tabs.close(pane(0)).closed, [pane(0)]);
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);
    assert_eq!(tabs.active(), Some(0));

    // Closing the tab that is shown leaves the one before it to go back to
    // only if that is some other tab than the one shown now.
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(2);
    let _ = tabs.close_tab();
    assert_eq!(shown(&tabs), Some(1));
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(0));
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(1));
}

#[test]
fn the_other_tabs_close_with_all_their_panes_and_the_one_on_show_stays() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.split(Direction::Right, pane(2));
    let _ = tabs.new_tab(pane(3));
    let _ = tabs.new_tab(pane(4));
    let _ = tabs.select_tab(1);
    let layout = tabs.layout(Size::new(20, 8));
    assert_eq!(row(&tabs), [0, 2, 3, 4]);

    let change = tabs.close_other_tabs();
    assert_eq!(change, closed_apart(&[0, 3, 4]));
    assert_eq!((row(&tabs), tabs.active()), (vec![2], Some(0)));
    assert_eq!(numbers(tabs.panes()), [1, 2]);
    assert_eq!(tabs.layout(Size::new(20, 8)), layout);
    // Once, and then there is no other.
    assert_eq!(tabs.close_other_tabs(), Change::NONE);
}

#[test]
fn the_tabs_to_the_right_close_and_those_to_the_left_stay() {
    let mut tabs = tabs_of(5);
    let _ = tabs.select_tab(2);
    assert_eq!(tabs.close_tabs_to_the_right(), closed_apart(&[3, 4]));
    assert_eq!((row(&tabs), tabs.active()), (vec![0, 1, 2], Some(2)));
    assert_eq!(
        tabs.close_tabs_to_the_right(),
        Change::NONE,
        "none is there"
    );
    assert_eq!(shown(&tabs), Some(2));

    let mut tabs = tabs_of(5);
    let _ = tabs.select_tab(0);
    assert_eq!(tabs.close_tabs_to_the_right(), closed_apart(&[1, 2, 3, 4]));
    assert_eq!((row(&tabs), tabs.active()), (vec![0], Some(0)));
}

#[test]
fn the_tabs_to_the_left_close_and_those_to_the_right_stay() {
    let mut tabs = tabs_of(5);
    let _ = tabs.select_tab(3);
    assert_eq!(tabs.close_tabs_to_the_left(), closed_apart(&[0, 1, 2]));
    // The tab on show is the first now.
    assert_eq!((row(&tabs), tabs.active()), (vec![3, 4], Some(0)));
    assert_eq!(shown(&tabs), Some(3));
    assert_eq!(tabs.close_tabs_to_the_left(), Change::NONE, "none is there");
    assert_eq!(tabs.next_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(4));

    let mut tabs = tabs_of(1);
    assert_eq!(tabs.close_tabs_to_the_left(), Change::NONE);
    assert_eq!(tabs.close_tabs_to_the_right(), Change::NONE);
    assert_eq!(tabs.close_other_tabs(), Change::NONE);
    let _ = tabs.close_tab();
    assert_eq!(tabs.close_tabs_to_the_left(), Change::NONE);
    assert_eq!(tabs.close_tabs_to_the_right(), Change::NONE);
    assert_eq!(tabs.close_other_tabs(), Change::NONE);
    assert!(tabs.is_empty());
}

#[test]
fn closing_tabs_by_their_place_keeps_the_way_back_where_it_still_goes() {
    let mut tabs = tabs_of(4);
    let _ = tabs.select_tab(1);
    let _ = tabs.select_tab(3);
    // Tab 1 was shown before, and is to the left.
    let _ = tabs.close_tabs_to_the_left();
    assert_eq!(tabs.toggle_last_tab(), Change::NONE, "its tab is gone");

    let mut tabs = tabs_of(4);
    let _ = tabs.select_tab(1);
    let _ = tabs.select_tab(2);
    // Tab 1 is to the left of tab 2, and stays when the right is closed.
    let _ = tabs.close_tabs_to_the_right();
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(1));
}

#[test]
fn a_tab_closed_by_its_place_leaves_the_tab_on_show_on_show() {
    let mut tabs = tabs_of(5);
    let _ = tabs.select_tab(3);
    // One to the left of it, and then one to the right: the same tab is on
    // show, in whichever place it has come to.
    assert_eq!(tabs.close_tab_at(1), closed_apart(&[1]));
    assert_eq!(
        (row(&tabs), tabs.active(), shown(&tabs)),
        (vec![0, 2, 3, 4], Some(2), Some(3))
    );
    assert_eq!(tabs.close_tab_at(3), closed_apart(&[4]));
    assert_eq!(
        (row(&tabs), tabs.active(), shown(&tabs)),
        (vec![0, 2, 3], Some(2), Some(3))
    );

    // The one on show is closed as the command closes it.
    assert_eq!(
        tabs.close_tab_at(2),
        Change {
            closed: vec![pane(3)],
            ..Change::SHOWN
        }
    );
    assert_eq!((row(&tabs), shown(&tabs)), (vec![0, 2], Some(2)));

    // No tab, no change.
    for missing in [2, 3, usize::MAX] {
        assert_eq!(tabs.close_tab_at(missing), Change::NONE, "{missing}");
    }
    assert_eq!(row(&tabs), [0, 2]);
    // The last tab leaves nothing, and nothing is left to close.
    let _ = tabs.close_tab_at(0);
    let _ = tabs.close_tab_at(0);
    assert!(tabs.is_empty());
    assert_eq!(tabs.close_tab_at(0), Change::NONE);
}

#[test]
fn closing_a_tab_by_its_place_closes_all_its_panes_and_keeps_the_way_back() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.split(Direction::Right, pane(2));
    let _ = tabs.new_tab(pane(3));
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(2);
    let layout = tabs.layout(Size::new(20, 8));
    assert_eq!(tabs.close_tab_at(1), closed_apart(&[1, 2]));
    assert_eq!(tabs.layout(Size::new(20, 8)), layout);
    // The tab shown before the one that is shown now is still the one that
    // is gone back to, in its new place.
    assert_eq!(tabs.toggle_last_tab(), Change::SHOWN);
    assert_eq!(shown(&tabs), Some(0));

    // One that was gone back to is not.
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(0);
    let _ = tabs.select_tab(2);
    assert_eq!(tabs.close_tab_at(0), closed_apart(&[0]));
    assert_eq!(tabs.toggle_last_tab(), Change::NONE);
}

#[test]
fn a_tab_that_is_not_shown_has_activity_where_one_of_its_panes_printed() {
    let mut tabs = Tabs::new(pane(0));
    let _ = tabs.new_tab(pane(1));
    let _ = tabs.split(Direction::Right, pane(2));
    let _ = tabs.new_tab(pane(3));
    let activity =
        |tabs: &Tabs| -> Vec<bool> { tabs.tab_marks().map(|mark| mark.activity).collect() };
    assert_eq!(activity(&tabs), [false; 3]);

    // The tab on show is looked at: no activity there.
    assert!(!tabs.note_output(pane(3)));
    assert_eq!(activity(&tabs), [false; 3]);

    // Of the panes that are not shown, any one of a tab marks it, and the
    // second mark is no news.
    assert!(tabs.note_output(pane(2)));
    assert!(!tabs.note_output(pane(1)));
    assert!(!tabs.note_output(pane(2)));
    assert_eq!(activity(&tabs), [false, true, false]);
    assert!(tabs.note_output(pane(0)));
    assert_eq!(activity(&tabs), [true, true, false]);

    // A pane that is not held has no tab to mark.
    assert!(!tabs.note_output(pane(9)));
    assert_eq!(activity(&tabs), [true, true, false]);

    // Showing a tab is seeing what it printed. The others keep theirs.
    assert_eq!(tabs.select_tab(1), Change::SHOWN);
    assert_eq!(activity(&tabs), [true, false, false]);
    // And while it is shown, what it prints is seen.
    assert!(!tabs.note_output(pane(1)));
    // But the tab that is left is one that is not shown.
    assert_eq!(tabs.select_tab(2), Change::SHOWN);
    assert!(tabs.note_output(pane(1)));
    assert_eq!(activity(&tabs), [true, true, false]);
}

#[test]
fn every_way_of_showing_a_tab_has_it_seen() {
    let marked = |tabs: &mut Tabs, others: &[u32]| {
        for &other in others {
            let _ = tabs.note_output(pane(other));
        }
    };
    let on_show = |tabs: &Tabs| {
        tabs.tab_marks()
            .nth(tabs.active().unwrap())
            .unwrap()
            .activity
    };

    // By the number of the tab, and by going round.
    for way in 0..4 {
        let mut tabs = tabs_of(3);
        let _ = tabs.select_tab(1);
        marked(&mut tabs, &[0, 2]);
        match way {
            0 => drop(tabs.select_tab(0)),
            1 => drop(tabs.next_tab()),
            2 => drop(tabs.toggle_last_tab().closed),
            _ => drop(tabs.previous_tab()),
        };
        assert!(!on_show(&tabs), "way {way}");
    }

    // By the tab on show closing, which shows the tab next to it.
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(1);
    marked(&mut tabs, &[0, 2]);
    let _ = tabs.close_tab();
    assert_eq!(shown(&tabs), Some(2));
    assert!(!on_show(&tabs));
    assert!(tabs.tab_marks().next().unwrap().activity);

    // By the last pane of the tab on show closing, which comes to the same.
    let mut tabs = tabs_of(3);
    let _ = tabs.select_tab(1);
    marked(&mut tabs, &[0, 2]);
    let _ = tabs.close(pane(1));
    assert!(!on_show(&tabs));

    // And by a tab opening, which is shown and has nothing to see.
    let mut tabs = tabs_of(2);
    let _ = tabs.select_tab(0);
    marked(&mut tabs, &[1]);
    let _ = tabs.new_tab(pane(2));
    assert!(!on_show(&tabs));
    assert!(tabs.tab_marks().nth(2).unwrap().activity);
}

/// The row of tabs as a plain account, to compare the model with: for each
/// tab the pane it is told apart by and whether it has activity, which tab
/// is shown and which was before. Each operation is done here in the
/// plainest way there is.
#[derive(Debug, PartialEq)]
struct Account {
    row: Vec<(u32, bool)>,
    active: usize,
    last: Option<u32>,
}

impl Account {
    fn new() -> Account {
        Account {
            row: vec![(0, false)],
            active: 0,
            last: None,
        }
    }

    fn show(&mut self, index: usize) {
        if self.active != index {
            self.last = Some(self.row[self.active].0);
        }
        self.active = index;
        self.row[index].1 = false;
    }

    /// Takes the tabs from `from` up to `to` out, none of them the active.
    fn drop_tabs(&mut self, from: usize, to: usize) {
        let gone: Vec<u32> = self.row.drain(from..to).map(|(pane, _)| pane).collect();
        if self.last.is_some_and(|last| gone.contains(&last)) {
            self.last = None;
        }
        if from < self.active {
            self.active -= gone.len();
        }
    }

    /// The row of the model, as an account has it.
    fn row_of(tabs: &Tabs) -> Vec<(u32, bool)> {
        let row = tabs.tab_focuses().zip(tabs.tab_marks());
        row.map(|(pane, mark)| (pane.0, mark.activity)).collect()
    }

    /// The pane of the tab that the model goes back to, if any.
    fn last_of(tabs: &Tabs) -> Option<u32> {
        let id = tabs.last?;
        let tab = tabs.tabs.iter().find(|tab| tab.id == id)?;
        Some(tab.focused.0)
    }
}

#[test]
fn any_operations_on_the_row_leave_the_tabs_as_a_plain_account_has_them() {
    let mut dice = Dice(5);
    for _ in 0..30 {
        let mut tabs = tabs_of(1);
        let mut account = Account::new();
        let mut next = 1;
        for step in 0..300 {
            let count = account.row.len();
            let at = |dice: &mut Dice| dice.roll(count as u64) as usize;
            match dice.roll(10) {
                0 if count < 8 => {
                    let _ = tabs.new_tab(pane(next));
                    let index = account.active + 1;
                    account.row.insert(index, (next, false));
                    account.show(index);
                    next += 1;
                }
                1 | 2 => {
                    // Any index, and now and then one that is not a tab.
                    let index = dice.roll(count as u64 + 1) as usize;
                    let _ = tabs.select_tab(index);
                    if index < count {
                        account.show(index);
                    }
                }
                3 => {
                    let (from, to) = (at(&mut dice), at(&mut dice));
                    assert_eq!(tabs.move_tab(from, to), from != to);
                    let tab = account.row.remove(from);
                    account.row.insert(to, tab);
                    let active = account.active;
                    account.active = match active {
                        a if a == from => to,
                        a if from < a && a <= to => a - 1,
                        a if to <= a && a < from => a + 1,
                        a => a,
                    };
                }
                4 => {
                    let _ = tabs.toggle_last_tab();
                    let last = account.last;
                    let target =
                        last.and_then(|last| account.row.iter().position(|tab| tab.0 == last));
                    if let Some(index) = target {
                        account.show(index);
                    }
                }
                5 => {
                    let active = account.active;
                    match dice.roll(3) {
                        0 => {
                            let _ = tabs.close_tabs_to_the_left();
                            account.drop_tabs(0, active);
                        }
                        1 => {
                            let _ = tabs.close_tabs_to_the_right();
                            account.drop_tabs(active + 1, count);
                        }
                        _ => {
                            let _ = tabs.close_other_tabs();
                            account.drop_tabs(active + 1, count);
                            account.drop_tabs(0, active);
                        }
                    }
                }
                6 if count > 1 => {
                    let _ = tabs.close_tab();
                    let (gone, _) = account.row.remove(account.active);
                    let now = account.active.min(account.row.len() - 1);
                    account.active = now;
                    account.row[now].1 = false;
                    // There is no going back to a tab that is closed, or to
                    // the one that is shown.
                    if account.last == Some(gone) || account.last == Some(account.row[now].0) {
                        account.last = None;
                    }
                }
                7 | 8 => {
                    // Output from the pane of any tab, or of none.
                    let index = dice.roll(count as u64 + 1) as usize;
                    let number = account.row.get(index).map_or(next + 5, |tab| tab.0);
                    let news = tabs.note_output(pane(number));
                    let marks = index < count && account.active != index && !account.row[index].1;
                    assert_eq!(news, marks, "step {step}");
                    if marks {
                        account.row[index].1 = true;
                    }
                }
                _ => {
                    // Naming and colouring change none of the account.
                    let index = at(&mut dice);
                    let _ = tabs.rename_tab(index, if dice.roll(2) == 0 { "n" } else { "" });
                    let _ = tabs.set_tab_color(index, (dice.roll(2) == 0).then_some(BLUE));
                }
            }
            assert_eq!(Account::row_of(&tabs), account.row, "step {step}");
            assert_eq!(tabs.active(), Some(account.active), "step {step}");
            assert_eq!(Account::last_of(&tabs), account.last, "step {step}");
        }
    }
}
