//! Text entry and drop-down lists, in a window of their own.

mod support;

use gpui::{
    ClipboardItem, Entity, EntityInputHandler as _, Render, SharedString, TestAppContext, Window,
    div, prelude::*, px, size as area,
};
use stretchedx_lib::ui::{
    controls::{NextControl, button, in_title_bar, select},
    shell,
    text_field::{TextField, TextFieldEvent},
};
use support::screen::View;

struct Form {
    field: Entity<TextField>,
    events: Vec<TextFieldEvent>,
    sizes: Vec<SharedString>,
    chosen: usize,
    usable: bool,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let choose = cx.listener(|form, index: &usize, _, cx| {
            form.chosen = *index;
            cx.notify();
        });
        div()
            .id("form")
            .on_action(|_: &NextControl, window, cx| window.focus_next(cx))
            .size_full()
            .flex()
            .flex_col()
            .child(div().w(px(200.)).child(self.field.clone()))
            .child(div().h(px(100.)))
            .child(select(
                "size",
                "Size",
                self.sizes.clone(),
                self.chosen,
                px(120.),
                self.usable,
                choose,
            ))
    }
}

fn form(cx: &mut TestAppContext) -> (Entity<Form>, View) {
    cx.update(shell::prepare);
    let window = cx.open_window(area(px(500.), px(400.)), |_, cx| {
        let field = cx.new(|cx| TextField::new("Name", "What it is called", cx));
        cx.subscribe(&field, |form: &mut Form, _, event, _| {
            form.events.push(*event)
        })
        .detach();
        Form {
            field,
            events: Vec::new(),
            sizes: ["1920 × 1080", "1440 × 1080", "1280 × 960"]
                .map(Into::into)
                .into(),
            chosen: 1,
            usable: true,
        }
    });
    let form = window.root(cx).unwrap();
    let mut view = View::new(window.into(), cx);
    // Only the window in front tells about its focus.
    view.cx.update(|window, _| window.activate_window());
    (form, view)
}

fn text(form: &Entity<Form>, view: &View) -> String {
    form.read_with(&view.cx, |form, cx| form.field.read(cx).text().to_owned())
}

fn chosen(form: &Entity<Form>, view: &View) -> usize {
    form.read_with(&view.cx, |form, _| form.chosen)
}

#[gpui::test]
fn typing_and_erasing(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    view.cx.simulate_input("Rust");
    assert_eq!(text(&form, &view), "Rust");

    view.keys("left left backspace");
    assert_eq!(text(&form, &view), "Rst");
    view.keys("delete");
    assert_eq!(text(&form, &view), "Rt");
    view.keys("right");
    view.cx.simulate_input("!");
    assert_eq!(text(&form, &view), "Rt!");
    view.keys("home delete end backspace");
    assert_eq!(text(&form, &view), "t");
    // Nothing is left on that side.
    view.keys("home backspace end delete");
    assert_eq!(text(&form, &view), "t");
}

#[gpui::test]
fn selecting_replaces_and_copies(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    view.cx.simulate_input("Rust");

    view.keys("shift-left shift-left");
    view.cx.simulate_input("n");
    assert_eq!(text(&form, &view), "Run");
    view.keys("home shift-right ctrl-c end ctrl-v");
    assert_eq!(text(&form, &view), "RunR");
    view.keys("shift-home ctrl-x");
    assert_eq!(text(&form, &view), "");
    view.keys("ctrl-v ctrl-v");
    assert_eq!(text(&form, &view), "RunRRunR");
    view.keys("home shift-end delete");
    assert_eq!(text(&form, &view), "");
    view.cx.simulate_input("ab");
    view.keys("ctrl-a backspace");
    assert_eq!(text(&form, &view), "");
}

#[gpui::test]
fn pasted_line_breaks_become_spaces(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    view.cx
        .write_to_clipboard(ClipboardItem::new_string("Counter\r\nStrike\n2".into()));

    view.keys("ctrl-v");

    assert_eq!(text(&form, &view), "Counter Strike 2");
}

#[gpui::test]
fn a_letter_of_two_code_points_goes_with_one_backspace(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    view.cx
        .write_to_clipboard(ClipboardItem::new_string("Pok\u{65}\u{301}".into()));

    view.keys("ctrl-v backspace");

    assert_eq!(text(&form, &view), "Pok");
}

#[gpui::test]
fn it_tells_when_it_changes_is_submitted_and_left(cx: &mut TestAppContext) {
    use TextFieldEvent::{Changed, Left, Submitted};
    let (form, mut view) = form(cx);
    let events = |view: &View| form.read_with(&view.cx, |form, _| form.events.clone());
    view.press("Name");
    view.cx.simulate_input("a");
    assert_eq!(events(&view), [Changed]);

    // Moving about is not a change, and neither is a look at another window.
    view.keys("left enter");
    view.cx.deactivate_window();
    view.cx.update(|window, _| window.activate_window());
    view.cx.run_until_parked();
    assert_eq!(events(&view), [Changed, Submitted]);
    view.press("size");
    assert_eq!(events(&view), [Changed, Submitted, Left]);

    // Setting the text from outside is nobody's typing.
    form.update(&mut view.cx, |form, cx| {
        form.field.update(cx, |field, cx| field.set_text("b", cx));
    });
    assert_eq!(text(&form, &view), "b");
    assert_eq!(events(&view).len(), 3);
}

#[gpui::test]
fn a_long_text_keeps_the_cursor_in_view(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    let field = form.read_with(&view.cx, |form, _| form.field.clone());
    let place = view.place("Name").unwrap();
    // Asks as an input method does, to put its suggestions there.
    let letter = |view: &mut View, index: usize| {
        view.cx.run_until_parked();
        view.cx
            .update(|window, cx| {
                field.update(cx, |field, cx| {
                    field.bounds_for_range(index..index, place, window, cx)
                })
            })
            .unwrap()
            .left()
    };

    view.cx.simulate_input(&"long ".repeat(30));
    assert!(letter(&mut view, 0) < place.left());
    let end = letter(&mut view, 150);
    assert!(place.left() < end && end <= place.right(), "{end}");

    view.keys("home");
    let start = letter(&mut view, 0);
    assert!(place.left() <= start && start < place.right(), "{start}");
}

#[gpui::test]
fn screen_readers_hear_the_name_and_the_text(cx: &mut TestAppContext) {
    let (_, mut view) = form(cx);
    view.press("Name");
    view.cx.simulate_input("Rust");

    let nodes = view.nodes();
    let field = nodes.iter().find(|node| node.role == "TextInput").unwrap();
    assert_eq!((&*field.text, &*field.value), ("Name", "Rust"));
    let list = nodes.iter().find(|node| node.role == "ComboBox").unwrap();
    assert_eq!((&*list.text, &*list.value), ("Size", "1440 × 1080"));
}

#[gpui::test]
fn a_choice_can_be_made_with_the_mouse(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("size");
    assert_eq!(
        view.all("ListBoxOption"),
        ["1920 × 1080", "1440 × 1080", "1280 × 960"]
    );

    view.press("size-2");

    assert_eq!(chosen(&form, &view), 2);
    assert!(view.all("ListBoxOption").is_empty());
}

#[gpui::test]
fn a_choice_can_be_made_with_the_keyboard(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("size");
    view.keys("down enter");
    assert_eq!(chosen(&form, &view), 2);
    assert!(view.all("ListBoxOption").is_empty());
    assert_eq!(view.focus(), "Size");

    // It opens with the arrows too, and stops at both ends.
    view.keys("down down up up up up enter");
    assert_eq!(chosen(&form, &view), 0);
    view.keys("space end enter");
    assert_eq!(chosen(&form, &view), 2);
    view.keys("space home enter");
    assert_eq!(chosen(&form, &view), 0);
}

#[gpui::test]
fn escape_and_a_click_beside_it_close_a_list_without_choosing(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("size");
    view.keys("down escape");
    assert!(view.all("ListBoxOption").is_empty());
    assert_eq!(view.focus(), "Size");

    view.press("size");
    view.keys("down");
    view.press("Name");
    assert!(view.all("ListBoxOption").is_empty());
    // The press only closed the list.
    assert_eq!(view.focus(), "Size");

    assert_eq!(chosen(&form, &view), 1);
}

#[gpui::test]
fn a_locked_list_does_not_open(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    form.update(&mut view.cx, |form, cx| {
        form.usable = false;
        cx.notify();
    });

    view.press("size");
    view.keys("down enter");

    assert!(view.all("ListBoxOption").is_empty());
    assert_eq!(chosen(&form, &view), 1);
}

#[gpui::test]
fn a_long_list_scrolls_inside_the_window(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    form.update(&mut view.cx, |form, cx| {
        form.sizes = (0..60).map(|n| format!("{n} × {n}").into()).collect();
        form.chosen = 40;
        cx.notify();
    });

    view.press("size");
    let list = view.place("size-list").unwrap();
    assert!(
        list.top() >= px(0.) && list.bottom() <= px(400.),
        "{list:?}"
    );
    // It opens at what is chosen.
    let inside = |view: &mut View, id| {
        let item = view.place(id).unwrap();
        list.top() <= item.top() && item.bottom() <= list.bottom()
    };
    assert!(inside(&mut view, "size-40"));
    assert!(!inside(&mut view, "size-59"));

    view.keys("end");
    assert!(inside(&mut view, "size-59"));
}

#[gpui::test]
fn tab_reaches_what_can_be_used(cx: &mut TestAppContext) {
    let (form, mut view) = form(cx);
    view.press("Name");
    view.keys("tab");
    assert_eq!(view.focus(), "Size");
    // Leaving an open list goes on from its button.
    view.keys("enter tab");
    assert!(view.all("ListBoxOption").is_empty());
    assert_eq!(view.focus(), "Name");

    form.update(&mut view.cx, |form, cx| {
        form.usable = false;
        cx.notify();
    });
    view.keys("tab");
    assert_eq!(view.focus(), "Name");
}

/// Counts what reaches the bar behind a button. Windows treats a press as one on the title bar in
/// the same places where the bar gets the wheel.
struct Bar(usize);

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .id("bar")
            .size_full()
            .on_scroll(cx.listener(|bar, _, _, _| bar.0 += 1))
            .child(in_title_bar(button("in-bar", "In the bar")).size(px(40.)))
    }
}

#[gpui::test]
fn a_button_in_the_title_bar_hides_the_bar_from_windows(cx: &mut TestAppContext) {
    let window = cx.open_window(area(px(200.), px(100.)), |_, _| Bar(0));
    let bar = window.root(cx).unwrap();
    let mut view = View::new(window.into(), cx);
    let button = view.place("in-bar").unwrap();
    let mut wheel = |position| {
        view.cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-20.))),
            ..Default::default()
        });
        bar.read_with(&view.cx, |bar, _| bar.0)
    };
    assert_eq!(wheel(button.center()), 0);
    assert_eq!(
        wheel(button.bottom_right() + gpui::point(px(20.), px(20.))),
        1
    );
}
