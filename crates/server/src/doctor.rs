//! `traddy doctor`: looks at everything Traddy needs and says in words what is wrong.
use crate::assets::Assets;
use crate::data_dir::DataDir;
use crate::host::Host;
use crate::programs::Programs;
use crate::{client, http, say};
use std::process::ExitCode;
use std::time::Duration;
use traddy_domain::{ApiResult, AuditCheck, ProviderStatus};

struct Report {
    problems: u32,
}

impl Report {
    fn line(&mut self, good: bool, text: impl std::fmt::Display) {
        self.problems += u32::from(!good);
        say(&format!("{} {text}\n", if good { "  ok     " } else { "  PROBLEM" }));
    }
    fn note(&self, text: impl std::fmt::Display) {
        say(&format!("  note    {text}\n"));
    }
}

pub fn run(dir: &DataDir, port: u16) -> ApiResult<ExitCode> {
    let mut r = Report { problems: 0 };
    say(&format!("Traddy {}\n", env!("CARGO_PKG_VERSION")));
    if Assets::choose().present() {
        r.line(true, "The interface is ready.");
    } else {
        r.line(false, "The interface is missing. Run scripts/start.sh in the Traddy folder to build it.");
    }
    let ask = |answer: String| -> ApiResult<AuditCheck> {
        serde_json::from_value(client::open(&answer)?).map_err(|e| traddy_domain::ApiError::internal(format!("The answer could not be read: {e}.")))
    };
    const VERIFY: &str = "{\"method\":\"system.verify_audit\"}";
    let checked = if let Some(running) = client::find(dir) {
        r.line(true, format!("Traddy is running at http://127.0.0.1:{running}."));
        Some(client::post(running, "/api/rpc", VERIFY).and_then(ask))
    } else {
        match http::listen(port) {
            Ok(_) => r.line(true, format!("Port {port} is free.")),
            Err(e) => r.line(false, e),
        }
        if dir.db().exists() {
            Some(dir.lock(Duration::from_secs(5)).and_then(|_lock| {
                // Opening examines the whole file.
                let host = Host::on(dir, None, true)?;
                let answer = host.reply(VERIFY);
                host.close();
                ask(answer)
            }))
        } else {
            r.note(format!("There is no data yet. It will be kept in {}.", dir.path().display()));
            None
        }
    };
    match checked {
        Some(Ok(audit)) => {
            r.line(true, format!("The data in {} can be read and written.", dir.path().display()));
            r.line(audit.ok, audit.message);
        }
        Some(Err(e)) => r.line(false, e),
        None => {}
    }
    for p in Programs::on_this_computer().list() {
        match (p.status, p.version) {
            (ProviderStatus::Ready, Some(v)) => r.note(format!("{} is installed: {v}.", p.name)),
            (ProviderStatus::NotFound, _) => r.note(format!("{} is not installed. It is optional.", p.name)),
            _ => r.note(format!("{} is installed but did not answer properly. {}", p.name, p.note)),
        }
    }
    say(if r.problems == 0 { "\nEverything Traddy needs is in place.\n" } else { "\nTraddy needs attention. See the lines marked PROBLEM.\n" });
    Ok(if r.problems == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
