//! Tells Discord on this computer what is played with Stretched X.
//!
//! Discord listens on a local socket or pipe. Every program that connects gets an entry of its own,
//! so the game's entry stays, whether Discord found the game itself or the game connected too.

use std::{
    io::{self, Read, Write},
    rc::Rc,
    sync::{
        Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use interprocess::local_socket::{Name, Stream, prelude::*};
use serde_json::{Value, json};

use super::{steam::SteamDiscovery, steam_icon::cover_address};
use crate::words::Presence;

/// The number of the application that Stretched X is in Discord's developer portal. Its name there
/// is the title people see. It is no secret.
const APPLICATION: &str = "1586507769228300341";

/// What stands beside a game without a picture of its own. Discord would show a question mark.
/// Discord loads it, and not this program.
const OUR_ICON: &str = "https://raw.githubusercontent.com/jamezrin/StretchedX/main/assets/icon.png";

/// Discord counts from 0 when several of its programs run.
const PLACES: u8 = 10;
/// Discord takes five changes in twenty seconds. Going in and out of a game's window can be faster.
const BETWEEN_CHANGES: Duration = Duration::from_secs(4);
/// How often to look, while a game is on, whether Discord was started or restarted.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
/// How long Discord may take to answer, where sockets have a limit.
const PATIENCE: Duration = Duration::from_secs(5);
/// Far more than any answer needs.
const LONGEST_ANSWER: u32 = 1 << 20;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// Shows people on Discord what is played, or nothing any more.
pub type ShowOnDiscord = Rc<dyn Fn(Option<Presence>)>;

/// Finds the address of a Steam game's picture. This takes a moment.
pub type FindCover = fn(u32) -> Option<String>;

/// Tells Discord as Stretched X.
pub fn for_this_program() -> ShowOnDiscord {
    let discord = Discord::new(APPLICATION, places, |app_id| {
        cover_address(&SteamDiscovery::standard_roots(), app_id)
    });
    Rc::new(move |presence| discord.show(presence))
}

pub struct Discord {
    application: &'static str,
    places: fn() -> Vec<Name<'static>>,
    find_cover: FindCover,
    /// The thread that talks to Discord. There is none until there is something to say.
    thread: Mutex<Option<Sender<Option<Presence>>>>,
}

impl Discord {
    /// `places` is where Discord may listen.
    pub fn new(
        application: &'static str,
        places: fn() -> Vec<Name<'static>>,
        find_cover: FindCover,
    ) -> Self {
        Self {
            application,
            places,
            find_cover,
            thread: Mutex::new(None),
        }
    }

    /// Returns at once. What Discord does with it is only logged, because nobody can play worse
    /// for it.
    pub fn show(&self, presence: Option<Presence>) {
        let mut thread = self.thread.lock().unwrap();
        if thread.is_none() && presence.is_none() {
            return;
        }
        let sender = thread.get_or_insert_with(|| {
            let (sender, wanted) = mpsc::channel();
            let (application, places, find_cover) =
                (self.application, self.places, self.find_cover);
            thread::spawn(move || keep_showing(application, places, find_cover, &wanted));
            sender
        });
        let _ = sender.send(presence);
    }
}

fn keep_showing(
    application: &str,
    places: fn() -> Vec<Name<'static>>,
    find_cover: FindCover,
    changes: &Receiver<Option<Presence>>,
) {
    let mut wanted: Option<Presence> = None;
    let mut picture: Option<(u32, String)> = None;
    let mut connection: Option<Connection> = None;
    loop {
        // Without a game there is nothing to look after, so this sleeps until the next one.
        let change = if wanted.is_some() {
            changes.recv_timeout(LOOK_AGAIN)
        } else {
            changes.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match change {
            Ok(change) => wanted = change,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Only the newest counts.
        while let Ok(change) = changes.try_recv() {
            wanted = change;
        }
        let Some(presence) = &wanted else {
            // Discord removes the entry of a program that hangs up.
            connection = None;
            continue;
        };
        // Looking once for each game is enough, and not again whenever its window comes to the front.
        if picture.as_ref().map(|(id, _)| *id) != presence.steam_app_id {
            picture = presence.steam_app_id.map(|id| {
                let address = find_cover(id).unwrap_or_else(|| OUR_ICON.to_owned());
                (id, address)
            });
        }
        let picture = picture.as_ref().map_or(OUR_ICON, |(_, address)| address);
        // Saying the same again changes nothing, and shows whether Discord is still there.
        let told = match connection.take() {
            Some(connection) => connection.tell(presence, picture),
            None => Err(io::ErrorKind::NotConnected.into()),
        }
        .or_else(|_| Connection::open(application, &places())?.tell(presence, picture));
        match told {
            Ok(open) => connection = Some(open),
            // Most often Discord is just not running.
            Err(error) => tracing::debug!(%error, "Discord was not told about the game"),
        }
        thread::sleep(BETWEEN_CHANGES);
    }
}

struct Connection {
    stream: Stream,
    said: u64,
}

impl Connection {
    fn open(application: &str, places: &[Name<'static>]) -> io::Result<Self> {
        let mut problem = io::ErrorKind::NotFound.into();
        for place in places {
            match Stream::connect(place.clone()) {
                Ok(stream) => {
                    // Not possible for pipes on Windows, where only this thread would wait.
                    let _ = stream.set_recv_timeout(Some(PATIENCE));
                    let _ = stream.set_send_timeout(Some(PATIENCE));
                    let mut connection = Self { stream, said: 0 };
                    connection.send(HANDSHAKE, &json!({ "v": 1, "client_id": application }))?;
                    connection.answer(|answer| answer["evt"] == "READY")?;
                    return Ok(connection);
                }
                Err(error) => problem = error,
            }
        }
        Err(problem)
    }

    fn tell(mut self, presence: &Presence, picture: &str) -> io::Result<Self> {
        self.said += 1;
        let nonce = self.said.to_string();
        let message = json!({
            "cmd": "SET_ACTIVITY",
            "nonce": nonce,
            "args": {
                // Our own, and not that of the game, whose entry has to stay.
                "pid": std::process::id(),
                "activity": {
                    "type": 0,
                    "details": presence.details,
                    "state": presence.state,
                    "assets": { "large_image": picture },
                    // The list of friends then says the details instead of just "Stretched X".
                    "status_display_type": 2,
                },
            },
        });
        self.send(FRAME, &message)?;
        self.answer(|answer| answer["nonce"] == nonce)?;
        Ok(self)
    }

    fn send(&mut self, kind: u32, message: &Value) -> io::Result<()> {
        self.write(kind, message.to_string().as_bytes())
    }

    /// In one go, because Discord on Windows takes every write for a whole message.
    fn write(&mut self, kind: u32, message: &[u8]) -> io::Result<()> {
        let length = u32::try_from(message.len()).map_err(io::Error::other)?;
        let mut frame = Vec::with_capacity(message.len() + 8);
        frame.extend(kind.to_le_bytes());
        frame.extend(length.to_le_bytes());
        frame.extend(message);
        self.stream.write_all(&frame)
    }

    /// Waits for the answer that is `the_one`.
    fn answer(&mut self, the_one: impl Fn(&Value) -> bool) -> io::Result<()> {
        loop {
            let mut number = [0; 4];
            self.stream.read_exact(&mut number)?;
            let kind = u32::from_le_bytes(number);
            self.stream.read_exact(&mut number)?;
            let length = u32::from_le_bytes(number);
            if length > LONGEST_ANSWER {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut message = vec![0; length as usize];
            self.stream.read_exact(&mut message)?;
            match kind {
                PING => self.write(PONG, &message)?,
                CLOSE => return Err(refused(&serde_json::from_slice(&message)?)),
                FRAME => {
                    let message: Value = serde_json::from_slice(&message)?;
                    if message["evt"] == "ERROR" {
                        return Err(refused(&message["data"]));
                    }
                    if the_one(&message) {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
}

/// Only the reason: the whole answer can have the name of the game in it.
fn refused(reason: &Value) -> io::Error {
    io::Error::other(format!(
        "refused with {}: {}",
        reason["code"], reason["message"]
    ))
}

#[cfg(windows)]
fn places() -> Vec<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    (0..PLACES)
        .filter_map(|number| {
            let name = format!("discord-ipc-{number}");
            name.to_ns_name::<GenericNamespaced>().ok()
        })
        .collect()
}

/// Only in the folder that belongs to this user. In `/tmp`, anyone could pretend to be Discord.
#[cfg(not(windows))]
fn places() -> Vec<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    /// Flatpak and Snap keep it in a folder of their own.
    const FOLDERS: [&str; 5] = [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
        "snap.discord",
    ];
    let Some(runtime) = dirs::runtime_dir() else {
        return Vec::new();
    };
    FOLDERS
        .iter()
        .flat_map(|folder| {
            let folder = runtime.join(folder);
            (0..PLACES).map(move |number| folder.join(format!("discord-ipc-{number}")))
        })
        .filter_map(|path| path.to_fs_name::<GenericFilePath>().ok())
        .collect()
}
