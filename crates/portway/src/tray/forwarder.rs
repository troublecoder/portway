//! The forwarder inside the tray process: started, reloaded and stopped by
//! the menu instead of by signals.

use std::path::Path;
use std::sync::Arc;

use clap::Parser;

use super::settings;
use crate::aliases;
use crate::cli::{Args, Mode};
use crate::config::Config;
use crate::control::{self, PricesCell, RouterCell};
use crate::telemetry::{self, Sinks};
use crate::{logfmt, server, store};

pub struct Forwarder {
    args: Args,
    listen: (String, u16),
    router: RouterCell,
    prices: PricesCell,
    aliases: aliases::Shared,
    runtime: tokio::runtime::Runtime,
    store: store::Store,
}

/// The arguments that name the files in `dir`, whatever the working
/// directory holds.
fn args(dir: &Path) -> Args {
    let mut args = Args::parse_from(["portway"]);
    args.config = Some(settings::path(dir));
    args.data_dir = Some(dir.to_path_buf());
    args
}

/// What `portway.toml` in `dir` says now.
pub fn config(dir: &Path) -> Result<Config, String> {
    settings::filled_in(dir)?;
    Config::load(&args(dir))
}

impl Forwarder {
    /// Listening when this returns; the receiver is negotiated behind it, so
    /// one that is not reachable yet does not hold the start up.
    pub fn start(dir: &Path) -> Result<Self, String> {
        let args = args(dir);
        let config = config(dir)?;
        let router = config.router(Mode::Forward)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|err| err.to_string())?;
        let listen = (config.host.clone(), config.port);
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind((listen.0.as_str(), listen.1)))
            .map_err(|err| format!("{}:{} 주소를 열 수 없습니다: {err}", listen.0, listen.1))?;
        // Last of what can fail: the sinks are installed once per process,
        // and a start that failed is tried again after the file is fixed.
        let store = store::spawn(dir, args.retention_days)?;
        telemetry::install(Sinks {
            store: Some(store.sender()),
            ..Sinks::default()
        });
        let cell = control::cell(&router, None);
        logfmt::info(&format!(
            "http://{}:{} -> {} route(s)",
            listen.0,
            listen.1,
            router.routes().len()
        ));
        runtime.spawn({
            let cell = Arc::clone(&cell);
            async move {
                router.negotiate_all().await;
                let telemetry = Arc::clone(router.telemetry());
                drop(router);
                server::serve_with(listener, telemetry, move |request| {
                    let cell = Arc::clone(&cell);
                    async move { control::current(&cell).await.router.handle(request).await }
                })
                .await;
            }
        });
        Ok(Self {
            args,
            listen,
            router: cell,
            prices: control::prices(&config.prices),
            aliases: aliases::Shared::new(config.model_aliases),
            runtime,
            store,
        })
    }

    /// The port it listens on, which a changed file does not move.
    pub fn port(&self) -> u16 {
        self.listen.1
    }

    /// Route by the file as it is now. On an error the old routes stay.
    pub fn reload(&self) -> Result<(), String> {
        let next = config(self.args.data_dir.as_deref().expect("set by args()"))?;
        if (next.host.as_str(), next.port) != (self.listen.0.as_str(), self.listen.1) {
            return Err("host나 port를 바꾼 경우 Portway를 종료한 뒤 다시 실행해 주세요.".into());
        }
        let routes = self.runtime.block_on(control::reload(
            &self.args,
            &self.router,
            &self.prices,
            &self.aliases,
        ))?;
        logfmt::info(&format!("configuration reloaded ({routes} route(s))"));
        Ok(())
    }

    /// Requests end first, so their records still reach the database.
    pub fn shutdown(self) {
        logfmt::info("stopping");
        drop(self.runtime);
        self.store.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    use super::super::scratch::Scratch;
    use super::*;

    /// An upstream that answers every request with `body`.
    fn upstream(body: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                    head.push(byte[0]);
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        port
    }

    fn get(port: u16) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "GET /anthropic/v1/models HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    fn free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn starts_after_a_failure_reloads_and_releases_the_port() {
        let dir = Scratch::new("forwarder");
        settings::create(&dir, None).unwrap();
        assert!(Forwarder::start(&dir).is_err(), "no address yet");

        let port = free_port();
        let write = |upstream: u16, port: u16| {
            fs::write(
                settings::path(&dir),
                format!(
                    "port = {port}\n[upstreams]\nanthropic = \"http://127.0.0.1:{upstream}\"\n"
                ),
            )
            .unwrap();
        };
        write(upstream("first"), port);
        let taken = TcpListener::bind(("127.0.0.1", port)).unwrap();
        assert!(Forwarder::start(&dir).is_err(), "the port is taken");
        drop(taken);

        let forwarder = Forwarder::start(&dir).unwrap();
        assert!(get(port).contains("first"));

        write(upstream("second"), port);
        forwarder.reload().unwrap();
        assert!(get(port).contains("second"));

        fs::write(settings::path(&dir), "port = \n").unwrap();
        assert!(forwarder.reload().is_err());
        assert!(get(port).contains("second"), "the old routes stay");

        write(upstream("third"), free_port());
        assert!(forwarder.reload().is_err(), "a listener does not move");

        forwarder.shutdown();
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        assert!(dir.join(store::DB_FILE).exists());
    }
}
