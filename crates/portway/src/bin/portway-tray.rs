//! The Windows tray app: the forwarder, and a menu to steer it.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("portway-tray runs only on Windows; use portway --daemon here");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    app::main();
}

#[cfg(windows)]
mod app {
    use std::ffi::OsStr;
    use std::fs::OpenOptions;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::IntoRawHandle;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use portway::tray::clients::Client;
    use portway::tray::forwarder::{self, Forwarder};
    use portway::tray::settings;
    use portway::{logfmt, store};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
    use windows_registry::CURRENT_USER;
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};
    use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MB_ICONINFORMATION, MB_ICONWARNING, MB_SETFOREGROUND, MSG,
        MessageBoxW, PostThreadMessageW, TranslateMessage, WM_QUIT,
    };

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_VALUE: &str = "Portway";
    /// `site/logo.svg`, as the 32×32 RGBA pixels the tray takes.
    const ICON: &[u8] = include_bytes!("../tray/icon.rgba");

    fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }

    fn message(text: &str, style: u32) {
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide(text).as_ptr(),
                wide("Portway").as_ptr(),
                style | MB_SETFOREGROUND,
            );
        }
    }

    /// A message on a thread of its own: on this one, its box would hold up
    /// every menu click until it is closed.
    fn notify(text: String, style: u32) {
        std::thread::spawn(move || message(&text, style));
    }

    fn failed(what: &str, reason: &str) {
        logfmt::error(&format!("{what}: {reason}"));
        notify(format!("{what}\n\n{reason}"), MB_ICONWARNING);
    }

    fn autostart() -> bool {
        CURRENT_USER
            .open(RUN_KEY)
            .and_then(|key| key.get_string(RUN_VALUE))
            .is_ok()
    }

    fn set_autostart(on: bool) -> Result<(), String> {
        let key = CURRENT_USER
            .create(RUN_KEY)
            .map_err(|err| err.to_string())?;
        if on {
            let exe = std::env::current_exe().map_err(|err| err.to_string())?;
            key.set_string(RUN_VALUE, format!("\"{}\"", exe.display()))
                .map_err(|err| err.to_string())
        } else if autostart() {
            key.remove_value(RUN_VALUE).map_err(|err| err.to_string())
        } else {
            Ok(())
        }
    }

    /// What the installer asks for. No window: it reads the exit code.
    fn command(name: &str, value: Option<String>, dir: &Path) -> Result<(), String> {
        match name {
            "--init-config" => settings::create(dir, value.as_deref()).map(drop),
            "--autostart" => set_autostart(true),
            "--cleanup" => {
                let undone = Client::ALL.map(Client::disconnect);
                set_autostart(false)?;
                undone.into_iter().collect()
            }
            _ => Err(format!("unknown argument {name}")),
        }
    }

    /// There is no console, so stderr, where every log line and panic goes,
    /// becomes the log file.
    fn log_to(path: &Path) {
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
            // SAFETY: the handle is given up here and stays open for good.
            unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) };
        }
    }

    pub fn main() {
        let dir = match store::data_dir(None).and_then(|dir| {
            store::ensure_dir(&dir)?;
            Ok(dir)
        }) {
            Ok(dir) => dir,
            Err(err) => {
                message(&err, MB_ICONWARNING);
                std::process::exit(1);
            }
        };
        log_to(&dir.join(store::LOG_FILE));

        let mut args = std::env::args().skip(1);
        if let Some(name) = args.next() {
            if let Err(err) = command(&name, args.next(), &dir) {
                logfmt::error(&format!("{name}: {err}"));
                std::process::exit(1);
            }
            return;
        }

        // SAFETY: plain calls; the mutex handle is kept until the process
        // ends, which is what marks this instance as running.
        let running = unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            CreateMutexW(std::ptr::null(), 0, wide("Local\\PortwayTray").as_ptr());
            GetLastError() == ERROR_ALREADY_EXISTS
        };
        if running {
            message(
                "Portway가 이미 실행 중입니다. 작업 표시줄의 트레이 아이콘을 확인하세요.",
                MB_ICONINFORMATION,
            );
            return;
        }
        if let Err(err) = run(dir) {
            logfmt::error(&err);
            message(
                &format!("Portway를 시작하지 못했습니다.\n\n{err}"),
                MB_ICONWARNING,
            );
            std::process::exit(1);
        }
    }

    struct App {
        dir: PathBuf,
        forwarder: Option<Arc<Forwarder>>,
        clients: [(Client, CheckMenuItem); 2],
        autostart: CheckMenuItem,
    }

    fn run(dir: PathBuf) -> Result<(), String> {
        let menu = Menu::new();
        let item = |id: &str, text: &str| MenuItem::with_id(id, text, true, None);
        let check = |id: &str, text: &str| CheckMenuItem::with_id(id, text, true, false, None);
        let clients = Client::ALL.map(|client| {
            (
                client,
                check(client.mount(), &format!("{} 연결", client.name())),
            )
        });
        let autostart = check("autostart", "윈도우 시작 시 자동 실행");
        menu.append_items(&[
            &item("console", "대시보드 열기"),
            &PredefinedMenuItem::separator(),
            &item("config", "설정 파일 열기"),
            &item("reload", "설정 다시 읽기"),
            &PredefinedMenuItem::separator(),
            &clients[0].1,
            &clients[1].1,
            &PredefinedMenuItem::separator(),
            &autostart,
            &item("quit", "종료"),
        ])
        .map_err(|err| err.to_string())?;
        let icon = Icon::from_rgba(ICON.to_vec(), 32, 32).map_err(|err| err.to_string())?;
        let _tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Portway")
            .with_icon(icon)
            .build()
            .map_err(|err| err.to_string())?;

        let mut app = App {
            dir,
            forwarder: None,
            clients,
            autostart,
        };
        if settings::create(&app.dir, None)? {
            app.open_config();
            notify(
                "receiver(맥)의 Tailscale 주소를 설정 파일에 입력하고 저장한 뒤, 트레이 메뉴에서 \"설정 다시 읽기\"를 눌러 주세요."
                    .into(),
                MB_ICONINFORMATION,
            );
        } else {
            app.start();
        }
        app.sync();

        // SAFETY: `msg` is a live MSG that each call fills before it is read.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            // The pointer arrives before the click that opens the menu, so the
            // checks are fresh even when something else edited the files.
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if matches!(event, TrayIconEvent::Enter { .. }) {
                    app.sync();
                }
            }
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id.as_ref() == "quit" {
                    app.quit();
                    return Ok(());
                }
                app.handle(event.id.as_ref());
                app.sync();
            }
        }
        // The console's stop button ends the loop instead.
        app.quit();
        Ok(())
    }

    impl App {
        fn start(&mut self) {
            match Forwarder::start(&self.dir) {
                Ok(forwarder) => {
                    // SAFETY: plain calls; `start` runs on the thread that
                    // reads the messages.
                    let ui = unsafe { GetCurrentThreadId() };
                    forwarder.on_stop(move || {
                        unsafe { PostThreadMessageW(ui, WM_QUIT, 0, 0) };
                    });
                    self.forwarder = Some(Arc::new(forwarder));
                }
                Err(err) => failed(
                    "프록시를 시작하지 못했습니다. 설정을 고친 뒤 \"설정 다시 읽기\"를 눌러 주세요.",
                    &err,
                ),
            }
        }

        /// The checks show what the files and the registry say.
        fn sync(&self) {
            let url = self.client_url();
            for (client, item) in &self.clients {
                item.set_checked(url.as_ref().is_ok_and(|url| client.connected(url)));
            }
            self.autostart.set_checked(autostart());
        }

        /// Where the clients belong: the running forwarder, or the one the
        /// file would start.
        fn client_url(&self) -> Result<String, String> {
            let port = match &self.forwarder {
                Some(forwarder) => forwarder.port(),
                None => forwarder::config(&self.dir)?.port,
            };
            Ok(settings::client_url(port))
        }

        fn open_config(&self) {
            if let Err(err) = open::that_detached(settings::path(&self.dir)) {
                failed("설정 파일을 열지 못했습니다.", &err.to_string());
            }
        }

        fn handle(&mut self, id: &str) {
            match id {
                "console" => {
                    if let Err(err) = self.open_console() {
                        failed("대시보드를 열지 못했습니다.", &err);
                    }
                }
                "config" => self.open_config(),
                "reload" => match &self.forwarder {
                    None => self.start(),
                    // Negotiating with a receiver that is away takes seconds,
                    // and the menu must not freeze for them.
                    Some(forwarder) => {
                        let forwarder = Arc::clone(forwarder);
                        std::thread::spawn(move || {
                            if let Err(err) = forwarder.reload() {
                                failed(
                                    "설정을 다시 읽지 못했습니다. 기존 설정으로 계속 동작합니다.",
                                    &err,
                                );
                            }
                        });
                    }
                },
                "autostart" => {
                    if let Err(err) = set_autostart(!autostart()) {
                        failed("자동 실행 설정을 바꾸지 못했습니다.", &err);
                    }
                }
                _ => {
                    if let Some((client, _)) =
                        self.clients.iter().find(|(client, _)| client.mount() == id)
                        && let Err(err) = self.toggle(*client)
                    {
                        failed(
                            &format!("{} 연결을 바꾸지 못했습니다.", client.name()),
                            &err,
                        );
                    }
                }
            }
        }

        fn open_console(&self) -> Result<(), String> {
            let forwarder = self.forwarder.as_ref().ok_or(
                "프록시가 실행 중이 아닙니다. 설정을 고친 뒤 \"설정 다시 읽기\"를 눌러 주세요.",
            )?;
            // The address carries a sign-in code, so no error repeats it.
            open::that_detached(forwarder.console_url()?).map_err(|err| err.to_string())
        }

        fn toggle(&self, client: Client) -> Result<(), String> {
            let url = self.client_url()?;
            if client.connected(&url) {
                return client.disconnect();
            }
            if !forwarder::config(&self.dir)?
                .upstreams
                .contains_key(client.mount())
            {
                return Err(format!(
                    "설정 파일의 [upstreams]에 {} 항목이 없습니다.",
                    client.mount()
                ));
            }
            client.connect(&url)
        }

        fn quit(self) {
            // A reload still running holds the other reference; the process
            // ends either way.
            if let Some(Ok(forwarder)) = self.forwarder.map(Arc::try_unwrap) {
                forwarder.shutdown();
            }
        }
    }
}
