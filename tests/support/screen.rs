//! The app with its window, read the way a screen reader reads it.

use std::{cell::RefCell, collections::BTreeMap, ops::Deref, rc::Rc};

use gpui::{
    AnyWindowHandle, Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels,
    VisualTestContext,
};
use stretchedx_lib::system::TrayGame;
use stretchedx_lib::ui::windows::{AddTray, StatusIcon, Windows};

use super::*;

/// What the icon next to the clock says, and whether it offers to restore the desktop.
pub type TrayText = Rc<RefCell<(String, bool)>>;

type TrayPresets = Rc<RefCell<Vec<TrayGame>>>;

struct FakeTray(TrayText, TrayPresets);

impl StatusIcon for FakeTray {
    fn update_presets(&self, games: &[TrayGame]) {
        self.1.replace(games.to_vec());
    }

    fn update(&self, status: &str, can_restore: bool, _paused: bool) {
        *self.0.borrow_mut() = (status.into(), can_restore);
    }
}

pub struct Screen {
    app: TestApp,
    pub tray: TrayText,
    pub tray_presets: TrayPresets,
}

impl Deref for Screen {
    type Target = TestApp;

    fn deref(&self) -> &TestApp {
        &self.app
    }
}

/// Opens the app in a window, with an icon next to the clock.
pub async fn open(
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    cx: &mut TestAppContext,
) -> Screen {
    open_with(system(), backend, profiles, cx).await
}

pub async fn open_with(
    system: System,
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    cx: &mut TestAppContext,
) -> Screen {
    let folder = TempDir::new().unwrap();
    open_app(folder, system, backend, profiles, 0, cx).await
}

/// `late` is how often adding the icon next to the clock fails before it works.
pub async fn open_in(
    folder: TempDir,
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    late: usize,
    cx: &mut TestAppContext,
) -> Screen {
    open_app(folder, system(), backend, profiles, late, cx).await
}

pub async fn open_app(
    folder: TempDir,
    system: System,
    backend: FakeBackend,
    profiles: Vec<GameProfile>,
    mut late: usize,
    cx: &mut TestAppContext,
) -> Screen {
    let (app, commands) = start(folder, backend, profiles, system, cx);
    let tray = TrayText::default();
    let text = tray.clone();
    let tray_presets = TrayPresets::default();
    let presets = tray_presets.clone();
    let add_tray: AddTray = Box::new(move || {
        if late > 0 {
            late -= 1;
            return Err(AppError::backend("tray_failed", "No taskbar yet.", None));
        }
        Ok(Box::new(FakeTray(text.clone(), presets.clone())))
    });
    let windows = Windows::new(app.model.clone(), app.service.clone(), Some(add_tray));
    cx.spawn(async move |mut cx| windows.run(commands, &mut cx).await)
        .detach();
    let screen = Screen {
        app,
        tray,
        tray_presets,
    };
    screen.send(Command::Show(None), cx);
    screen.wait(cx, |cx| !cx.windows().is_empty()).await;
    screen.ready(cx).await;
    screen
}

impl Screen {
    pub fn send(&self, command: Command, cx: &mut TestAppContext) {
        self.model.read_with(cx, |model, _| model.send(command));
        cx.run_until_parked();
    }

    pub fn window(&self, cx: &mut TestAppContext) -> View {
        cx.run_until_parked();
        let window = cx.windows().pop().expect("there is no window");
        View::new(window, cx)
    }

    /// Waits until the window looks a certain way and its buttons can be used, and returns it.
    pub async fn see(
        &self,
        cx: &mut TestAppContext,
        mut what: impl FnMut(&mut View) -> bool,
    ) -> View {
        self.wait(cx, |cx| {
            let settled = self.model.read_with(cx, |model, _| !model.busy());
            settled && !cx.windows().is_empty() && what(&mut self.window(cx))
        })
        .await;
        self.window(cx)
    }
}

/// An open window.
pub struct View {
    pub cx: VisualTestContext,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub id: String,
    pub role: String,
    /// What it is called, or what it says if it has no name.
    pub text: String,
    pub value: String,
    pub description: String,
    /// Pressed, switched on or chosen.
    pub on: bool,
    pub focused: bool,
    pub pressable: bool,
}

impl View {
    pub fn new(window: AnyWindowHandle, cx: &TestAppContext) -> Self {
        let mut cx = VisualTestContext::from_window(window, cx);
        cx.simulate_accessibility_activation();
        Self { cx }
    }

    pub fn nodes(&mut self) -> Vec<Node> {
        self.cx.run_until_parked();
        let tree = self
            .cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("nothing was drawn");
        let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
        let focus = tree["gpui_focus"].as_str().unwrap_or_default();
        let nodes: BTreeMap<String, serde_json::Value> =
            serde_json::from_value(tree["nodes"].clone()).unwrap();
        let mut nodes: Vec<(String, serde_json::Value)> = nodes.into_iter().collect();
        // They are named a to z, aa, ab and so on.
        nodes.sort_by_key(|(name, _)| (name.len(), name.clone()));
        let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
        nodes
            .iter()
            .map(|(name, node)| {
                let aria = &node["aria"];
                Node {
                    id: text(&node["element_id"]),
                    role: text(&aria["role"]),
                    text: match text(&aria["label"]) {
                        label if label.is_empty() => text(&aria["value"]),
                        label => label,
                    },
                    value: text(&aria["value"]),
                    description: text(&aria["description"]),
                    on: aria["toggled"] == "True" || aria["selected"] == true,
                    focused: name == focus,
                    pressable: aria["on_action"]
                        .as_array()
                        .is_some_and(|actions| actions.contains(&"Click".into())),
                }
            })
            .collect()
    }

    pub fn says(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.text.contains(text))
    }

    pub fn says_exactly(&mut self, text: &str) -> bool {
        self.nodes().iter().any(|node| node.text == text)
    }

    /// What the control with this name is set to.
    pub fn value(&mut self, name: &str) -> String {
        let nodes = self.nodes();
        let node = nodes.iter().find(|node| node.text == name);
        node.unwrap_or_else(|| panic!("nothing is called {name}"))
            .value
            .clone()
    }

    /// The texts of everything with this role, in order.
    pub fn all(&mut self, role: &str) -> Vec<String> {
        self.nodes()
            .into_iter()
            .filter(|node| node.role == role)
            .map(|node| node.text)
            .collect()
    }

    /// The only text with this role.
    pub fn the(&mut self, role: &str) -> String {
        let all = self.all(role);
        assert_eq!(all.len(), 1, "{role}: {all:?}");
        all.into_iter().next().unwrap()
    }

    pub fn focus(&mut self) -> String {
        let focused = self.nodes().into_iter().find(|node| node.focused);
        focused.map(|node| node.text).unwrap_or_default()
    }

    pub fn place(&mut self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id)
    }

    pub fn has(&mut self, id: &'static str) -> bool {
        self.place(id).is_some()
    }

    pub fn press(&mut self, id: &'static str) {
        let place = self.place(id);
        let place = place.unwrap_or_else(|| panic!("{id} is not in the window"));
        self.cx.simulate_click(place.center(), Modifiers::none());
    }

    pub fn right_click(&mut self, id: &'static str) {
        let place = self.place(id);
        let at = place.unwrap_or_else(|| panic!("{id} is not in the window"));
        let (at, none) = (at.center(), Modifiers::none());
        self.cx.simulate_mouse_down(at, MouseButton::Right, none);
        self.cx.simulate_mouse_up(at, MouseButton::Right, none);
    }

    /// Presses and releases keys, as in "tab enter".
    pub fn keys(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            let keystroke = Keystroke::parse(key).unwrap();
            self.cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
    }
}
