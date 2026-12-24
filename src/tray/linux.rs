use super::{State, face};
use crate::hotkeys::Command;
use ashpd::zbus::{self, Connection, ObjectPath, OwnedVariant, Variant, connection::Builder, fdo, object_server::SignalEmitter};
use eframe::egui;
use futures_util::{StreamExt, stream};
use std::collections::HashMap;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_AT: &str = "/StatusNotifierWatcher";

type Props = HashMap<&'static str, Variant<'static>>;
type Pixels = Vec<(i32, i32, Vec<u8>)>;

struct Shared {
    tx: Sender<Command>,
    ctx: egui::Context,
    state: Mutex<State>,
    there: AtomicBool,
    version: AtomicU32,
}

impl Shared {
    fn state(&self) -> State {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, command: Command) {
        let _ = self.tx.send(command);
        self.ctx.request_repaint();
    }

    fn set_there(&self, there: bool) {
        self.there.store(there, Ordering::Relaxed);
        self.ctx.request_repaint();
    }
}

struct Item {
    shared: Arc<Shared>,
    token: Option<String>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem", crate = "ashpd::zbus")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &'static str {
        "mimiclip"
    }

    #[zbus(property)]
    fn title(&self) -> &'static str {
        "MimiClip"
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixels {
        let on = self.shared.state() == State::On;
        let one = |size: u32| {
            let argb = face(size, on).pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            (size as i32, size as i32, argb)
        };
        vec![one(22), one(32), one(48)]
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (&'static str, Pixels, &'static str, &'static str) {
        ("", vec![], self.shared.state().tip(), "")
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU)
    }

    fn provide_xdg_activation_token(&mut self, token: String) {
        self.token = Some(token).filter(|t| !t.is_empty());
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.shared.run(Command::Show(self.token.take()));
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Menu(Arc<Shared>);

impl Menu {
    fn props(&self, id: i32) -> Option<Props> {
        if id == 0 {
            return Some(HashMap::from([("children-display", Variant::from("submenu"))]));
        }
        let at = usize::try_from(id).ok()?.checked_sub(1)?;
        Some(match self.0.state().menu().get(at)? {
            Some((label, on, _)) => HashMap::from([("label", Variant::from(*label)), ("enabled", Variant::from(*on))]),
            None => HashMap::from([("type", Variant::from("separator"))]),
        })
    }

    fn ids(&self) -> std::ops::RangeInclusive<i32> {
        1..=self.0.state().menu().len() as i32
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu", crate = "ashpd::zbus")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &'static str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        vec![]
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, (i32, Props, Vec<Variant<'static>>)) {
        let one = |id: i32| Some(Variant::new((id, self.props(id)?, Vec::<Variant<'static>>::new())));
        let inside = if parent == 0 { self.ids().filter_map(one).collect() } else { vec![] };
        (self.0.version.load(Ordering::Relaxed), (parent, self.props(parent).unwrap_or_default(), inside))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Props)> {
        let ids = if ids.is_empty() { self.ids().collect() } else { ids };
        ids.into_iter().filter_map(|id| Some((id, self.props(id)?))).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<Variant<'static>> {
        let missing = || fdo::Error::InvalidArgs("There's no such entry".into());
        self.props(id).and_then(|mut p| p.remove(name)).ok_or_else(missing)
    }

    fn event(&self, id: i32, kind: &str, _data: Variant<'_>, _at: u32) {
        if kind == "clicked"
            && let Some(command) = usize::try_from(id).ok().and_then(|id| self.0.state().picked(id))
        {
            self.0.run(command);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        for (id, kind, _, at) in events {
            self.event(id, &kind, Variant::from(0), at);
        }
        vec![]
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    #[zbus(out_args("updates_needed", "id_errors"))]
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (vec![], vec![])
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

async fn has_host(bus: &Connection) -> zbus::Result<bool> {
    let ask = (WATCHER, "IsStatusNotifierHostRegistered");
    let reply = bus.call_method(Some(WATCHER), WATCHER_AT, Some("org.freedesktop.DBus.Properties"), "Get", &ask).await?;
    let value: OwnedVariant = reply.body().deserialize()?;
    bool::try_from(value)
}

async fn join(bus: &Connection, name: &str) -> zbus::Result<bool> {
    bus.call_method(Some(WATCHER), WATCHER_AT, Some(WATCHER), "RegisterStatusNotifierItem", &(name,)).await?;
    has_host(bus).await
}

enum News {
    Watcher,
    Host,
    State,
    Gone,
}

async fn serve(to: Builder<'static>, shared: &Arc<Shared>, told: UnboundedReceiver<()>) -> zbus::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(1);
    let name = format!("org.kde.StatusNotifierItem-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let bus = to
        .serve_at(ITEM, Item { shared: shared.clone(), token: None })
        .serve_at(MENU, Menu(shared.clone()))
        .name(name.clone())
        .build()
        .await?;
    let dbus = fdo::DBusProxy::new(&bus).await?;
    let watcher = zbus::Proxy::new(&bus, WATCHER, WATCHER_AT, WATCHER).await?;
    let moved = dbus.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await?.map(|_| News::Watcher);
    let hosts = watcher.receive_signal("StatusNotifierHostRegistered").await?.map(|_| News::Host);
    let told = stream::unfold(told, async |mut told| Some((told.recv().await.map(|()| News::State)?, told)));
    let gone = || stream::iter([News::Gone]);
    let mut news = pin!(stream::select(stream::select(moved.chain(gone()), hosts), told.chain(gone())));
    shared.set_there(join(&bus, &name).await.unwrap_or(false));
    while let Some(what) = news.next().await {
        match what {
            News::Watcher => shared.set_there(join(&bus, &name).await.unwrap_or(false)),
            News::Host => shared.set_there(has_host(&bus).await.unwrap_or(false)),
            News::State => _ = tell(&bus, shared).await,
            News::Gone => break,
        }
    }
    bus.close().await
}

async fn tell(bus: &Connection, shared: &Shared) -> zbus::Result<()> {
    let objects = bus.object_server();
    let item = objects.interface::<_, Item>(ITEM).await?;
    Item::new_icon(item.signal_emitter()).await?;
    Item::new_tool_tip(item.signal_emitter()).await?;
    let menu = objects.interface::<_, Menu>(MENU).await?;
    let version = shared.version.fetch_add(1, Ordering::Relaxed) + 1;
    Menu::layout_updated(menu.signal_emitter(), version, 0).await
}

pub struct Tray {
    shared: Arc<Shared>,
    tell: UnboundedSender<()>,
}

impl Tray {
    pub fn start(tx: Sender<Command>, ctx: egui::Context) -> Tray {
        Tray::on(Builder::session(), tx, ctx)
    }

    fn on(bus: Builder<'static>, tx: Sender<Command>, ctx: egui::Context) -> Tray {
        let shared = Arc::new(Shared { tx, ctx, state: Default::default(), there: AtomicBool::new(false), version: AtomicU32::new(1) });
        let (tell, told) = unbounded_channel();
        let ours = shared.clone();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            if let Err(e) = rt.block_on(serve(bus, &ours, told))
                && crate::recorder::debug()
            {
                eprintln!("[tray] {e}");
            }
            ours.set_there(false);
        });
        Tray { shared, tell }
    }

    pub fn say(&self, state: State) {
        if std::mem::replace(&mut *self.shared.state.lock().unwrap_or_else(PoisonError::into_inner), state) != state {
            let _ = self.tell.send(());
        }
    }

    pub fn there(&self) -> bool {
        self.shared.there.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command as Run, Stdio};
    use std::time::{Duration, Instant};

    const MENU_KIND: &str = "com.canonical.dbusmenu";

    struct Watcher(Sender<String>);

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher", crate = "ashpd::zbus")]
    impl Watcher {
        fn register_status_notifier_item(&self, service: String) {
            let _ = self.0.send(service);
        }

        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            true
        }
    }

    fn soon(what: &str, mut is: impl FnMut() -> bool) {
        let start = Instant::now();
        while !is() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_desktop_can_show_it_and_use_its_menu() {
        let dir = std::env::temp_dir().join(format!("mimiclip-tray-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let place = format!("unix:path={}", dir.join("bus").display());
        let started =
            Run::new("dbus-daemon").args(["--session", "--nofork", "--print-address", "--address", &place]).stdout(Stdio::piped()).spawn();
        let Ok(mut daemon) = started else { return };
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
        let bus = || Builder::address(place.as_str());
        let (tx, commands) = std::sync::mpsc::channel();
        let tray = Tray::on(bus(), tx, egui::Context::default());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!tray.there(), "nothing shows icons yet");

        let run = || tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (seen, items) = std::sync::mpsc::channel();
        let desktop = bus().serve_at(WATCHER_AT, Watcher(seen)).name(WATCHER);
        std::thread::spawn(move || run().block_on(async { desktop.build().await.unwrap().closed().await }));
        let item = items.recv_timeout(Duration::from_secs(10)).expect("it joins a tray that starts later");
        soon("the icon counts as shown", || tray.there());

        let rt = run();
        let asker = rt.block_on(bus().build()).unwrap();
        let labels = || {
            let ask = (0, -1, Vec::<String>::new());
            let reply = rt.block_on(asker.call_method(Some(item.as_str()), MENU, Some(MENU_KIND), "GetLayout", &ask)).unwrap();
            format!("{:?}", reply.body().deserialize::<(u32, (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>))>().unwrap())
        };
        assert!(labels().contains("Start the replay buffer"));
        tray.say(State::On);
        assert!(labels().contains("Stop the replay buffer"));

        let click = |id: i32| {
            let event = (id, "clicked", Variant::from(0), 0u32);
            rt.block_on(asker.call_method(Some(item.as_str()), MENU, Some(MENU_KIND), "Event", &event)).unwrap();
            commands.try_recv().ok()
        };
        assert!(matches!(click(3), Some(Command::Save)));
        assert!(click(2).is_none(), "a line in the menu does nothing");

        let kind = Some("org.kde.StatusNotifierItem");
        rt.block_on(asker.call_method(Some(item.as_str()), ITEM, kind, "ProvideXdgActivationToken", &("abc",))).unwrap();
        rt.block_on(asker.call_method(Some(item.as_str()), ITEM, kind, "Activate", &(1, 1))).unwrap();
        assert!(matches!(commands.try_recv(), Ok(Command::Show(Some(t))) if t == "abc"));

        drop(tray);
        let dbus = rt.block_on(fdo::DBusProxy::new(&asker)).unwrap();
        soon("the icon goes away", || !rt.block_on(dbus.name_has_owner(item.as_str().try_into().unwrap())).unwrap());
        let _ = daemon.kill();
        let _ = daemon.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
