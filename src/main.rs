#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ac2;
mod apps;
mod art;
mod controller;
mod display;
mod game;
mod menu;
mod pointer;
mod process;
mod rdr;
mod settings;
mod sidebar;
mod startup;
mod steam;
mod steam_game;
mod topology;
mod tray;
mod tv_window;
mod ui_sound;
mod update;
mod voice;
mod wifi;
mod xbox;

use controller::{Command as PadCommand, Event as PadEvent};
use display::Display;
use game::RunningGame;
use serde::Deserialize;
use serde_json::json;
use settings::{Category, Game, Settings};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    error::Error,
    ffi::OsStr,
    io,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{EventLoopBuilderExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Window, WindowBuilder, WindowId},
};
use url::Url;
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowW, MSG, PostMessageW, RegisterWindowMessageW, SetForegroundWindow, SetTimer,
            WM_TIMER,
        },
    },
    core::w,
};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, http::Response};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const CONTROLLER_POLL_INTERVAL: Duration = Duration::from_millis(250);
const CONTROLLER_TIMER: usize = 0x5043;
const DISCONNECT_DELAY: Duration = Duration::from_millis(1100);
const TOOLBAR_HEIGHT: f64 = 70.0;
const CENTER_URL: &str = "https://pcstation.local/center";
const TV_URL: &str = "https://pcstation.local/tv";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum CenterCommand {
    Mounted,
    Update {
        request: update::Request,
    },
    TestRumble,
    Ready,
    Refresh,
    Cover {
        index: Option<usize>,
        app: Option<String>,
        image: Option<String>,
    },
    Wallpaper {
        image: String,
    },
    Select {
        id: String,
    },
    SetController {
        enabled: bool,
    },
    SetAutostart {
        enabled: bool,
    },
    Show,
    Dark,
    Hide,
    Add {
        name: String,
        executable: String,
        arguments: Vec<String>,
        category: Category,
    },
    SetXbox {
        index: usize,
        enabled: Option<bool>,
    },
    SetPrimaryTv {
        index: usize,
        enabled: Option<bool>,
    },
    SetCategory {
        index: Option<usize>,
        app: Option<String>,
        category: Category,
    },
    Remove {
        index: usize,
    },
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum TvCommand {
    Update {
        request: update::Request,
    },
    CloseTile {
        index: usize,
        name: String,
    },
    Panel {
        request: sidebar::Request,
    },
    Cover {
        index: Option<usize>,
        app: Option<String>,
        image: Option<String>,
    },
    Wallpaper {
        image: String,
    },
    Ready,
    Play {
        index: usize,
    },
    Desktop {
        index: usize,
    },
    Browser {
        shortcut: Option<usize>,
    },
    Music {
        key: String,
    },
    Navigate {
        address: String,
    },
    Voice {
        id: u64,
        operation: String,
    },
    Keyboard {
        open: bool,
        #[serde(default)]
        search: bool,
    },
    Page {
        key: String,
    },
    Back,
    GooglePrompt,
    Google {
        choice: GoogleChoice,
    },
    Sound {
        cue: ui_sound::Cue,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum GoogleChoice {
    SignIn,
    WindowsBrowser,
    Later,
}

const GOOGLE_SIGN_IN: &str =
    "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fwww.google.com%2F";
const MUSIC_TAB: BrowserTab = BrowserTab::Shortcut(1);
const MUSIC_WIDTH: f64 = 0.68;
const WEB_SHORTCUTS: &[(&str, &str)] = &[
    ("YouTube", "https://www.youtube.com/"),
    ("YouTube Music", "https://music.youtube.com/"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
enum BrowserTab {
    #[default]
    Browser,
    Shortcut(usize),
}

enum Action {
    Update(update::Message),
    MusicState(WindowId, serde_json::Value),
    RumbleTestDone(bool),
    Voice(u64, serde_json::Value),
    PanelResult(String, serde_json::Value),
    Center(CenterCommand),
    Tv(TvCommand),
    Pad(PadEvent),
    WakeDisplay,
    TvPlacementLost,
    PollController,
    ShowCenter,
    Wifi(String),
    Location(WindowId, BrowserTab, String),
    EditField(WindowId, BrowserTab),
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Launcher,
    Dark,
    Browser,
    Steam,
    Game,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Hidden => "Лаунчер закрыт",
            Self::Launcher => "Лаунчер на ТВ",
            Self::Dark => "Чёрный экран",
            Self::Browser => "Браузер на ТВ",
            Self::Steam => "Steam Big Picture на ТВ",
            Self::Game => "Игра запущена",
        }
    }
}

struct Tv {
    placement: tv_window::TvWindow,
    browsers: HashMap<BrowserTab, WebView>,
    active_tab: BrowserTab,
    music_site: bool,
    music_video: bool,
    pending_track: Option<(String, Instant)>,
    keyboard: bool,
    google_prompt: bool,
    google_offer_shown: bool,
    cursor: Option<(i32, i32)>,
    ui: WebView,
    window: Window,
    display: String,
}

impl Tv {
    fn active_browser(&self) -> Option<&WebView> {
        self.browsers.get(&self.active_tab)
    }

    fn select_browser(
        &mut self,
        context: &mut WebContext,
        proxy: &EventLoopProxy<Action>,
        tab: BrowserTab,
        initial_url: Option<&str>,
    ) -> Result {
        self.keyboard = false;
        self.cursor = None;
        self.music_site = false;
        self.music_video = false;
        self.active_tab = tab;
        let bounds = self.browser_bounds();
        if let std::collections::hash_map::Entry::Vacant(slot) = self.browsers.entry(tab) {
            let proxy = proxy.clone();
            let edit = proxy.clone();
            let window = self.window.id();
            let mut builder = WebViewBuilder::new_with_web_context(context);
            if tab == MUSIC_TAB {
                builder = builder
                    .with_initialization_script(include_str!("../frontend/dist/music-volume.js"));
            }
            slot.insert(
                builder
                    .with_url(initial_url.unwrap_or("about:blank"))
                    .with_ipc_handler(move |req| {
                        if req.body() == "edit" && http_url(&req.uri().to_string()) {
                            let _ = edit.send_event(Action::EditField(window, tab));
                        }
                    })
                    .with_initialization_script(include_str!("../frontend/dist/pointer.js"))
                    .with_background_color((9, 14, 25, 255))
                    .with_on_page_load_handler(move |_, url| {
                        if http_url(&url) {
                            let _ = proxy.send_event(Action::Location(window, tab, url));
                        }
                    })
                    .with_visible(false)
                    .with_bounds(bounds)
                    .with_navigation_handler(|address| {
                        address == "about:blank" || http_url(&address)
                    })
                    .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                    .build_as_child(&self.window)?,
            );
        }
        Ok(())
    }

    fn show(&self, mode: Mode, focus: bool) -> Result {
        self.placement.set_backdrop(mode == Mode::Game);
        for (tab, browser) in &self.browsers {
            browser.set_visible(
                mode == Mode::Browser
                    && *tab == self.active_tab
                    && !self.google_prompt
                    && !(self.keyboard && browser.url().is_ok_and(|url| url == "about:blank")),
            )?;
        }
        if mode == Mode::Game {
            if !self.placement.is_visible_on_tv() {
                self.placement.show(true)?;
            }
        } else if matches!(mode, Mode::Launcher | Mode::Dark | Mode::Browser) {
            // Keep the TV surface above ordinary desktop windows without activating it.
            self.placement.show(true)?;
        } else {
            self.placement.hide();
        }
        if focus && matches!(mode, Mode::Launcher | Mode::Browser) {
            unsafe { SetForegroundWindow(self.window.hwnd() as _) };
            self.ui.focus()?;
        }
        Ok(())
    }

    fn browser_bounds(&self) -> Rect {
        let size = self.window.inner_size();
        let music = self.active_tab == MUSIC_TAB;
        let top = if music {
            0
        } else {
            (TOOLBAR_HEIGHT * self.window.scale_factor()).round() as u32
        };
        // A hidden WebView can defer playback until it becomes visible. Keep the
        // music surface rendering, clipped by its parent until the video is ready.
        let left = if music && !self.music_site && !self.music_video {
            -(size.width as i32)
        } else {
            0
        };
        Rect {
            position: PhysicalPosition::new(left, top as i32).into(),
            size: PhysicalSize::new(
                if music {
                    (size.width as f64 * MUSIC_WIDTH).round() as u32
                } else {
                    size.width
                },
                size.height
                    .saturating_sub(top)
                    .saturating_sub(if self.keyboard {
                        (size.height as f64 * 0.46).ceil() as u32
                    } else {
                        0
                    })
                    .max(1),
            )
            .into(),
        }
    }
}

struct App {
    updater: update::Updater,
    testing_rumble: bool,
    output_device: Option<(usize, bool)>,
    xbox: Option<xbox::Pad>,
    driver_ready: bool,
    voice: Option<(u64, std::sync::mpsc::Sender<()>)>,
    steam: Option<steam::Session>,
    parked: Vec<RunningGame>,
    parked_apps: HashMap<&'static str, apps::Session>,
    parked_steam: Option<steam::Session>,
    desktop: Option<apps::Session>,
    programs: Vec<(&'static str, std::path::PathBuf)>,
    tv: Option<Tv>,
    center_ui: WebView,
    wifi: String,
    center: Window,
    browser_context: WebContext,
    local_context: WebContext,
    proxy: EventLoopProxy<Action>,
    settings: Settings,
    mode: Mode,
    intro_id: u32,
    running_game: Option<RunningGame>,
    next_poll: Instant,
    controller_connected: bool,
    controller_error: bool,
    disconnect_at: Option<Instant>,
    resume_mode: Option<Mode>,
    wake_retry: Option<(Instant, u8)>,
    status: String,
    autostart: bool,
}

impl App {
    fn new(
        target: &EventLoopWindowTarget<Action>,
        proxy: EventLoopProxy<Action>,
        background: bool,
    ) -> Result<Self> {
        let settings = settings::load()?;
        let directory = settings::directory()?;
        std::fs::create_dir_all(&directory)?;
        let mut recovery = String::new();
        if directory.join("ac2-display.json").exists()
            && apps::find(&ac2::tv_exe()?).is_null()
            && !settings
                .games
                .iter()
                .any(|g| ac2::matches(&g.executable) && !apps::find(&g.executable).is_null())
            && let Err(e) = ac2::restore()
        {
            recovery = format!("Не удалось вернуть параметры экрана AC II: {e}");
        }
        if directory.join("rdr-display.json").exists()
            && !settings
                .games
                .iter()
                .any(|g| !apps::find(&g.executable.with_file_name("RDR2.exe")).is_null())
            && let Err(e) = rdr::restore()
        {
            recovery = format!("Не удалось вернуть параметры экрана RDR2: {e}");
        }
        let mut local_context = WebContext::new(Some(directory.join("interface")));
        let browser_context = WebContext::new(Some(directory.join("browser")));
        let center = WindowBuilder::new()
            .with_title("PCstation")
            .with_visible(!background)
            .with_inner_size(LogicalSize::new(800, 700))
            .with_min_inner_size(LogicalSize::new(470, 450))
            .with_background_color((16, 21, 28, 255))
            .build(target)?;
        let event_proxy = proxy.clone();
        let center_ui = local_ui(
            &mut local_context,
            "center",
            CENTER_URL,
            include_str!("../frontend/dist/center.html"),
        )
        .with_ipc_handler(move |request| {
            if request.uri() == CENTER_URL
                && let Ok(command) = serde_json::from_str(request.body())
            {
                let _ = event_proxy.send_event(Action::Center(command));
            }
        })
        .build(&center)?;
        let network = proxy.clone();
        std::thread::spawn(move || {
            loop {
                if network.send_event(Action::Wifi(wifi::status())).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(15));
            }
        });
        Ok(Self {
            updater: update::Updater::new(),
            testing_rumble: false,
            output_device: None,
            xbox: None,
            driver_ready: vigem_client::Client::connect().is_ok(),
            voice: None,
            wifi: String::new(),
            steam: None,
            parked: Vec::new(),
            parked_apps: HashMap::new(),
            parked_steam: None,
            desktop: None,
            programs: apps::installed(),
            tv: None,
            center_ui,
            center,
            browser_context,
            local_context,
            proxy,
            settings,
            mode: Mode::Hidden,
            intro_id: 0,
            running_game: None,
            next_poll: Instant::now(),
            controller_connected: false,
            controller_error: false,
            disconnect_at: None,
            resume_mode: None,
            wake_retry: None,
            status: recovery,
            autostart: startup::enabled().unwrap_or(false),
        })
    }

    fn ensure_tv(
        &mut self,
        display: &Display,
        physical_target: &str,
        target: &EventLoopWindowTarget<Action>,
    ) -> Result {
        if let Some(tv) = &mut self.tv {
            tv.placement.assign(display, physical_target);
            tv.display.clone_from(&display.id);
            return Ok(());
        }
        let window = WindowBuilder::new()
            .with_title("PCstation · ТВ")
            .with_visible(false)
            .with_focused(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_minimizable(false)
            .with_maximizable(false)
            .with_skip_taskbar(true)
            .with_background_color((0, 0, 0, 255))
            .with_position(display.handle.position())
            .with_inner_size(display.handle.size())
            .build(target)?;
        let placement = tv_window::TvWindow::new(window.hwnd() as _, self.proxy.clone())?;
        placement.assign(display, physical_target);
        let proxy = self.proxy.clone();
        let ui = local_ui(
            &mut self.local_context,
            "tv",
            TV_URL,
            include_str!("../frontend/dist/tv.html"),
        )
        .with_ipc_handler(move |request| {
            if request.uri() == TV_URL
                && let Ok(command) = serde_json::from_str(request.body())
            {
                let _ = proxy.send_event(Action::Tv(command));
            }
        })
        .with_focused(false)
        .build(&window)?;
        self.tv = Some(Tv {
            placement,
            browsers: HashMap::new(),
            active_tab: BrowserTab::default(),
            music_site: false,
            music_video: false,
            pending_track: None,
            keyboard: false,
            google_prompt: false,
            google_offer_shown: false,
            cursor: None,
            ui,
            window,
            display: display.id.clone(),
        });
        Ok(())
    }

    fn set_mode(&mut self, mode: Mode) -> Result {
        self.present(mode, true)
    }

    fn present(&mut self, mode: Mode, focus: bool) -> Result {
        if self.mode == Mode::Browser
            && mode != Mode::Browser
            && let Some(tv) = &self.tv
            && matches!(tv.active_tab, BrowserTab::Shortcut(_))
            && tv.active_tab != MUSIC_TAB
            && let Some(view) = tv.active_browser()
        {
            let _ = view.evaluate_script(
                "document.querySelectorAll('video,audio').forEach(media => media.pause())",
            );
        }
        if self.mode == Mode::Game
            && mode != Mode::Game
            && let Some(game) = &mut self.running_game
        {
            game.clear_layer();
        }
        if mode != Mode::Steam
            && let Some(s) = self.steam.take()
        {
            s.minimize();
            self.parked_steam = Some(s).filter(steam::Session::can_resume);
        }
        if mode == Mode::Launcher
            && self.running_game.as_ref().is_some_and(|game| {
                (focus && game.is_application()) || (game.launcher && self.desktop.is_some())
            })
            && let Some(mut game) = self.running_game.take()
        {
            game.clear_layer();
            self.parked.push(game);
            self.status.clear();
        }
        if let Some(session) = self.desktop.take()
            && mode == Mode::Launcher
            && session.name != "VODKA"
            && let Some(tv) = &self.tv
            && let Ok(bounds) = tv.placement.checked_bounds()
            && (session.minimized() || session.minimize_on_tv(bounds))
        {
            self.parked_apps.insert(session.name, session);
        }
        if matches!(self.mode, Mode::Hidden | Mode::Dark)
            && mode == Mode::Launcher
            && self.running_game.is_none()
        {
            self.intro_id = self.intro_id.wrapping_add(1);
        }
        if mode != Mode::Browser {
            self.voice = None;
        }
        self.mode = mode;
        self.update_ui();
        if let Some(tv) = &self.tv
            && let Err(error) = tv.show(mode, focus)
        {
            tv.placement.hide();
            self.mode = Mode::Hidden;
            return Err(error);
        }
        Ok(())
    }

    fn show_on_display(&mut self, mode: Mode, target: &EventLoopWindowTarget<Action>) -> Result {
        if self.settings.controller_enabled && !self.controller_connected {
            return Err("Включи DualSense, чтобы подключить телевизор.".into());
        }
        let physical_target = self
            .tv_path()?
            .ok_or("Выбери телевизор в центре управления.")?;
        let source = topology::active_source(&physical_target)?;
        let displays = display::connected(&self.center);
        let current = displays
            .iter()
            .find(|screen| !screen.primary && Some(&screen.id) == source.as_ref())
            .ok_or("Выбранный дисплей недоступен. Выбери активный экран и повтори.")?;
        self.ensure_tv(current, &physical_target, target)?;
        self.set_mode(mode)
    }

    fn app_names(&self) -> impl Iterator<Item = &str> {
        std::iter::once("Браузер")
            .chain(self.programs.iter().map(|p| p.0))
            .chain(WEB_SHORTCUTS.iter().map(|p| p.0))
    }

    fn app_category(&self, name: &str) -> Category {
        self.settings
            .app_categories
            .get(name)
            .copied()
            .unwrap_or(Category::Application)
    }

    fn refresh_parked(&mut self) {
        let count = self.parked.len() + self.parked_apps.len();
        self.parked.retain(RunningGame::can_resume);
        self.parked_apps.retain(|_, session| session.can_resume());
        let removed_steam = self.parked_steam.take_if(|s| !s.can_resume()).is_some();
        if removed_steam || count != self.parked.len() + self.parked_apps.len() {
            self.update_ui();
        }
    }

    fn running_tiles(&self, tv: &Tv) -> Vec<bool> {
        // Same order as library() before grouping tiles into rows.
        let mut flags: Vec<_> = self
            .settings
            .games
            .iter()
            .map(|game| {
                self.running_game
                    .iter()
                    .chain(&self.parked)
                    .any(|s| s.matches_tile(game))
                    || self
                        .steam
                        .iter()
                        .chain(&self.parked_steam)
                        .any(|s| s.matches_tile(game))
            })
            .collect();
        flags.push(tv.browsers.contains_key(&BrowserTab::Browser));
        flags.extend(self.programs.iter().map(|(name, _)| {
            self.parked_apps.contains_key(name)
                || self
                    .desktop
                    .as_ref()
                    .is_some_and(|s| s.name == *name && s.ready())
        }));
        flags.extend(
            (0..WEB_SHORTCUTS.len()).map(|i| tv.browsers.contains_key(&BrowserTab::Shortcut(i))),
        );
        flags
    }

    fn update_blocked(&self) -> bool {
        self.running_game.is_some()
            || self.steam.is_some()
            || self.desktop.is_some()
            || !self.parked.is_empty()
            || self.testing_rumble
            || self.mode == Mode::Browser
    }
    fn update_ui(&self) {
        let active = display::connected(&self.center);
        let selected = display::selected(&active, self.settings.display.as_deref())
            .filter(|screen| !screen.primary);
        let mut displays: Vec<_> = active
            .iter()
            .filter(|screen| !screen.primary)
            .map(|screen| json!({"id": screen.id, "label": screen.label}))
            .collect();
        let detached = selected.is_none() && self.settings.tv_path.is_some();
        if detached && let Some(id) = &self.settings.display {
            displays.push(json!({"id": id, "label": "Телевизор · вне рабочего стола"}));
        }
        let _ = self.center_ui.evaluate_script(&format!(
            "window.setState?.({})",
            json!({
                "displays": displays,
                "selected": selected.map(|display| &display.id).or(self.settings.display.as_ref().filter(|_| detached)),
                "display_missing": selected.is_none() && !detached && self.settings.display.is_some(),
                "screen_active": selected.is_some(),
                "tv_configured": self.settings.tv_path.is_some(),
                "driver_ready":self.driver_ready,
                "testing_rumble":self.testing_rumble,
                "games": self.settings.games.iter().map(|g|json!({"name":g.name,"executable":g.executable,"custom":g.cover.is_some(),"category":g.category,
                    "xbox360":g.xbox360,"autoXbox":g.auto_xbox(),"primaryTv":g.primary_tv,
                    "autoPrimary":g.auto_primary(),"supportsPrimary":g.supports_primary(),
                    "steam":steam::is_client(&g.executable)})).collect::<Vec<_>>(),
                "apps": self.app_names().map(|name| json!({"name":name,"custom":self.settings.app_covers.contains_key(name),"category":self.app_category(name)})).collect::<Vec<_>>(),
                "mode": self.mode.label(),
                "status": self.status, "update":self.updater.state(self.update_blocked()),
                "playing": self.running_game.is_some() || self.steam.is_some(),
                "visible": self.mode != Mode::Hidden,
                "controller_enabled": self.settings.controller_enabled,
                "controller_connected": self.controller_connected,
                "controller_error": self.controller_error,
                "autostart": self.autostart,
            })
        ));
        if let Some(tv) = &self.tv {
            tv.placement
                .set_app_overlay(self.desktop.as_ref().is_some_and(|s| s.ready()));
            let _ = tv.ui.evaluate_script(&format!(
                "window.setState?.({})",
                json!({
                    "games": self.settings.games.iter().map(|game| &game.name).collect::<Vec<_>>(),
                    "running": self.running_tiles(tv),
                    "categories": self.settings.games.iter().map(|game| game.category)
                        .chain(self.app_names().map(|name| self.app_category(name))).collect::<Vec<_>>(),
                    "dark": self.mode == Mode::Dark,
                    "intro": self.intro_id,
                    "home": self.mode == Mode::Launcher && self.desktop.is_none() && self.running_game.is_none() && self.steam.is_none(),
                    "browser": self.mode == Mode::Browser,
                    "music": self.mode == Mode::Browser && tv.active_tab == MUSIC_TAB,
                    "musicSite": tv.music_site,
                    "musicActive": tv.browsers.contains_key(&MUSIC_TAB),
                    "google_prompt": self.mode == Mode::Browser && tv.google_prompt,
                    "keyboard": tv.keyboard,
                    "steam": self.settings.games.iter().enumerate().filter_map(|(i,g)|steam::is_client(&g.executable).then_some(i)).collect::<Vec<_>>(),
                    "steamGames": self.settings.games.iter().enumerate().filter_map(|(i,g)|steam_game::app_id(&g.executable).map(|_|i)).collect::<Vec<_>>(),
                    "wifi": self.wifi,
                    "programs": self.programs.iter().map(|p|p.0).collect::<Vec<_>>(),
                    "shortcuts": WEB_SHORTCUTS.iter().map(|p|p.0).collect::<Vec<_>>(),
                    "desktop":self.desktop.as_ref().filter(|s|s.ready()).map(|s|s.name),
                    "opening":self.desktop.as_ref().is_some_and(|s|!s.ready()),
                    "status": self.status, "update":self.updater.state(self.update_blocked()),
                    "playing": self.running_game.is_some() || self.steam.is_some(),
                    "gamepad": self.controller_connected && self.settings.controller_enabled,
                })
            ));
        }
    }

    fn artwork(&self) -> Result {
        let covers: Vec<_> = self
            .settings
            .games
            .iter()
            .map(|g| {
                g.cover
                    .clone()
                    .or_else(|| match steam_game::app_id(&g.executable) {
                        Some(id) => steam_game::cover(id),
                        None => art::icon(&g.executable),
                    })
            })
            .chain(std::iter::once(
                self.settings.app_covers.get("Браузер").cloned(),
            ))
            .chain(self.programs.iter().map(|p| {
                self.settings
                    .app_covers
                    .get(p.0)
                    .cloned()
                    .or_else(|| art::icon(&p.1))
            }))
            .chain(
                WEB_SHORTCUTS
                    .iter()
                    .map(|(name, _)| self.settings.app_covers.get(*name).cloned()),
            )
            .collect();
        let script = format!("window.setArtwork?.({})", json!(covers));
        self.center_ui.evaluate_script(&script)?;
        if let Some(tv) = &self.tv {
            tv.ui.evaluate_script(&script)?;
        }
        Ok(())
    }

    fn save(&mut self, new_settings: Settings) -> Result {
        settings::save(&new_settings)?;
        self.settings = new_settings;
        Ok(())
    }

    fn handle_center(
        &mut self,
        command: CenterCommand,
        target: &EventLoopWindowTarget<Action>,
    ) -> Result {
        match command {
            CenterCommand::TestRumble => {
                if self.testing_rumble || self.running_game.is_some() || self.steam.is_some() {
                    return Ok(());
                }
                let device = self
                    .output_device
                    .ok_or("Подключи DualSense для проверки вибрации.")?;
                let proxy = self.proxy.clone();
                std::thread::Builder::new()
                    .name("DualSense test".into())
                    .spawn(move || {
                        let result = xbox::test_motors(device);
                        let _ = proxy.send_event(Action::RumbleTestDone(result.is_ok()));
                    })?;
                self.testing_rumble = true;
                Ok(())
            }
            CenterCommand::Cover { index, app, image } => {
                if image.as_ref().is_some_and(|s| {
                    s.len() > 2_000_000 || !s.starts_with("data:image/jpeg;base64,")
                }) {
                    return Err("Неверная обложка.".into());
                }
                let mut next = self.settings.clone();
                match (index, app) {
                    (Some(i), None) => next.games.get_mut(i).ok_or("Игра удалена.")?.cover = image,
                    (None, Some(name))
                        if name == "Браузер"
                            || self.programs.iter().any(|p| p.0 == name)
                            || WEB_SHORTCUTS.iter().any(|p| p.0 == name) =>
                    {
                        if let Some(data) = image {
                            next.app_covers.insert(name, data);
                        } else {
                            next.app_covers.remove(&name);
                        }
                    }
                    _ => return Err("Неизвестная плитка.".into()),
                }
                self.save(next)?;
                self.artwork()?;
                self.status = "Карточка обновлена.".into();
                Ok(())
            }
            CenterCommand::Wallpaper { image } => {
                let path = settings::directory()?.join("wallpaper.txt");
                if !image.is_empty()
                    && (image.len() > 32_000_000 || !image.starts_with("data:image/jpeg;base64,"))
                {
                    return Err("Не удалось сохранить обои. Выбери другое изображение.".into());
                }
                let tmp = path.with_extension("tmp");
                std::fs::write(&tmp, &image)?;
                std::fs::rename(tmp, path)?;
                self.wallpaper(&image)?;
                self.status = "Обои обновлены.".into();
                Ok(())
            }
            CenterCommand::SetAutostart { enabled } => {
                startup::set(enabled)?;
                self.autostart = enabled;
                self.status = if enabled {
                    "Автозапуск включён."
                } else {
                    "Автозапуск выключен."
                }
                .into();
                Ok(())
            }
            CenterCommand::Update { request } => {
                self.updater
                    .request(request, self.update_blocked(), &self.proxy);
                Ok(())
            }
            CenterCommand::Mounted => {
                update::signal_ready();
                Ok(())
            }
            CenterCommand::Ready | CenterCommand::Refresh => {
                self.driver_ready = vigem_client::Client::connect().is_ok();
                self.artwork()
            }
            CenterCommand::Select { id } => {
                if self.running_game.is_some() {
                    return Err("Сначала выйди из запущенной игры.".into());
                }
                if !display::connected(&self.center)
                    .iter()
                    .any(|display| display.id == id && !display.primary)
                {
                    return Err("Этот дисплей уже отключён.".into());
                }
                let mut next = self.settings.clone();
                next.tv_path = Some(topology::target_for_source(&id)?);
                next.display = Some(id);
                self.save(next)?;
                if self.mode != Mode::Hidden {
                    self.show_on_display(self.mode, target)?;
                } else if self.settings.controller_enabled && !self.controller_connected {
                    self.disconnect_controller()?;
                }
                Ok(())
            }
            CenterCommand::SetController { enabled } => {
                let mut next = self.settings.clone();
                next.controller_enabled = enabled;
                self.save(next)?;
                self.disconnect_at = None;
                self.wake_retry = None;
                if enabled && self.controller_connected {
                    self.open_for_controller(target)?;
                } else if enabled && !self.controller_error {
                    self.disconnect_controller()?;
                }
                Ok(())
            }
            CenterCommand::Show => {
                self.status.clear();
                self.resume_mode = None;
                if !self.settings.controller_enabled
                    && let Some(path) = self.settings.tv_path.clone()
                    && topology::active_source(&path)?.is_none()
                {
                    return self.wake_tv(&path, target);
                }
                let mode = self.foreground_mode();
                self.show_on_display(mode, target)
            }
            CenterCommand::Dark => {
                self.resume_mode = None;
                self.show_on_display(Mode::Dark, target)
            }
            CenterCommand::Hide => {
                self.resume_mode = None;
                self.set_mode(Mode::Hidden)
            }
            CenterCommand::Add {
                name,
                executable,
                arguments,
                category,
            } => {
                let mut executable = std::path::PathBuf::from(executable.trim().trim_matches('"'));
                let id = steam_game::app_id(&executable);
                let mut name = name.trim().to_owned();
                if let Some(id) = id {
                    if !arguments.is_empty() {
                        return Err("Параметры запуска игры укажи в свойствах Steam.".into());
                    }
                    if self
                        .settings
                        .games
                        .iter()
                        .any(|g| steam_game::app_id(&g.executable) == Some(id))
                    {
                        return Err("Эта игра Steam уже есть в библиотеке.".into());
                    }
                    executable = format!("steam://rungameid/{id}").into();
                    if name.is_empty() {
                        name = steam_game::title(id).unwrap_or_else(|| format!("Steam · {id}"));
                    }
                }
                let is_exe = executable
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
                if id.is_none()
                    && (name.is_empty()
                        || !is_exe
                        || !executable.is_absolute()
                        || !executable.is_file())
                {
                    return Err("Укажи название и путь к .exe или ссылку steam://rungameid/ с числовым ID игры.".into());
                }
                let mut next = self.settings.clone();
                next.games.push(Game {
                    primary_tv: None,
                    detected_xinput: id.is_none()
                        && matches!(category, Category::Game)
                        && settings::detect_xinput(&executable),
                    xbox360: None,
                    name: name.to_owned(),
                    cover: None,
                    executable,
                    arguments,
                    category: if id.is_some() {
                        Category::Game
                    } else {
                        category
                    },
                });
                self.save(next)?;
                self.artwork()?;
                self.status = format!("Добавлено в лаунчер «{name}».");
                let _ = self.center_ui.evaluate_script("window.clearGameForm?.()");
                Ok(())
            }
            CenterCommand::SetXbox { index, enabled }
            | CenterCommand::SetPrimaryTv { index, enabled } => {
                let mut next = self.settings.clone();
                let game = next.games.get_mut(index).ok_or("Ярлык удалён.")?;
                if !game.supports_profiles() {
                    return Err("Настройки совместимости доступны для игр.".into());
                }
                if matches!(command, CenterCommand::SetPrimaryTv { .. }) {
                    if !game.supports_primary() {
                        return Err("Для этого лаунчера доступен обычный режим ТВ.".into());
                    }
                    game.primary_tv = enabled;
                } else {
                    if enabled.is_none() {
                        game.detected_xinput = settings::detect_xinput(&game.executable);
                    }
                    game.xbox360 = enabled;
                }
                let name = game.name.clone();
                self.save(next)?;
                self.status = format!("«{name}» · Настройки применятся при следующем запуске.");
                Ok(())
            }
            CenterCommand::SetCategory {
                index,
                app,
                category,
            } => {
                let mut next = self.settings.clone();
                match (index, app) {
                    (Some(index), None) => {
                        next.games.get_mut(index).ok_or("Ярлык удалён.")?.category = category
                    }
                    (None, Some(name)) if self.app_names().any(|app| app == name) => match category
                    {
                        Category::Game => {
                            next.app_categories.insert(name, category);
                        }
                        Category::Application => {
                            next.app_categories.remove(&name);
                        }
                    },
                    _ => return Err("Неизвестная плитка.".into()),
                }
                self.save(next)?;
                self.status = "Категория обновлена.".into();
                Ok(())
            }
            CenterCommand::Remove { index } => {
                let mut next = self.settings.clone();
                if index >= next.games.len() {
                    return Ok(());
                }
                let removed = next.games.remove(index);
                self.save(next)?;
                self.artwork()?;
                self.status = format!("«{}» удалена из лаунчера.", removed.name);
                Ok(())
            }
        }
    }

    fn foreground_mode(&self) -> Mode {
        if self
            .running_game
            .as_ref()
            .is_some_and(|game| !game.launcher && !game.placed_window.is_null())
        {
            Mode::Game
        } else {
            Mode::Launcher
        }
    }

    fn tv_path(&mut self) -> Result<Option<String>> {
        if let Some(path) = &self.settings.tv_path {
            return Ok(Some(path.clone()));
        }
        let displays = display::connected(&self.center);
        if self.settings.display.is_none()
            && displays.iter().filter(|screen| !screen.primary).count() > 1
        {
            return Err("Выбери телевизор в центре управления PCstation.".into());
        }
        let Some(tv) = display::selected(&displays, self.settings.display.as_deref())
            .filter(|screen| !screen.primary)
        else {
            return Ok(None);
        };
        let path = topology::target_for_source(&tv.id)?;
        let mut next = self.settings.clone();
        next.tv_path = Some(path.clone());
        next.display = Some(tv.id.clone());
        self.save(next)?;
        Ok(Some(path))
    }

    fn open_for_controller(&mut self, target: &EventLoopWindowTarget<Action>) -> Result {
        if !matches!(self.mode, Mode::Hidden | Mode::Dark) {
            return Ok(());
        }
        let path = self
            .tv_path()?
            .ok_or("Выбери телевизор в режиме расширения Windows при первом запуске.")?;
        self.wake_tv(&path, target)
    }

    fn wake_tv(&mut self, path: &str, target: &EventLoopWindowTarget<Action>) -> Result {
        topology::attach(path)?;
        self.wake_retry = Some((Instant::now(), 12));
        self.finish_wake(target)
    }

    fn finish_wake(&mut self, target: &EventLoopWindowTarget<Action>) -> Result {
        if self.primary_game() {
            self.wake_retry = None;
            return Ok(());
        }
        let Some((_, attempts)) = self.wake_retry.take() else {
            return Ok(());
        };
        let Some(path) = self.settings.tv_path.clone() else {
            return Ok(());
        };
        let name = topology::active_source(&path)?;
        let displays = display::connected(&self.center);
        let Some(display) = displays
            .iter()
            .find(|display| !display.primary && Some(&display.id) == name.as_ref())
        else {
            if attempts == 0 {
                return Err("Windows не добавила телевизор в рабочий стол.".into());
            }
            self.wake_retry = Some((Instant::now() + POLL_INTERVAL, attempts - 1));
            return Ok(());
        };
        if self.settings.display.as_ref() != Some(&display.id) {
            let mut next = self.settings.clone();
            next.display = Some(display.id.clone());
            self.save(next)?;
        }
        self.ensure_tv(display, &path, target)?;
        if let Some(game) = &mut self.running_game {
            game.display.clone_from(&display.id);
            game.restore_on(&display.handle);
            if game.launcher {
                game.placed_window = std::ptr::null_mut();
                game.started = Instant::now();
                game.warned = false;
            }
        }
        let current = self.foreground_mode();
        let restore = self.resume_mode;
        let mode = if current == Mode::Launcher && restore == Some(Mode::Browser) {
            Mode::Browser
        } else {
            current
        };
        self.status.clear();
        match self.present(mode, false) {
            Ok(()) => {
                self.resume_mode = None;
                Ok(())
            }
            Err(_) if attempts > 0 => {
                self.wake_retry = Some((Instant::now() + POLL_INTERVAL, attempts - 1));
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn primary_game(&self) -> bool {
        self.running_game
            .as_ref()
            .is_some_and(|g| g.primary_tv.is_some())
    }

    fn return_from_primary(&mut self) {
        self.mode = Mode::Hidden;
        self.resume_mode = Some(Mode::Launcher);
        if !self.settings.controller_enabled || self.controller_connected {
            self.wake_retry = Some((Instant::now() + POLL_INTERVAL, 12));
        }
    }

    fn tv_placement_lost(&mut self) -> Result {
        if self.primary_game() {
            return Ok(());
        }
        if !matches!(
            self.mode,
            Mode::Launcher | Mode::Dark | Mode::Browser | Mode::Game
        ) || self
            .tv
            .as_ref()
            .is_some_and(|tv| tv.placement.is_visible_on_tv())
        {
            return Ok(());
        }
        if self.mode == Mode::Game
            && let Some(game) = &mut self.running_game
        {
            game.minimize();
        }
        self.desktop = None;
        self.resume_mode = Some(self.mode);
        self.mode = Mode::Hidden;
        self.status = "ТВ-окно скрыто: Windows изменила размещение дисплеев.".into();
        if (!self.settings.controller_enabled || self.controller_connected)
            && self.settings.tv_path.is_some()
        {
            self.wake_retry = Some((Instant::now() + POLL_INTERVAL, 12));
        }
        self.update_ui();
        Ok(())
    }

    fn disconnect_controller(&mut self) -> Result {
        if self.primary_game() {
            self.minimize_tv_window()?;
        }
        if let Some(s) = self.steam.take() {
            s.minimize();
        }
        self.desktop = None;
        self.disconnect_at = None;
        self.wake_retry = None;
        let Some(path) = self.tv_path()? else {
            return Ok(());
        };
        if topology::active_source(&path)?.is_none() {
            return Ok(());
        }
        let primary = self
            .center
            .primary_monitor()
            .and_then(|monitor| monitor.name())
            .ok_or("Windows не определила основной монитор.")?;
        self.resume_mode = Some(self.mode);
        if let Some(tv) = &self.tv {
            tv.show(Mode::Hidden, false)?;
        }
        if let Some(game) = &mut self.running_game {
            game.minimize();
        }
        if let Err(error) = topology::detach(&path, &primary) {
            if let Some(game) = &self.running_game {
                game.restore();
            }
            if let Some(tv) = &self.tv
                && let Some(screen) = display::connected(&self.center)
                    .into_iter()
                    .find(|screen| screen.id == tv.display)
            {
                tv.placement.assign(&screen, &path);
                tv.show(self.mode, false)?;
            }
            return Err(error.into());
        }
        self.status = "Телевизор отключён от рабочего стола.".into();
        self.present(Mode::Hidden, false)
    }

    fn game_accepts_xbox(&self) -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, IsIconic, IsWindowVisible,
        };
        self.mode == Mode::Game
            && self.controller_connected
            && self.desktop.is_none()
            && self.running_game.as_ref().is_some_and(|game| {
                let window = game.placed_window;
                let foreground = unsafe { GetForegroundWindow() };
                if game.launcher
                    || window.is_null()
                    || unsafe {
                        IsIconic(window) != 0
                            || IsWindowVisible(window) == 0
                            || IsWindowEnabled(window) == 0
                    }
                {
                    return false;
                }
                let dialog = game.pointer_target();
                if !dialog.is_null() && (dialog == foreground || dialog == window) {
                    return false;
                }
                // RDR2 can swap foreground windows during startup. Follow the TV session
                // while the actual game is visible, never its bootstrapper or a parked game.
                window == foreground
                    || (game.primary_tv.is_some() && game.owns(foreground))
                    || (game.menu.is_some()
                        && game.follow.is_none()
                        && self
                            .tv
                            .as_ref()
                            .is_some_and(|tv| tv.display == game.display))
            })
    }

    fn handle_pad(&mut self, event: PadEvent, target: &EventLoopWindowTarget<Action>) -> Result {
        match event {
            PadEvent::Xbox(state) => {
                if self.game_accepts_xbox()
                    && let Some(pad) = &mut self.xbox
                    && let Err(error) = pad.update(state)
                {
                    self.xbox = None;
                    return Err(error.into());
                }
                Ok(())
            }
            PadEvent::Connected(connected) => {
                let changed = self.controller_connected != connected;
                self.controller_connected = connected;
                if !connected
                    && let Some(menu) = self.running_game.as_mut().and_then(|g| g.menu.as_mut())
                {
                    menu.release();
                }
                if self.settings.controller_enabled {
                    if connected {
                        self.disconnect_at = None;
                        self.open_for_controller(target)?;
                    } else if changed {
                        self.disconnect_at = Some(Instant::now() + DISCONNECT_DELAY);
                    }
                }
                self.update_ui();
                Ok(())
            }
            PadEvent::Motion(delta) => {
                if self.controller_connected
                    && self.settings.controller_enabled
                    && self.control_game_dialog(Some((delta[0], delta[1])))
                {
                    return Ok(());
                }
                if self.controller_connected
                    && self.settings.controller_enabled
                    && let Some(tv) = &mut self.tv
                    && !tv.keyboard
                    && tv.placement.is_visible_on_tv()
                {
                    if let Some(s) = &mut self.desktop {
                        s.motion(tv, delta);
                    } else if self.mode == Mode::Browser
                        && !tv.google_prompt
                        && (tv.active_tab != MUSIC_TAB || tv.music_site)
                    {
                        tv.pointer(delta, false)?;
                    }
                }
                Ok(())
            }
            PadEvent::Stick(command) => {
                if self.controller_connected
                    && self.settings.controller_enabled
                    && self.control_game_dialog(Some((0, 0)))
                {
                    return Ok(());
                }
                if (self.mode == Mode::Browser || self.desktop.is_some())
                    && self.tv.as_ref().is_some_and(|tv| {
                        !tv.keyboard
                            && !tv.google_prompt
                            && (tv.active_tab != MUSIC_TAB || tv.music_site)
                    })
                {
                    return Ok(());
                }
                self.handle_pad(PadEvent::Navigate(command), target)
            }
            PadEvent::Navigate(command)
                if self.controller_connected && self.settings.controller_enabled =>
            {
                if let PadCommand::MusicChord(key) = command {
                    // The launcher WebView can be hidden or detached during a primary-TV game.
                    // Send the command directly to the existing music tab, without activating it.
                    if (self.running_game.is_some() || self.mode == Mode::Steam)
                        && let Some(view) =
                            self.tv.as_ref().and_then(|tv| tv.browsers.get(&MUSIC_TAB))
                    {
                        view.evaluate_script(&format!(
                            "({})({}, true, true)",
                            include_str!("../frontend/dist/music.js"),
                            json!(key)
                        ))?;
                    } else if self.at_home() || self.mode == Mode::Browser {
                        self.music_control(key)?;
                    }
                    return Ok(());
                }
                if let PadCommand::Music(key) = command {
                    if let Some(tv) = &self.tv
                        && (self.at_home()
                            || (self.mode == Mode::Browser
                                && tv.active_tab == MUSIC_TAB
                                && !tv.keyboard
                                && !tv.google_prompt))
                        && tv.browsers.contains_key(&MUSIC_TAB)
                    {
                        tv.ui
                            .evaluate_script(&format!("window.gamepad?.('Music:{key}')"))?;
                    }
                    return Ok(());
                }
                if command == PadCommand::Voice && self.mode != Mode::Browser {
                    return Ok(());
                }
                if command == PadCommand::CloseWindow {
                    return self.close_tv_window();
                }
                if command == PadCommand::MinimizeWindow {
                    return self.minimize_tv_window();
                }
                if command == PadCommand::Open
                    && matches!(self.mode, Mode::Launcher | Mode::Game)
                    && self
                        .running_game
                        .as_ref()
                        .is_some_and(RunningGame::is_application)
                {
                    ui_sound::Cue::Back.play();
                    return self.set_mode(Mode::Launcher);
                }
                if command == PadCommand::Confirm && self.control_game_dialog(None) {
                    return Ok(());
                }
                if command == PadCommand::Square
                    && self.mode == Mode::Game
                    && let (Some(game), Some(tv)) = (&self.running_game, &self.tv)
                    && game.is_application()
                    && game.owns_window()
                    && game.display == tv.display
                    && let Ok(bounds) = tv.placement.checked_bounds()
                    && game::input_rect(game.placed_window, bounds).is_some()
                    && apps::minimize_window(game.placed_window)
                {
                    self.next_poll = Instant::now();
                    return Ok(());
                }
                if self.mode == Mode::Game
                    && self.xbox.is_none()
                    && let (Some(game), Some(tv)) = (&mut self.running_game, &self.tv)
                    && game.menu.is_some()
                    && game.owns_window()
                    && game.display == tv.display
                    && let Ok(bounds) = tv.placement.checked_bounds()
                    && let Some(menu) = &mut game.menu
                {
                    menu.press(game.placed_window, bounds, command);
                    return Ok(());
                }
                if let Some(session) = &self.desktop
                    && let Some(tv) = &self.tv
                {
                    if command == PadCommand::Open || (command == PadCommand::Back && !tv.keyboard)
                    {
                        ui_sound::Cue::Back.play();
                        return self.set_mode(Mode::Launcher);
                    }
                    if !tv.keyboard {
                        match command {
                            PadCommand::Confirm => session.click(tv),
                            PadCommand::Triangle => {
                                tv.ui.evaluate_script("window.editField?.()")?
                            }
                            PadCommand::Square => session.key(tv, "Escape"),
                            PadCommand::Up => session.key(tv, "ArrowUp"),
                            PadCommand::Down => session.key(tv, "ArrowDown"),
                            PadCommand::Left => session.key(tv, "ArrowLeft"),
                            PadCommand::Right => session.key(tv, "ArrowRight"),
                            _ => {}
                        }
                        return Ok(());
                    }
                }
                match (self.mode, command) {
                    (Mode::Hidden | Mode::Dark, PadCommand::Open) => {
                        self.open_for_controller(target)
                    }
                    (Mode::Launcher, PadCommand::Open) if self.running_game.is_none() => {
                        self.set_mode(Mode::Launcher)
                    }
                    (_, PadCommand::Open) => Ok(()),
                    (Mode::Launcher | Mode::Browser, _)
                        if self.running_game.is_none() || self.desktop.is_some() =>
                    {
                        if let Some(tv) = &self.tv {
                            let action = match command {
                                PadCommand::Left => "ArrowLeft",
                                PadCommand::Right => "ArrowRight",
                                PadCommand::Up => "ArrowUp",
                                PadCommand::Down => "ArrowDown",
                                PadCommand::Confirm => "Enter",
                                PadCommand::Back => "GamepadBack",
                                PadCommand::Triangle => "Triangle",
                                PadCommand::Voice => "Voice",
                                PadCommand::Square => "Square",
                                PadCommand::Open
                                | PadCommand::Music(_)
                                | PadCommand::MusicChord(_)
                                | PadCommand::CloseWindow
                                | PadCommand::MinimizeWindow => unreachable!(),
                            };
                            tv.ui
                                .evaluate_script(&format!("window.gamepad?.('{action}')"))?;
                        }
                        Ok(())
                    }
                    _ => Ok(()),
                }
            }
            PadEvent::Navigate(_) => Ok(()),
        }
    }

    fn wallpaper(&self, image: &str) -> Result {
        if let Some(tv) = &self.tv {
            tv.ui
                .evaluate_script(&format!("window.wallpaper?.({})", json!(image)))?;
        }
        Ok(())
    }

    fn minimize_tv_window(&mut self) -> Result {
        if self.primary_game() {
            let game = self.running_game.as_mut().unwrap();
            if let Some(menu) = &mut game.menu {
                menu.release();
            }
            game.minimize();
            game.primary_tv.as_mut().unwrap().restore()?;
            game.primary_tv = None;
            if ac2::matches(&game.source) {
                ac2::restore()?;
            }
            self.parked.push(self.running_game.take().unwrap());
            self.return_from_primary();
            return Ok(());
        }
        if matches!(self.mode, Mode::Hidden | Mode::Dark) {
            return Ok(());
        }
        let Some(tv) = &self.tv else { return Ok(()) };
        let bounds = tv.placement.checked_bounds()?;
        if matches!(self.mode, Mode::Browser | Mode::Steam) {
            // Keep the WebView alive. Leaving Steam mode minimizes Big Picture.
            return self.set_mode(Mode::Launcher);
        }
        if let Some(session) = &self.desktop {
            if session.minimize_on_tv(bounds) {
                self.status.clear();
                if self.running_game.as_ref().is_some_and(|game| game.launcher) {
                    return self.set_mode(Mode::Launcher);
                }
                // Session::poll parks the app once Windows confirms minimization.
            }
            return Ok(());
        }
        let Some(game) = &mut self.running_game else {
            return Ok(());
        };
        if game.display != tv.display
            || !game.owns_window()
            || game::input_rect(game.placed_window, bounds).is_none()
            || !apps::minimize_window(game.placed_window)
        {
            return Ok(());
        }
        if let Some(menu) = &mut game.menu {
            menu.release();
        }
        game.clear_layer();
        self.parked.push(self.running_game.take().unwrap());
        self.status.clear();
        self.set_mode(Mode::Launcher)
    }

    fn close_tv_window(&mut self) -> Result {
        if self.at_home() {
            if let Some(tv) = &self.tv {
                tv.ui.evaluate_script("window.gamepad?.('CloseTile')")?;
            }
            return Ok(());
        }
        if matches!(self.mode, Mode::Hidden | Mode::Dark) {
            return Ok(());
        }
        let Some(tv) = self.tv.as_mut() else {
            return Ok(());
        };
        if self.mode == Mode::Browser {
            if tv.active_tab == MUSIC_TAB {
                tv.pending_track = None;
            }
            tv.browsers.remove(&tv.active_tab);
            tv.keyboard = false;
            tv.google_prompt = false;
            tv.cursor = None;
            return self.set_mode(Mode::Launcher);
        }

        // AC II and other primary-TV sessions hide the launcher and change
        // desktop coordinates. Validate the physical output before closing.
        let bounds = if let Some(layout) = self
            .running_game
            .as_ref()
            .and_then(|g| g.primary_tv.as_ref())
        {
            if !layout.is_primary()? {
                return Ok(());
            }
            let Some(screen) = display::connected(&self.center)
                .into_iter()
                .find(|d| d.primary && d.id == tv.display)
            else {
                return Ok(());
            };
            let size = screen.handle.size();
            windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: size.width as i32,
                bottom: size.height as i32,
            }
        } else {
            tv.placement.checked_bounds()?
        };

        // Keep polling until the window actually closes. A save prompt may
        // appear, and the user may cancel it.
        if let Some(session) = &self.desktop {
            session.close_on_tv(bounds)?;
        } else if let Some(steam) = &self.steam {
            steam.close_on_tv(bounds)?;
        } else if let Some(game) = &self.running_game
            && game.display == tv.display
        {
            game.close_on_tv(bounds)?;
        }
        self.next_poll = Instant::now();
        Ok(())
    }
    fn at_home(&self) -> bool {
        self.mode == Mode::Launcher
            && self.desktop.is_none()
            && self.running_game.is_none()
            && self.steam.is_none()
            && self
                .tv
                .as_ref()
                .is_some_and(|tv| tv.placement.is_visible_on_tv())
    }

    fn close_tile(&mut self, index: usize, name: &str) -> Result {
        let Some(tv) = &self.tv else { return Ok(()) };
        tv.placement.checked_bounds()?;
        // Use the original library index, independent of row and scroll position.
        if let Some(game) = self.settings.games.get(index) {
            if game.name != name {
                return Ok(());
            }
            if let Some(session) = self
                .parked
                .iter()
                .find(|s| s.matches_tile(game) && s.display == tv.display)
            {
                session.close_parked()?;
            } else if let Some(steam) = self.parked_steam.as_ref().filter(|s| s.matches_tile(game))
            {
                steam.close_parked()?;
            } else {
                return Ok(());
            }
        } else {
            let app = index - self.settings.games.len();
            if self.app_names().nth(app) != Some(name) {
                return Ok(());
            }
            if (1..=self.programs.len()).contains(&app) {
                let Some(session) = self.parked_apps.get(name) else {
                    return Ok(());
                };
                session.close_parked()?;
            } else {
                let tab = if app == 0 {
                    BrowserTab::Browser
                } else {
                    BrowserTab::Shortcut(app - 1 - self.programs.len())
                };
                let tv = self.tv.as_mut().unwrap();
                if tab == MUSIC_TAB {
                    tv.pending_track = None;
                }
                if tv.browsers.remove(&tab).is_none() {
                    return Ok(());
                }
            }
        }
        // Keep native sessions until Windows confirms exit, including cancelled save prompts.
        ui_sound::Cue::Back.play();
        self.status.clear();
        Ok(())
    }

    fn music_control(&mut self, key: &str) -> Result {
        let home = self.at_home();
        let Some(tv) = &mut self.tv else {
            return Ok(());
        };
        if home {
            if !matches!(
                key,
                "status" | "previous" | "next" | "toggle" | "louder" | "quieter"
            ) {
                return Ok(());
            }
        } else if self.mode != Mode::Browser
            || tv.active_tab != MUSIC_TAB
            || tv.google_prompt
            || tv.keyboard
        {
            return Ok(());
        }
        let switching = matches!(key, "site" | "panel");
        let selected = key
            .strip_prefix("track:")
            .or_else(|| key.strip_prefix("saved:"))
            .filter(|id| {
                id.len() == 11
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            });
        if let Some(id) = selected {
            tv.pending_track = Some((id.to_owned(), Instant::now()));
            tv.music_video = false;
        } else if matches!(key, "toggle" | "previous" | "next" | "site")
            || key.starts_with("search:")
        {
            tv.pending_track = None;
        }
        if switching {
            tv.music_site = key == "site";
            tv.cursor = None;
            if !tv.music_site {
                tv.ui.focus()?;
            }
        }
        if let Some(view) = tv.browsers.get(&MUSIC_TAB) {
            if switching {
                tv.music_video = false;
                if tv.music_site && view.url().is_ok_and(|url| url == "about:blank") {
                    view.load_url("https://music.youtube.com/")?;
                }
            }
            if switching || selected.is_some() {
                view.set_bounds(tv.browser_bounds())?;
                view.set_visible(true)?;
            }
            let proxy = self.proxy.clone();
            let window = tv.window.id();
            let script = format!(
                "({})({}, {})",
                include_str!("../frontend/dist/music.js"),
                json!(key),
                tv.music_site || home
            );
            if selected.is_some() || matches!(key, "toggle" | "previous" | "next") {
                return pointer::music_gesture(view, &script);
            }
            view.evaluate_script_with_callback(&script, move |answer| {
                if answer.len() < 32768
                    && let Ok(data) = serde_json::from_str::<serde_json::Value>(&answer)
                    && data.is_object()
                {
                    let _ = proxy.send_event(Action::MusicState(window, data));
                }
            })?;
        }
        if switching {
            self.update_ui();
        }
        Ok(())
    }

    fn handle_tv(&mut self, command: TvCommand, target: &EventLoopWindowTarget<Action>) -> Result {
        let home = self.at_home();
        match command {
            TvCommand::Update { request } if home => {
                self.handle_center(CenterCommand::Update { request }, target)
            }
            TvCommand::CloseTile { index, name } if home => self.close_tile(index, &name),
            TvCommand::Cover { index, app, image } if home => {
                self.handle_center(CenterCommand::Cover { index, app, image }, target)
            }
            TvCommand::Wallpaper { image } if home => {
                self.handle_center(CenterCommand::Wallpaper { image }, target)
            }
            TvCommand::Panel { request } if home => {
                let tv = self.tv.as_ref().ok_or("ТВ отключён")?;
                let bounds = tv.placement.checked_bounds()?;
                let display = tv.display.clone();
                let proxy = self.proxy.clone();
                std::thread::Builder::new()
                    .name("TV settings".into())
                    .spawn(move || {
                        let result = sidebar::read(request, bounds, &display);
                        let _ = proxy.send_event(Action::PanelResult(display, result));
                    })?;
                Ok(())
            }
            TvCommand::Sound { cue }
                if matches!(self.mode, Mode::Launcher | Mode::Browser)
                    && self
                        .tv
                        .as_ref()
                        .is_some_and(|tv| tv.placement.is_visible_on_tv()) =>
            {
                cue.play();
                Ok(())
            }
            TvCommand::Desktop { index }
                if self.mode == Mode::Launcher
                    && self.desktop.is_none()
                    && self.running_game.is_none() =>
            {
                let (name, path) = self.programs.get(index).ok_or("Приложение недоступно.")?;
                let tv = self.tv.as_mut().ok_or("Нет телевизора.")?;
                tv.keyboard = false;
                let session = if let Some(existing) =
                    self.parked_apps.get_mut(name).filter(|s| s.can_resume())
                {
                    existing.resume(tv)?;
                    self.parked_apps.remove(name).unwrap()
                } else {
                    self.parked_apps.remove(name);
                    apps::Session::start(name, path.clone(), tv)?
                };
                self.status = if session.ready() {
                    String::new()
                } else {
                    format!("Открываю {name}…")
                };
                self.desktop = Some(session);
                Ok(())
            }
            TvCommand::Keyboard { open, .. } if self.desktop.is_some() => {
                if let Some(tv) = &mut self.tv {
                    tv.keyboard = open;
                    if let Some(s) = &mut self.desktop {
                        s.resize(tv)?;
                    }
                }
                Ok(())
            }
            TvCommand::Page { key } if self.desktop.is_some() => {
                if let (Some(tv), Some(s)) = (&self.tv, &self.desktop)
                    && tv.keyboard
                {
                    s.key(tv, &key);
                }
                Ok(())
            }
            TvCommand::Back if self.desktop.is_some() => {
                ui_sound::Cue::Back.play();
                self.set_mode(Mode::Launcher)
            }
            TvCommand::Ready => {
                self.artwork()?;
                if let Ok(image) =
                    std::fs::read_to_string(settings::directory()?.join("wallpaper.txt"))
                {
                    self.wallpaper(&image)?;
                }
                Ok(())
            }
            TvCommand::Voice { id, operation } if self.mode == Mode::Browser => {
                match operation.as_str() {
                    "start"
                        if self.tv.as_ref().is_some_and(|tv| {
                            tv.keyboard && !tv.google_prompt && tv.placement.is_visible_on_tv()
                        }) =>
                    {
                        let proxy = self.proxy.clone();
                        self.voice = Some((
                            id,
                            voice::start(move |result| {
                                let _ = proxy.send_event(Action::Voice(id, result));
                            }),
                        ));
                    }
                    "stop" => {
                        if let Some((active, tx)) = &self.voice
                            && *active == id
                        {
                            let _ = tx.send(());
                        }
                    }
                    "cancel" => self.voice = None,
                    _ => {}
                }
                Ok(())
            }
            TvCommand::Keyboard { open, search } if self.mode == Mode::Browser => {
                if !open {
                    self.voice = None;
                }
                if let Some(tv) = &mut self.tv {
                    tv.keyboard = open;
                    tv.music_video = false;
                    if let Some(view) = tv.active_browser() {
                        view.set_bounds(tv.browser_bounds())?;
                        view.set_visible(!(tv.google_prompt || open && search))?;
                        if open && search {
                            tv.ui.focus()?;
                        }
                        if !open && (tv.active_tab != MUSIC_TAB || tv.music_site) {
                            view.focus()?;
                        }
                    }
                }
                Ok(())
            }
            TvCommand::Page { key } if self.mode == Mode::Browser => {
                if let Some(tv) = &mut self.tv
                    && !tv.keyboard
                    && tv.placement.is_visible_on_tv()
                {
                    if key == "Enter" && tv.cursor.is_some() {
                        return tv.pointer([0; 4], true);
                    }
                    if matches!(key.as_str(), "ArrowLeft" | "ArrowRight") {
                        tv.cursor = None;
                    }
                }
                if let Some(tv) = &self.tv
                    && let Some(view) = tv.active_browser()
                {
                    let proxy = self.proxy.clone();
                    let window = tv.window.id();
                    let tab = tv.active_tab;
                    let script = format!(
                        "({})({})",
                        include_str!("../frontend/dist/page.js"),
                        json!(key)
                    );
                    view.evaluate_script_with_callback(&script, move |answer| {
                        if answer == "true" {
                            let _ = proxy.send_event(Action::EditField(window, tab));
                        }
                    })?;
                }
                Ok(())
            }
            TvCommand::Back if self.mode == Mode::Browser => {
                ui_sound::Cue::Back.play();
                self.status.clear();
                self.set_mode(Mode::Launcher)
            }
            TvCommand::Back if self.mode == Mode::Launcher || self.mode == Mode::Dark => {
                ui_sound::Cue::Back.play();
                self.set_mode(Mode::Hidden)
            }
            TvCommand::Play { index }
                if self.mode == Mode::Launcher
                    && self.running_game.is_none()
                    && self.desktop.is_none() =>
            {
                let game = self
                    .settings
                    .games
                    .get(index)
                    .ok_or("Игра больше не находится в списке.")?;
                let tv = self.tv.as_ref().ok_or("Окно телевизора закрыто.")?;
                if !tv.placement.is_visible_on_tv() {
                    return Err("Выбранный дисплей отключён.".into());
                }
                if steam::is_client(&game.executable) {
                    tv.placement.checked_bounds()?;
                    self.steam = Some(
                        match self
                            .parked_steam
                            .take()
                            .filter(|s| s.matches_tile(game) && s.can_resume())
                        {
                            Some(session) => session.resume(),
                            None => steam::Session::start(game)?,
                        },
                    );
                    self.status = "Открываю Steam Big Picture…".into();
                    self.mode = Mode::Steam;
                    self.next_poll = Instant::now();
                    return Ok(());
                }
                let area = tv.placement.checked_bounds()?;
                if !topology::target_for_source(&tv.display)?
                    .eq_ignore_ascii_case(self.settings.tv_path.as_deref().ok_or("ТВ не выбран")?)
                {
                    return Err("Подключение ТВ изменилось. Запуск отменён.".into());
                }
                let origin = PhysicalPosition::new(area.left, area.top);
                self.parked.retain(RunningGame::can_resume);
                let mut fallback = false;
                let xbox = match game.use_xbox().then(xbox::Pad::connect).transpose() {
                    Err(_) if game.xbox360.is_none() => {
                        fallback = true;
                        None
                    }
                    other => other?,
                };
                let mut effective = game.clone();
                if fallback {
                    effective.xbox360 = Some(false);
                }
                let game = &effective;
                let resume = self.parked.iter().position(|p| p.matches_tile(game));
                let running = if let Some(index) = resume {
                    let monitor = tv.window.current_monitor().ok_or("ТВ отключён")?;
                    let parked = &mut self.parked[index];
                    if game.use_primary() {
                        if ac2::matches(&game.executable) {
                            ac2::prepare_parked(
                                &tv.display,
                                ac2::Input::for_game(game, self.controller_connected),
                            )?;
                        }
                        parked.primary_tv =
                            Some(topology::PrimaryTv::switch(&tv.display).inspect_err(|_| {
                                if ac2::matches(&game.executable) {
                                    let _ = ac2::restore();
                                }
                            })?);
                        parked.restore();
                    } else {
                        parked.restore_on(&monitor);
                    }
                    // The next poll must hand the TV and controller back to this window.
                    parked.placed_window = std::ptr::null_mut();
                    parked.display.clone_from(&tv.display);
                    parked.started = Instant::now();
                    self.parked.swap_remove(index)
                } else {
                    RunningGame::spawn(
                        game,
                        tv.display.clone(),
                        (origin.x, origin.y),
                        self.controller_connected,
                    )?
                };
                if running.primary_tv.is_some() {
                    tv.placement.hide();
                    self.mode = Mode::Game;
                    self.wake_retry = None;
                }
                self.status = if fallback {
                    format!(
                        "«{}» · Xbox 360 недоступен. Запуск без эмуляции.",
                        running.name
                    )
                } else if resume.is_some() {
                    format!("Возвращаюсь в «{}»…", running.name)
                } else {
                    format!("Запускаю «{}»…", running.name)
                };
                self.xbox = xbox;
                self.running_game = Some(running);
                self.next_poll = Instant::now();
                Ok(())
            }
            TvCommand::Browser { shortcut }
                if self.mode == Mode::Launcher && self.running_game.is_none() =>
            {
                let tab = shortcut.map_or(BrowserTab::Browser, BrowserTab::Shortcut);
                let url = shortcut
                    .map(|index| {
                        WEB_SHORTCUTS
                            .get(index)
                            .map(|p| p.1)
                            .ok_or("Ярлык недоступен.")
                    })
                    .transpose()?;
                let tv = self.tv.as_mut().ok_or("Окно телевизора закрыто.")?;
                if !tv.placement.is_visible_on_tv() {
                    return Err("Телевизор недоступен.".into());
                }
                tv.select_browser(
                    &mut self.browser_context,
                    &self.proxy,
                    tab,
                    url.filter(|_| tab != MUSIC_TAB),
                )?;
                let current_url = tv
                    .active_browser()
                    .and_then(|view| view.url().ok())
                    .unwrap_or_default();
                tv.google_prompt = tab != MUSIC_TAB
                    && !tv.google_offer_shown
                    && tv.active_browser().is_some_and(|browser| {
                        browser
                            .cookies_for_url("https://accounts.google.com/")
                            .is_ok_and(|cookies| {
                                !cookies.iter().any(|cookie| {
                                    matches!(
                                        cookie.name(),
                                        "SID" | "__Secure-1PSID" | "__Secure-3PSID"
                                    )
                                })
                            })
                    });
                tv.keyboard = tab == BrowserTab::Browser && !http_url(&current_url);
                if let Some(browser) = tv.active_browser() {
                    browser.set_bounds(tv.browser_bounds())?;
                }
                let address = if http_url(&current_url) {
                    &current_url
                } else {
                    ""
                };
                tv.ui
                    .evaluate_script(&format!("window.showLocation?.({})", json!(address)))?;
                self.status.clear();
                self.set_mode(Mode::Browser)
            }
            TvCommand::GooglePrompt if self.mode == Mode::Browser => {
                let tv = self.tv.as_mut().ok_or("Окно телевизора закрыто.")?;
                self.voice = None;
                tv.google_prompt = true;
                tv.keyboard = false;
                let browser = tv.active_browser().ok_or("Браузер недоступен.")?;
                browser.set_visible(false)?;
                browser.set_bounds(tv.browser_bounds())?;
                tv.ui.focus()?;
                Ok(())
            }
            TvCommand::Google { choice } if self.mode == Mode::Browser => {
                let tv = self.tv.as_mut().ok_or("Окно телевизора закрыто.")?;
                if !tv.google_prompt {
                    return Ok(());
                }
                match choice {
                    GoogleChoice::SignIn => {
                        let login = if tv.active_tab == MUSIC_TAB {
                            tv.music_site = true;
                            "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com%2F"
                        } else {
                            GOOGLE_SIGN_IN
                        };
                        tv.active_browser()
                            .ok_or("Браузер недоступен.")?
                            .load_url(login)?;
                        tv.keyboard = false;
                    }
                    GoogleChoice::WindowsBrowser => {
                        use windows_sys::Win32::UI::{
                            Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
                        };
                        let address: Vec<_> = GOOGLE_SIGN_IN.encode_utf16().chain([0]).collect();
                        let result = unsafe {
                            ShellExecuteW(
                                std::ptr::null_mut(),
                                w!("open"),
                                address.as_ptr(),
                                std::ptr::null(),
                                std::ptr::null(),
                                SW_SHOWNORMAL,
                            )
                        };
                        if result as isize <= 32 {
                            return Err("Не удалось открыть браузер Windows.".into());
                        }
                    }
                    GoogleChoice::Later => {}
                }
                tv.google_offer_shown = true;
                tv.google_prompt = false;
                let browser = tv.active_browser().ok_or("Браузер недоступен.")?;
                browser.set_bounds(tv.browser_bounds())?;
                browser.set_visible(!tv.keyboard)?;
                if !tv.keyboard && !matches!(choice, GoogleChoice::WindowsBrowser) {
                    browser.focus()?;
                }
                Ok(())
            }
            TvCommand::Navigate { address } if self.mode == Mode::Browser => {
                let Some(tv) = &mut self.tv else {
                    return Ok(());
                };
                if tv.active_tab == MUSIC_TAB {
                    tv.music_site = false;
                    tv.music_video = false;
                    if let Some(browser) = tv.active_browser() {
                        browser.set_bounds(tv.browser_bounds())?;
                        browser.set_visible(true)?;
                    }
                    tv.cursor = None;
                    self.status.clear();
                    return self.music_control(&format!("search:{}", address.trim()));
                }
                let url = browser_url(&address)?;
                if let Some(browser) = tv.active_browser() {
                    browser.load_url(url.as_str())?;
                    browser.focus()?;
                }
                self.status.clear();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn poll_game(&mut self) -> Result {
        if let (Some(s), Some(tv)) = (&mut self.steam, &self.tv) {
            let was_placed = s.placed;
            match s.poll(&tv.placement) {
                Ok(true) => {
                    if !was_placed && s.placed {
                        tv.placement.hide();
                        self.status.clear();
                        self.update_ui();
                    }
                    return Ok(());
                }
                Ok(false) => {
                    self.parked_steam = self.steam.take().filter(steam::Session::can_resume);
                    self.status.clear();
                    return self.set_mode(Mode::Launcher);
                }
                Err(error) => {
                    if let Some(s) = self.steam.take() {
                        s.minimize();
                    }
                    self.set_mode(Mode::Launcher)?;
                    return Err(error);
                }
            }
        }
        let Some(game) = &mut self.running_game else {
            return Ok(());
        };
        if game.primary_tv.is_some() && game.follow.is_some() {
            game.follow_game();
        }
        let finished = if game.primary_tv.is_some() {
            match game.primary_finished() {
                Ok(done) => done,
                Err(error) => {
                    self.running_game = None;
                    self.return_from_primary();
                    return Err(error.into());
                }
            }
        } else {
            false
        };
        if let Some(layout) = &mut game.primary_tv {
            if finished {
                layout.restore()?;
                let source = game.source.clone();
                self.running_game = None;
                self.return_from_primary();
                if ac2::matches(&source) {
                    ac2::restore()?;
                }
                if rdr::is_rdr(&source) {
                    rdr::restore()?;
                }
            } else if !layout.is_primary().unwrap_or(false) {
                self.minimize_tv_window()?;
            } else {
                let windows = game.windows();
                if !ac2::matches(&game.source)
                    && let Some(screen) = display::connected(&self.center)
                        .into_iter()
                        .find(|d| d.primary && d.id == game.display)
                {
                    game.update_pointer_target(&windows, &screen.handle);
                }
                if let Some(&(w, _)) = windows.first()
                    && game.placed_window != w
                {
                    let initial = !game.owns_window()
                        || unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(
                                game.placed_window,
                            ) == 0
                        };
                    game.placed_window = w;
                    if initial {
                        unsafe {
                            SetForegroundWindow(w);
                        }
                    }
                }
            }
            return Ok(());
        }
        if game.follow_game() {
            self.desktop = None;
            self.status = format!("Запускаю «{}»…", game.name);
            self.update_ui();
            return Ok(());
        }
        match game.child.try_wait() {
            Ok(Some(_)) if game.launcher && game.owns_window() && self.desktop.is_some() => {}
            Ok(Some(_))
                if !game.child.members()?.is_empty()
                    && game.follow.is_some()
                    && game.started.elapsed() < game::WINDOW_TIMEOUT => {}
            Ok(Some(_)) if game.follow.is_none() && !game.child.members()?.is_empty() => {}
            Ok(Some(exit)) => {
                self.status = if game.placed_window.is_null()
                    && steam_game::app_id(&game.source).is_some()
                {
                    format!(
                        "Steam завершил запуск «{}» до появления игрового окна.",
                        game.name
                    )
                } else if game.placed_window.is_null() {
                    format!(
                        "«{}» завершилась до размещения окна ({exit}). Проверь, что .exe запускает само игровое окно.",
                        game.name
                    )
                } else {
                    format!("«{}» закрыта.", game.name)
                };
                self.desktop = None;
                let restore = rdr::is_rdr(&game.source);
                if ac2::matches(&game.source)
                    && let Err(e) = ac2::restore()
                {
                    self.status = format!("Не удалось вернуть параметры экрана AC II: {e}");
                }
                self.running_game = None;
                if restore && let Err(e) = rdr::restore() {
                    self.status = format!("Не удалось вернуть параметры экрана RDR2: {e}");
                }
                if self.mode == Mode::Game {
                    return self.set_mode(Mode::Launcher);
                }
                self.update_ui();
                return Ok(());
            }
            Ok(None) => {}
            Err(error) => {
                self.desktop = None;
                self.running_game = None;
                if self.mode == Mode::Game {
                    self.set_mode(Mode::Launcher)?;
                }
                return Err(error.into());
            }
        }
        if game.launcher
            && self.desktop.is_none()
            && self.mode == Mode::Launcher
            && (self.controller_connected || !self.settings.controller_enabled)
            && let Some(tv) = &mut self.tv
            && tv.placement.is_visible_on_tv()
        {
            let win = game.launcher_window();
            if !win.is_null() {
                tv.keyboard = false;
                self.desktop = Some(apps::Session::launcher(win, tv)?);
                game.placed_window = win;
                self.status.clear();
                self.update_ui();
            } else if game.started.elapsed() >= game::WINDOW_TIMEOUT {
                self.running_game = None;
                return Err("Не удалось найти окно VODKA. Проверь, запустился ли лаунчер.".into());
            }
            return Ok(());
        }
        if game.launcher {
            return Ok(());
        }
        if self.mode == Mode::Game
            && game.is_application()
            && game.owns_window()
            && unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
                IsIconic(game.placed_window) != 0 || IsWindowVisible(game.placed_window) == 0
            }
        {
            return self.set_mode(Mode::Launcher);
        }
        let windows = game.windows();
        if windows.is_empty() {
            game.clear_layer();
            if self.mode == Mode::Game
                && game.owns_window()
                && unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(game.placed_window) != 0
                }
            {
                if let Some(menu) = &mut game.menu {
                    menu.release();
                }
                self.parked.push(self.running_game.take().unwrap());
                self.status.clear();
                return self.set_mode(Mode::Launcher);
            }
            if game.placed_window.is_null()
                && !game.warned
                && game.started.elapsed() >= game::WINDOW_TIMEOUT
            {
                game.warned = true;
                self.status = format!("Ожидаю окно «{}»…", game.name);
                self.update_ui();
            }
            return Ok(());
        }
        let target = self
            .settings
            .tv_path
            .as_deref()
            .and_then(|path| topology::active_source(path).ok().flatten());
        let displays = display::connected(&self.center);
        let Some(display) = displays.iter().find(|d| {
            !d.primary
                && d.id == game.display
                && Some(&d.id) == target.as_ref()
                && (!self.settings.controller_enabled || self.controller_connected)
        }) else {
            game.minimize();
            return Ok(());
        };
        let mut first = std::ptr::null_mut::<std::ffi::c_void>();
        let mut placed = Vec::new();
        for (window, pid) in windows {
            if game::place_window(window, &display.handle) {
                placed.push((window, pid));
                if first.is_null() {
                    first = window;
                }
            } else {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                        window,
                        windows_sys::Win32::UI::WindowsAndMessaging::SW_MINIMIZE,
                    );
                }
            }
        }
        let dialog = game.update_pointer_target(&placed, &display.handle);
        if self.mode == Mode::Launcher && !dialog.is_null() {
            first = dialog;
        }
        if matches!(self.mode, Mode::Launcher | Mode::Game)
            && let Some(tv) = &self.tv
            && tv.display == game.display
            && tv.placement.is_visible_on_tv()
        {
            tv.placement.keep_above_desktop()?;
            // Raise the dialog last so it stays above the other game windows.
            placed.sort_by_key(|(window, _)| *window == dialog);
            game.layer_windows(&placed);
        }
        if first.is_null() {
            game.placed_window = std::ptr::null_mut();
            self.status = "Windows не разрешила перенести игру на ТВ. Окно свёрнуто.".into();
            self.update_ui();
        } else if game.placed_window != first {
            let first_game_window = game.placed_window.is_null();
            game.placed_window = first;
            self.status = format!("«{}» открыта на ТВ.", game.name);
            if self.mode == Mode::Launcher {
                self.set_mode(Mode::Game)?;
                unsafe {
                    SetForegroundWindow(first);
                }
                return Ok(());
            }
            if first_game_window && self.mode == Mode::Game {
                unsafe {
                    SetForegroundWindow(first);
                }
            }
            self.update_ui();
        }
        Ok(())
    }

    fn control_game_dialog(&self, motion: Option<(i32, i32)>) -> bool {
        let Some(tv) = &self.tv else { return false };
        if tv.keyboard || !matches!(self.mode, Mode::Launcher | Mode::Game) {
            return false;
        }
        let dialog = if let Some(session) = &self.desktop {
            session.popup()
        } else if let Some(game) = &self.running_game
            && game.display == tv.display
        {
            game.pointer_target()
        } else {
            return false;
        };
        if dialog.is_null() {
            return false;
        }
        let bounds = if self.primary_game() {
            let Some(screen) = display::connected(&self.center)
                .into_iter()
                .find(|d| d.primary && d.id == tv.display)
            else {
                return false;
            };
            let size = screen.handle.size();
            windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: size.width as i32,
                bottom: size.height as i32,
            }
        } else {
            if !tv.placement.is_visible_on_tv() {
                return false;
            }
            let Ok(bounds) = tv.placement.checked_bounds() else {
                return false;
            };
            bounds
        };
        if motion != Some((0, 0))
            && let Some(rect) = game::input_rect(dialog, bounds)
        {
            game::dialog_input(dialog, rect, motion);
        }
        true
    }

    fn error(&mut self, error: Box<dyn Error>) {
        self.status = error.to_string();
        self.update_ui();
    }
}

fn local_ui<'a>(
    context: &'a mut WebContext,
    page: &'static str,
    origin: &'static str,
    html: &str,
) -> WebViewBuilder<'a> {
    let html = html.as_bytes().to_vec();
    let path = format!("/{page}");
    WebViewBuilder::new_with_web_context(context)
        .with_https_scheme(true)
        .with_custom_protocol("pcstation".to_owned(), move |_, request| {
            if request.uri().path() != path {
                let mut response = Response::new(Cow::Borrowed(&[][..]));
                *response.status_mut() = wry::http::StatusCode::NOT_FOUND;
                return response;
            }
            let mut response = Response::new(Cow::Owned(html.clone()));
            response.headers_mut().insert("content-type", "text/html; charset=utf-8".parse().unwrap());
            response.headers_mut().insert(
                "content-security-policy",
                "default-src 'none'; img-src data: https://*.googleusercontent.com https://*.ytimg.com https://*.ggpht.com; script-src 'unsafe-inline'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'".parse().unwrap(),
            );
            response
        })
        .with_url(format!("pcstation://local/{page}"))
        .with_navigation_handler(move |address| address == origin)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
}

fn browser_url(address: &str) -> Result<Url> {
    let address = address.trim();
    if address.is_empty() {
        return Err("Введи адрес сайта.".into());
    }
    let host = address.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = host
        .split_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    let scheme = address.contains("://")
        || host.split_once(':').is_some_and(|(prefix, _)| {
            matches!(
                prefix.to_ascii_lowercase().as_str(),
                "javascript" | "file" | "data" | "about" | "http" | "https" | "vbscript"
            )
        });
    if !scheme
        && (address.contains(char::is_whitespace)
            || (!host.contains('.') && host != "localhost" && !host_port)
            || host.ends_with('.')
            || host.starts_with('.'))
    {
        return Ok(Url::parse_with_params(
            "https://www.google.com/search",
            [("q", address)],
        )?);
    }
    let parsed = if scheme {
        Url::parse(address)?
    } else {
        Url::parse(&format!("https://{address}"))?
    };
    if matches!(parsed.scheme(), "http" | "https") && parsed.has_host() {
        Ok(parsed)
    } else {
        Err("Поддерживаются адреса HTTP и HTTPS.".into())
    }
}

fn http_url(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}

struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        // The handle returned by CreateMutexW is owned by this guard.
        unsafe { CloseHandle(self.0) };
    }
}

fn run() -> Result {
    let background = std::env::args_os().skip(1).any(|arg| arg == "--background");
    let show_message = unsafe { RegisterWindowMessageW(w!("PCstation.ShowCenter.2026")) };
    if show_message == 0 {
        return Err(io::Error::last_os_error().into());
    }
    // Keep a session-local named handle alive while this process owns the desktop integration.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, w!("Local\\PCstation.Desktop.2026")) };
    let last_error = unsafe { GetLastError() };
    if handle.is_null() {
        return Err(io::Error::from_raw_os_error(last_error as i32).into());
    }
    let instance = Instance(handle);
    if last_error == ERROR_ALREADY_EXISTS {
        if !background {
            let existing = unsafe { FindWindowW(std::ptr::null(), w!("PCstation")) };
            if !existing.is_null() {
                unsafe { PostMessageW(existing, show_message, 0, 0) };
            }
        }
        return Ok(());
    }
    let raw = Rc::new(RefCell::new(controller::RawInput::default()));
    let mut event_builder = EventLoopBuilder::<Action>::with_user_event();
    let hook = Rc::clone(&raw);
    let event_proxy: Rc<RefCell<Option<EventLoopProxy<Action>>>> = Rc::default();
    let hook_proxy = Rc::clone(&event_proxy);
    event_builder.with_msg_hook(move |message| {
        // Tao supplies a valid Windows MSG pointer for the duration of this hook.
        let message = unsafe { &*message.cast::<MSG>() };
        if let Some(proxy) = hook_proxy.borrow().as_ref() {
            if message.message == show_message {
                let _ = proxy.send_event(Action::ShowCenter);
                return true;
            }
            if message.message == WM_TIMER && message.wParam == CONTROLLER_TIMER {
                let _ = proxy.send_event(Action::PollController);
                return true;
            }
            hook.borrow_mut().message(message, |event| {
                let _ = proxy.send_event(Action::Pad(event));
            });
        }
        // Allow Win32 to dispatch the message normally, including Raw Input cleanup.
        false
    });
    let events = event_builder.build();
    let proxy = events.create_proxy();
    *event_proxy.borrow_mut() = Some(proxy.clone());
    let mut app = App::new(&events, proxy.clone(), background)?;
    let mut tray = match tray::create(proxy.clone()) {
        Ok(tray) => Some(tray),
        Err(error) => {
            app.center.set_visible(true);
            app.status = format!("Не удалось добавить значок в трей. {error}");
            None
        }
    };
    let hwnd = app.center.hwnd() as _;
    if let Err(error) = raw.borrow_mut().register(hwnd) {
        app.controller_error = true;
        app.status = format!("Не удалось включить ввод DualSense. {error}");
    } else if unsafe {
        SetTimer(
            hwnd,
            CONTROLLER_TIMER,
            CONTROLLER_POLL_INTERVAL.as_millis() as u32,
            None,
        )
    } == 0
    {
        app.controller_error = true;
        app.status = "Не удалось запустить фоновую проверку DualSense.".into();
    }
    let start = Instant::now();
    if app.settings.controller_enabled && !app.controller_error {
        app.disconnect_at = Some(start + DISCONNECT_DELAY);
    }
    events.run(move |event, target, control_flow| {
        let _instance = &instance;
        let result = match event {
            Event::UserEvent(Action::Pad(event)) => app.handle_pad(event, target),
            Event::UserEvent(Action::PollController) => {
                app.refresh_parked();
                if matches!(
                    app.mode,
                    Mode::Launcher | Mode::Browser | Mode::Dark | Mode::Game
                ) && app.desktop.is_none()
                    && app.wake_retry.is_none()
                    && app
                        .tv
                        .as_ref()
                        .is_some_and(|tv| !tv.placement.is_visible_on_tv())
                    && let Err(e) = app.tv_placement_lost()
                {
                    app.error(e);
                }
                if let (Some(session), Some(tv)) = (&mut app.desktop, &app.tv) {
                    let pending = !session.ready();
                    let result = session.poll(tv);
                    if pending && session.ready() && matches!(result, Ok(true)) {
                        app.status.clear();
                        app.update_ui();
                    }
                    if !matches!(result, Ok(true)) {
                        if app.running_game.as_ref().is_some_and(|g| g.launcher) {
                            if let Some(game) = &mut app.running_game
                                && !game.follow_game()
                            {
                                // The launcher may hide or replace its window before spawning the game.
                                game.started = Instant::now();
                                game.placed_window = std::ptr::null_mut();
                            }
                            app.status.clear();
                        }
                        if let Some(session) = app.desktop.take()
                            && session.name != "VODKA"
                            && session.minimized()
                        {
                            app.parked_apps.insert(session.name, session);
                        }
                        if let Err(e) = result {
                            app.error(e);
                        }
                        app.update_ui();
                    }
                }
                let event = raw.borrow_mut().refresh();
                event.map_or(Ok(()), |event| app.handle_pad(event, target))
            }
            Event::UserEvent(Action::WakeDisplay) => app.finish_wake(target),
            Event::UserEvent(Action::TvPlacementLost) => app.tv_placement_lost(),
            Event::UserEvent(Action::ShowCenter) => {
                app.center.set_visible(true);
                app.center.set_minimized(false);
                app.center.set_focus();
                Ok(())
            }
            Event::UserEvent(Action::Voice(id, result)) => {
                if app.mode == Mode::Browser
                    && app.voice.as_ref().is_some_and(|(active, _)| *active == id)
                    && let Some(tv) = &app.tv
                    && tv.keyboard
                    && !tv.google_prompt
                {
                    if result.get("processing").is_none() {
                        app.voice = None;
                    }
                    let _ = tv
                        .ui
                        .evaluate_script(&format!("window.voiceResult?.({id},{result})"));
                }
                Ok(())
            }
            Event::UserEvent(Action::Tv(TvCommand::Music { key })) => app.music_control(&key),
            Event::UserEvent(Action::MusicState(window, data)) => {
                let home = app.at_home();
                if let Some(tv) = &mut app.tv
                    && tv.window.id() == window
                    && tv.browsers.contains_key(&MUSIC_TAB)
                    && (home
                        || (app.mode == Mode::Browser
                            && tv.active_tab == MUSIC_TAB
                            && !tv.keyboard))
                    && !tv.google_prompt
                {
                    if let Some((id, since)) = &tv.pending_track {
                        if since.elapsed() >= Duration::from_secs(20) {
                            tv.pending_track = None;
                        } else if data["watchId"].as_str() == Some(id) && data["ready"] == true {
                            if data["playing"] != true
                                && let Some(view) = tv.browsers.get(&MUSIC_TAB)
                            {
                                let _ = pointer::play_selected(view, id);
                            }
                            tv.pending_track = None;
                        }
                    }
                    let video = data["video"].as_bool().unwrap_or(false);
                    if !home && !tv.music_site && video != tv.music_video {
                        tv.music_video = video;
                        if let Some(view) = tv.active_browser() {
                            let _ = view.set_bounds(tv.browser_bounds());
                        }
                    }
                    let _ = tv
                        .ui
                        .evaluate_script(&format!("window.musicState?.({data})"));
                }
                Ok(())
            }
            Event::UserEvent(Action::Location(window, tab, url)) => {
                if app.mode == Mode::Browser
                    && let Some(tv) = &app.tv
                    && tv.window.id() == window
                    && tv.active_tab == tab
                {
                    let _ = tv
                        .ui
                        .evaluate_script(&format!("window.showLocation?.({})", json!(url)));
                }
                Ok(())
            }
            Event::UserEvent(Action::Wifi(label)) => {
                app.wifi = label;
                if app.mode == Mode::Launcher {
                    app.update_ui();
                }
                Ok(())
            }
            Event::UserEvent(Action::EditField(window, tab)) => {
                if app.mode == Mode::Browser
                    && let Some(tv) = &app.tv
                    && tv.window.id() == window
                    && tv.active_tab == tab
                    && !tv.google_prompt
                    && tv.placement.is_visible_on_tv()
                {
                    let _ = tv.ui.evaluate_script("window.editField?.()");
                }
                Ok(())
            }
            Event::UserEvent(Action::Quit) => {
                if app.primary_game() {
                    let _ = app.minimize_tv_window();
                }
                app.xbox = None;
                app.desktop = None;
                drop(tray.take());
                *control_flow = ControlFlow::Exit;
                return;
            }
            Event::UserEvent(action) => {
                let result = match action {
                    Action::Update(message) => {
                        if app.updater.receive(
                            message,
                            app.update_blocked(),
                            !app.center.is_visible(),
                        ) {
                            drop(tray.take());
                            *control_flow = ControlFlow::Exit;
                            return;
                        }
                        Ok(())
                    }
                    Action::Center(command) => app.handle_center(command, target),
                    Action::RumbleTestDone(ok) => {
                        app.testing_rumble = false;
                        if ok {
                            Ok(())
                        } else {
                            Err("Не удалось отправить вибрацию. Переподключи DualSense.".into())
                        }
                    }
                    Action::Tv(command) => app.handle_tv(command, target),
                    Action::PanelResult(display, data) => {
                        if let Some(tv) = &app.tv
                            && tv.display == display
                        {
                            let _ = tv
                                .ui
                                .evaluate_script(&format!("window.panelResult?.({data})"));
                        }
                        Ok(())
                    }
                    Action::Pad(_)
                    | Action::PollController
                    | Action::WakeDisplay
                    | Action::TvPlacementLost
                    | Action::ShowCenter
                    | Action::Wifi(_)
                    | Action::Voice(..)
                    | Action::Location(..)
                    | Action::MusicState(..)
                    | Action::EditField(..)
                    | Action::Quit => {
                        unreachable!()
                    }
                };
                app.update_ui();
                result
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                window_id,
                ..
            } => {
                if window_id == app.center.id() {
                    if tray.is_none() {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    app.center.set_visible(false);
                    Ok(())
                } else {
                    app.set_mode(Mode::Hidden)
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                window_id,
                ..
            } => {
                if let Some(tv) = &app.tv
                    && window_id == tv.window.id()
                    && let Some(browser) = tv.active_browser()
                {
                    let _ = browser.set_bounds(tv.browser_bounds());
                }
                Ok(())
            }
            Event::MainEventsCleared => {
                app.updater.tick(&app.proxy);
                let now = Instant::now();
                if let Some(menu) = app.running_game.as_mut().and_then(|g| g.menu.as_mut())
                    && menu.deadline().is_some_and(|time| time <= now)
                {
                    menu.release();
                }
                let disconnected = if app.disconnect_at.is_some_and(|deadline| now >= deadline) {
                    app.disconnect_controller()
                } else {
                    Ok(())
                };
                if let Some((deadline, attempts)) = app.wake_retry
                    && now >= deadline
                {
                    app.wake_retry = Some((now + POLL_INTERVAL, attempts));
                    let _ = proxy.send_event(Action::WakeDisplay);
                }
                if (app.steam.is_some() || app.running_game.is_some()) && now >= app.next_poll {
                    app.next_poll =
                        now + if app.steam.as_ref().is_some_and(|s| !s.placed)
                            || app.running_game.as_ref().is_some_and(|g| {
                                g.placed_window.is_null()
                                    && g.started.elapsed() < game::WINDOW_TIMEOUT
                            }) {
                            Duration::from_millis(25)
                        } else {
                            POLL_INTERVAL
                        };
                    app.poll_game().and(disconnected)
                } else {
                    disconnected
                }
            }
            _ => Ok(()),
        };
        if app.running_game.is_none() {
            app.xbox = None;
        }
        let forward = app.xbox.is_some() && app.game_accepts_xbox();
        app.output_device = raw.borrow().output_device();
        raw.borrow_mut().set_forwarding(forward);
        if let Some(pad) = &mut app.xbox {
            pad.set_output(if forward { app.output_device } else { None });
        }
        if !forward
            && let Some(pad) = &mut app.xbox
            && let Err(error) = pad.update(Default::default())
        {
            app.xbox = None;
            app.error(error.into());
        }
        if let Err(error) = result {
            app.error(error);
        }
        *control_flow = app
            .disconnect_at
            .into_iter()
            .chain((app.steam.is_some() || app.running_game.is_some()).then_some(app.next_poll))
            .chain(app.updater.deadline())
            .chain(app.wake_retry.map(|(deadline, _)| deadline))
            .chain(
                app.running_game
                    .as_ref()
                    .and_then(|g| g.menu.as_ref()?.deadline()),
            )
            .min()
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
    });
}

fn main() -> io::Result<()> {
    if let Err(error) = run() {
        let message: Vec<u16> = format!("Не удалось открыть PCstation.\n\n{error}")
            .encode_utf16()
            .chain([0])
            .collect();
        let title: Vec<u16> = "PCstation".encode_utf16().chain([0]).collect();
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_ICONERROR,
            );
        }
        return Err(io::Error::other(error.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod browser_tests {
    use super::*;

    #[test]
    #[ignore = "requires WebView2 in an interactive Windows session"]
    fn tile_close_requires_confirmation() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PM_REMOVE, PeekMessageW, TranslateMessage,
        };
        let events = EventLoopBuilder::<Action>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new()
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1280, 720))
            .build(&events)
            .unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let html = include_str!("../frontend/dist/tv.html").replace(
            "</body>",
            r#"<script>
          const home = {home:true, games:['Demo'], running:[true], gamepad:true, wifi:''};
          window.setState(home);
          const keys = (...list) => list.forEach(k => window.gamepad(k));
          keys('ArrowLeft', ...Array(5).fill('ArrowDown'), 'Enter');
          const options = document.getElementById('options');
          const pages = new Set();
          for (let i = 0; i < 6; i++) {
            pages.add(options.querySelector('dl').ariaLabel);
            if (options.scrollHeight > options.clientHeight + 1) throw Error('guide overflow');
            keys('ArrowRight');
          }
          if (pages.size !== 6) throw Error('missing guide pages');
          keys('ArrowLeft', 'Enter', 'GamepadBack', 'GamepadBack');
          if (document.body.hasAttribute('data-menu')) throw Error('guide did not close');
          keys('CloseTile', 'CloseTile');
          if (document.activeElement.textContent !== 'Отмена') throw Error('unsafe default');
          keys('Enter', 'CloseTile', 'ArrowRight', 'GamepadBack');
          if (document.querySelector('dialog')) throw Error('cancel failed');
          keys('CloseTile', 'ArrowRight');
          window.setState({...home, running:[false]});
          if (document.querySelector('dialog')) throw Error('stale confirmation');
          window.ipc.postMessage('safe');
          window.setState(home);
          keys('CloseTile', 'ArrowRight', 'Enter');
          window.setState({...home,update:{tag:'v2.0.0',prompt:true}});
          if(document.activeElement.textContent!=='Позже') throw Error('update default');
          keys('GamepadBack');
          window.setState(home);
          window.setState({...home,update:{tag:'v2.0.0',prompt:true}});
          keys('ArrowRight','Enter');
          window.ipc.postMessage('done');
        </script></body>"#,
        );
        let _view = WebViewBuilder::new()
            .with_html(html)
            .with_ipc_handler(move |req| {
                let _ = send.send(req.body().clone());
            })
            .build(&window)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut messages = Vec::new();
        loop {
            while let Ok(message) = receive.try_recv() {
                if message == "done" {
                    assert_eq!(
                        messages,
                        [
                            "safe",
                            r#"{"action":"close_tile","index":0,"name":"Demo"}"#,
                            r#"{"action":"update","request":"later"}"#,
                            r#"{"action":"update","request":"install"}"#
                        ]
                    );
                    return;
                }
                if message == "safe"
                    || message.contains("close_tile")
                    || message.contains("\"update\"")
                    || message.contains("\"play\"")
                {
                    messages.push(message);
                }
            }
            assert!(Instant::now() < deadline, "WebView timed out: {messages:?}");
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    #[test]
    #[ignore = "requires WebView2 in an interactive Windows session"]
    fn browser_and_shortcut_keep_separate_pages() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PM_REMOVE, PeekMessageW, TranslateMessage,
        };
        let events = EventLoopBuilder::<Action>::with_user_event()
            .with_any_thread(true)
            .build();
        let proxy = events.create_proxy();
        let window = WindowBuilder::new()
            .with_visible(false)
            .with_inner_size(LogicalSize::new(900, 600))
            .build(&events)
            .unwrap();
        let mut context = WebContext::new(None);
        let mut tv = Tv {
            placement: tv_window::TvWindow::new(window.hwnd() as _, proxy.clone()).unwrap(),
            ui: WebViewBuilder::new().with_html("").build(&window).unwrap(),
            window,
            browsers: HashMap::new(),
            active_tab: BrowserTab::Browser,
            music_site: false,
            music_video: false,
            pending_track: None,
            keyboard: false,
            google_prompt: false,
            google_offer_shown: false,
            cursor: None,
            display: String::new(),
        };
        let evaluate = |view: &WebView, script: &str| {
            let (send, receive) = std::sync::mpsc::channel();
            view.evaluate_script_with_callback(script, move |result| {
                let _ = send.send(result);
            })
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(result) = receive.try_recv() {
                    return result;
                }
                assert!(Instant::now() < deadline, "WebView script timed out");
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        };
        tv.select_browser(&mut context, &proxy, BrowserTab::Shortcut(0), None)
            .unwrap();
        let view = tv.active_browser().unwrap();
        evaluate(
            view,
            "document.title = 'video'; document.body.style.height='3000px'; scrollTo(0, 420)",
        );
        assert_eq!(evaluate(view, "scrollY"), "420");
        tv.select_browser(&mut context, &proxy, BrowserTab::Browser, None)
            .unwrap();
        let view = tv.active_browser().unwrap();
        assert_eq!(evaluate(view, "document.title"), "\"\"");
        evaluate(view, "document.title = 'search'");
        tv.select_browser(&mut context, &proxy, MUSIC_TAB, None)
            .unwrap();
        let music = tv.active_browser().unwrap();
        let bounds = tv.browser_bounds();
        let pos = bounds.position.to_physical::<i32>(tv.window.scale_factor());
        let size = bounds.size.to_physical::<i32>(tv.window.scale_factor());
        assert!(pos.x + size.width <= 0);
        music.set_visible(true).unwrap();
        assert_eq!(evaluate(music, "location.href"), "\"about:blank\"");
        evaluate(
            music,
            r#"document.title = 'music';
            const levels = new Map();
            Object.defineProperty(window,"localStorage",{value:{getItem:k=>levels.get(k)??null,setItem:(k,v)=>levels.set(k,v)}});
            document.body.innerHTML = `<ytmusic-player><video></video></ytmusic-player><ytmusic-player-bar>
              <button class="next-button" onclick="document.title='next'"></button>
              <button class="previous-button" onclick="document.title='previous'"></button>
              <a href="https://music.youtube.com/watch?v=abcdefghijk"></a>
              <span class="title">Demo</span><button id="play-pause-button" onclick="document.title='toggle'"></button>
            </ytmusic-player-bar>
            <ytmusic-responsive-list-item-renderer><div class="title">
              <a href="https://music.youtube.com/watch?v=abcdefghijk" onclick="document.title='chosen';return false">Example</a>
            </div></ytmusic-responsive-list-item-renderer>`"#,
        );
        // Local fixture only, no service requests or media.
        let script =
            include_str!("../frontend/dist/music.js").replace("https://music.youtube.com", "null");
        evaluate(
            music,
            &include_str!("../frontend/dist/music-volume.js")
                .replace("https://music.youtube.com", "null"),
        );
        let info = evaluate(music, &format!("({script})('status', false)"));
        let data: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(data["title"], "Demo");
        assert_eq!(data["id"], "abcdefghijk");
        assert_eq!(
            evaluate(music, &format!("({script})('quieter', false).volume")),
            "99"
        );
        assert_eq!(
            evaluate(music, &format!("({script})('louder', false).volume")),
            "100"
        );
        assert_eq!(data["tracks"][0]["id"], "abcdefghijk");
        for key in ["previous", "next", "toggle"] {
            evaluate(music, &format!("({script})('{key}', true, true)"));
            assert_eq!(evaluate(music, "document.title"), json!(key).to_string());
        }
        evaluate(music, &format!("({script})('volume:38',false)"));
        evaluate(music, &format!("({script})('quieter',true,true)"));
        assert_eq!(
            evaluate(
                music,
                r#"(() => {
            const replacement = document.createElement('video');
            document.querySelector('video').replaceWith(replacement);
            replacement.dispatchEvent(new Event('loadedmetadata'));
            return Math.round(replacement.volume * 100);
        })()"#
            ),
            "37"
        );
        evaluate(
            music,
            r#"const player = document.querySelector('video');
            player.dispatchEvent(new Event('playing'));
            player.volume = 1;"#,
        );
        assert_eq!(evaluate(music, "Math.round(player.volume * 100)"), "37");
        for (initial, key, expected) in [(0, "quieter", "0"), (100, "louder", "100")] {
            evaluate(music, &format!("({script})('volume:{initial}',false)"));
            assert_eq!(
                evaluate(music, &format!("({script})('{key}',false).volume")),
                expected
            );
        }
        evaluate(music, &format!("({script})('toggle', false)"));
        assert_eq!(evaluate(music, "document.title"), "\"toggle\"");
        evaluate(
            music,
            r#"document.querySelector('.title a').addEventListener('click', () => {
            window.wasGesture = navigator.userActivation.isActive;
            const canvas = document.createElement('canvas');
            player.srcObject = canvas.captureStream(1);
            canvas.getContext('2d').fillRect(0,0,20,20);
            player.play().then(() => window.started = true);
        })"#,
        );
        pointer::music_gesture(music, &format!("({script})('track:abcdefghijk', false)")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while evaluate(music, "window.started === true") != "true" {
            assert!(Instant::now() < deadline, "Silent test video did not start");
        }
        assert_eq!(evaluate(music, "window.wasGesture"), "true");
        evaluate(
            music,
            "player.pause(); player.srcObject.getTracks().forEach(t => t.stop())",
        );
        assert_eq!(evaluate(music, "document.title"), "\"chosen\"");
        tv.select_browser(&mut context, &proxy, BrowserTab::Shortcut(0), None)
            .unwrap();
        let view = tv.active_browser().unwrap();
        assert_eq!(evaluate(view, "document.title"), "\"video\"");
        assert_eq!(evaluate(view, "scrollY"), "420");
        tv.select_browser(&mut context, &proxy, BrowserTab::Browser, None)
            .unwrap();
        assert_eq!(
            evaluate(tv.active_browser().unwrap(), "document.title"),
            "\"search\""
        );
        tv.select_browser(&mut context, &proxy, MUSIC_TAB, None)
            .unwrap();
        assert_eq!(
            evaluate(tv.active_browser().unwrap(), "document.title"),
            "\"chosen\""
        );

        let (sender, receiver) = std::sync::mpsc::channel();
        let panel = WebViewBuilder::new()
            .with_html(include_str!("../frontend/dist/tv.html").replace("<head>", r#"<head><script>
              const store = new Map();
              Object.defineProperty(window,"localStorage",{value:{getItem:k=>store.get(k),setItem:(k,v)=>store.set(k,v)}});
            </script>"#))
            .with_ipc_handler(move |request| {let _ = sender.send(request.into_body());})
            .build(&tv.window)
            .unwrap();
        evaluate(
            &panel,
            r#"window.setState({browser:true, music:true, games:[], home:false, wifi:'', gamepad:true, keyboard:false})"#,
        );
        assert_eq!(
            evaluate(
                &panel,
                "!!document.querySelector('aside[aria-label=\"YouTube Music\"]')"
            ),
            "true"
        );
        evaluate(&panel, "window.gamepad('ArrowDown')");
        assert_eq!(
            evaluate(
                &panel,
                "document.querySelector('aside[aria-label=\"YouTube Music\"] [data-selected=true]')?.getAttribute('aria-label')"
            ),
            "\"Воспроизвести\""
        );
        evaluate(&panel, "window.gamepad('Triangle')");
        assert_eq!(
            evaluate(&panel, "document.querySelector('#address')?.placeholder"),
            "\"Трек, исполнитель или альбом\""
        );
        evaluate(
            &panel,
            r#"window.setState({browser:false, musicActive:true, games:['Demo'], home:true, wifi:'', gamepad:true, keyboard:false})"#,
        );
        evaluate(
            &panel,
            r#"window.musicState({id:'abcdefghijk', title:'Example', artist:'Test', tracks:[], volume:60})"#,
        );
        assert_eq!(
            evaluate(
                &panel,
                r#"document.querySelector('[aria-label="Мини-плеер"] strong')?.textContent"#
            ),
            "\"Example\""
        );
        evaluate(
            &panel,
            "window.gamepad('Music:favorite');window.gamepad('Music:next')",
        );
        assert_eq!(
            evaluate(
                &panel,
                r#"JSON.parse(localStorage.getItem('pcstation.music.favorites'))[0].id"#
            ),
            "\"abcdefghijk\""
        );
        assert!(
            receiver
                .try_iter()
                .any(|message| message.contains(r#""key":"next""#))
        );
    }

    #[test]
    fn search_and_navigation() {
        let search = browser_url("игры & кино").unwrap();
        assert_eq!(search.query_pairs().next().unwrap().1, "игры & кино");
        assert_eq!(
            browser_url("example.org").unwrap().as_str(),
            "https://example.org/"
        );
        for phrase in [
            "кино: что посмотреть",
            "погода в Москве.",
            "rust",
            "1.5 часа",
            "site:example.org игры",
        ] {
            assert_eq!(
                browser_url(phrase).unwrap().query_pairs().next().unwrap().1,
                phrase
            );
        }
        assert!(browser_url("file:///C:/test").is_err());
        assert!(browser_url("javascript:alert(1)").is_err());
    }
}
