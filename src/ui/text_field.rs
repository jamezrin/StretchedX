//! One line of text to type in.
//!
//! Made from GPUI's example `input.rs`, Copyright 2022 - 2025 Zed Industries, Inc., under the
//! Apache License, Version 2.0. Changed for Stretched X: it scrolls, tells what happened to it, has
//! a name for screen readers, and looks like the rest of the window.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, Role, ShapedLine, SharedString,
    Subscription, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, accesskit, actions,
    canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};
use unicode_segmentation::UnicodeSegmentation as _;

use super::theme::{EDGE, INK, RAIL, SIGNAL, SOFT};

actions!(
    text_field,
    [
        /// The window goes, and the field with it.
        Leave,
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Submit,
    ]
);

const CONTEXT: &str = "TextField";
const CURSOR: Pixels = px(1.5);
/// The signal colour, seen through.
const SELECTED: u32 = 0xf0c9_3a4d;

pub fn bind_keys(cx: &mut App) {
    let here = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, here),
        KeyBinding::new("shift-backspace", Backspace, here),
        KeyBinding::new("delete", Delete, here),
        KeyBinding::new("left", Left, here),
        KeyBinding::new("right", Right, here),
        KeyBinding::new("shift-left", SelectLeft, here),
        KeyBinding::new("shift-right", SelectRight, here),
        KeyBinding::new("home", Home, here),
        KeyBinding::new("end", End, here),
        KeyBinding::new("shift-home", SelectHome, here),
        KeyBinding::new("shift-end", SelectEnd, here),
        KeyBinding::new("ctrl-a", SelectAll, here),
        KeyBinding::new("ctrl-c", Copy, here),
        KeyBinding::new("ctrl-x", Cut, here),
        KeyBinding::new("ctrl-v", Paste, here),
        KeyBinding::new("enter", Submit, here),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFieldEvent {
    /// Someone changed the text.
    Changed,
    /// Someone pressed Enter.
    Submitted,
    /// The focus went elsewhere.
    Left,
}

pub struct TextField {
    label: SharedString,
    placeholder: SharedString,
    focus: FocusHandle,
    text: SharedString,
    selected: Range<usize>,
    /// The cursor is at the start of the selection.
    reversed: bool,
    /// What an input method is still composing.
    marked: Option<Range<usize>>,
    /// How far the text is moved to the left to show the cursor.
    scrolled: Pixels,
    drawn: Option<(ShapedLine, Bounds<Pixels>)>,
    selecting: bool,
    _left: Option<Subscription>,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TextField {
    pub fn new(
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            label: label.into(),
            placeholder: placeholder.into(),
            focus: cx.focus_handle().tab_stop(true),
            text: SharedString::default(),
            selected: 0..0,
            reversed: false,
            marked: None,
            scrolled: px(0.),
            drawn: None,
            selecting: false,
            _left: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the text. This does not count as a change someone made.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into().into();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    fn before(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(start, _)| (start < offset).then_some(start))
            .unwrap_or(0)
    }

    fn after(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(start, _)| (start > offset).then_some(start))
            .unwrap_or(self.text.len())
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.before(self.cursor())
        } else {
            self.selected.start
        };
        self.move_to(to, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() {
            self.after(self.cursor())
        } else {
            self.selected.end
        };
        self.move_to(to, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.before(self.cursor()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.after(self.cursor()), window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), window, cx);
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, window, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.text.len(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.text.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.before(self.cursor()), window, cx);
        }
        self.erase(window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.after(self.cursor()), window, cx);
        }
        self.erase(window, cx);
    }

    fn erase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let selected = self.text[self.selected.clone()].to_owned();
            cx.write_to_clipboard(ClipboardItem::new_string(selected));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        self.erase(window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &one_line(&text), window, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextFieldEvent::Submitted);
    }

    fn mouse_down(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.letter_at(press.position);
        match press.click_count {
            1 if press.modifiers.shift => self.select_to(at, window, cx),
            1 => self.move_to(at, window, cx),
            2 => {
                let word = self
                    .text
                    .split_word_bound_indices()
                    .map(|(start, word)| start..start + word.len())
                    .find(|word| word.contains(&at) || word.end == self.text.len());
                if let Some(word) = word {
                    self.move_to(word.start, window, cx);
                    self.select_to(word.end, window, cx);
                }
            }
            _ => self.select_all(&SelectAll, window, cx),
        }
        self.selecting = press.click_count == 1;
    }

    fn mouse_move(&mut self, to: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.letter_at(to.position), window, cx);
        }
    }

    fn letter_at(&self, position: Point<Pixels>) -> usize {
        match &self.drawn {
            Some((line, bounds)) if line.text == self.text => {
                line.closest_index_for_x(position.x - bounds.left() + self.scrolled)
            }
            _ => 0,
        }
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        self.text
            .char_indices()
            .find(|(_, letter)| {
                let here = units >= offset;
                units += letter.len_utf16();
                here
            })
            .map_or(self.text.len(), |(start, _)| start)
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.text[..offset].encode_utf16().count()
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    /// Puts `new` in place of `range`, of what is being composed, or of the selection. Returns
    /// where it starts.
    fn put(&mut self, range: Option<Range<usize>>, new: &str) -> usize {
        let range = range
            .map(|range| self.range_from_utf16(&range))
            .or(self.marked.take())
            .unwrap_or(self.selected.clone());
        self.text = [&self.text[..range.start], new, &self.text[range.end..]]
            .concat()
            .into();
        self.marked = None;
        self.reversed = false;
        let end = range.start + new.len();
        self.selected = end..end;
        range.start
    }

    fn changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextFieldEvent::Changed);
        cx.notify();
    }

    fn line(&self, window: &Window) -> ShapedLine {
        let style = window.text_style();
        let (text, colour) = if self.text.is_empty() {
            (self.placeholder.clone(), rgb(SOFT).into())
        } else {
            (self.text.clone(), style.color)
        };
        let run = |len, underline| TextRun {
            len,
            font: style.font(),
            color: colour,
            background_color: None,
            underline,
            strikethrough: None,
        };
        let marked = self.marked.clone().unwrap_or(0..0);
        let composing = Some(UnderlineStyle {
            color: Some(colour),
            thickness: px(1.),
            wavy: false,
        });
        let runs: Vec<TextRun> = [
            run(marked.start, None),
            run(marked.len(), composing),
            run(text.len() - marked.end, None),
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        window
            .text_system()
            .shape_line(text, font_size, &runs, None)
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.line(window);
        let cursor = line.x_for_index(self.cursor());
        // Only as far as needed, and never past the end of the text.
        self.scrolled = self
            .scrolled
            .min(cursor)
            .max(cursor + CURSOR - bounds.size.width)
            .min((line.width() + CURSOR - bounds.size.width).max(px(0.)));
        let origin = point(bounds.left() - self.scrolled, bounds.top());
        let focused = self.focus.is_focused(window);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let height = bounds.size.height;
            if focused && !self.selected.is_empty() {
                let [start, end] =
                    [self.selected.start, self.selected.end].map(|at| line.x_for_index(at));
                let area = Bounds::new(origin + point(start, px(0.)), size(end - start, height));
                window.paint_quad(fill(area, rgba(SELECTED)));
            }
            if let Err(error) = line.paint(origin, height, TextAlign::Left, None, window, cx) {
                tracing::warn!(%error, "could not draw a text field");
            }
            if focused && self.selected.is_empty() {
                let area = Bounds::new(origin + point(cursor, px(0.)), size(CURSOR, height));
                window.paint_quad(fill(area, rgb(INK)));
            }
        });
        self.drawn = Some((line, bounds));
    }
}

/// Line breaks become spaces.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ")
}

/// How input methods read and change the text. They count in UTF-16.
impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_from_utf16(&range);
        self.move_to(range.start, window, cx);
        self.select_to(range.end, window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.offset_to_utf16(self.text.len()))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.put(range, new);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = self.put(range, new);
        self.marked = (!new.is_empty()).then(|| start..start + new.len());
        if let Some(selected) = selected {
            let start = self.offset_to_utf16(start);
            let length = new.encode_utf16().count();
            let [from, to] = [selected.start, selected.end]
                .map(|at| self.offset_from_utf16(start + at.min(length)));
            self.selected = from..to;
        }
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, _) = self.drawn.as_ref()?;
        if line.text != self.text {
            return None;
        }
        let range = self.range_from_utf16(&range);
        let x = |at| bounds.left() + line.x_for_index(at) - self.scrolled;
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.letter_at(point)))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        self._left.get_or_insert_with(|| {
            cx.on_blur(&focus, window, |field, window, cx| {
                field.selecting = false;
                // Behind another window it still has the focus.
                if window.is_window_active() {
                    cx.emit(TextFieldEvent::Left);
                }
            })
        });
        let field = cx.entity();
        let name = self.label.clone();
        let set = cx.listener(
            |field: &mut Self, data: &accesskit::ActionData, window, cx| {
                if let accesskit::ActionData::Value(text) = data {
                    let all = Some(0..field.offset_to_utf16(field.text.len()));
                    field.replace_text_in_range(all, &one_line(text), window, cx);
                }
            },
        );
        div()
            .debug_selector(|| name.to_string())
            .id(name.clone())
            .role(Role::TextInput)
            .aria_label(name)
            .aria_value(self.text.clone())
            .aria_placeholder(self.placeholder.clone())
            .on_a11y_action(accesskit::Action::SetValue, move |data, window, cx| {
                if let Some(data) = data {
                    set(data, window, cx);
                }
            })
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|_, _: &Leave, _, cx| cx.emit(TextFieldEvent::Left)))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|field, _, _, _| field.selecting = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|field, _, _, _| field.selecting = false),
            )
            .w_full()
            .px(px(11.))
            .py(px(7.))
            .bg(rgb(RAIL))
            .border_1()
            .border_color(rgb(EDGE))
            .rounded(px(5.))
            .focus(|style| style.border_color(rgb(SIGNAL)))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let focus = field.read(cx).focus.clone();
                        let handler = ElementInputHandler::new(bounds, field.clone());
                        window.handle_input(&focus, handler, cx);
                        field.update(cx, |field, cx| field.paint(bounds, window, cx));
                    },
                )
                .w_full()
                .h(window.line_height()),
            )
    }
}
