//! `usenaut doctor`: report the health of everything Usenaut depends on.

use std::io::Write;

use clap::Args as ClapArgs;
use usenaut_core::config::{Config, LlmConfig};
use usenaut_core::doctor::{self, Deps, HttpLlmProbe, LlmProbe, Status};
use usenaut_core::easynews::{HttpsSearch, SearchBackend};
use usenaut_core::error::{Error, Result as CoreResult};
use usenaut_core::indexer::{Indexer, Newznab};
use usenaut_core::paths::EnvLookup;
use usenaut_core::secrets::Secrets;

#[derive(Debug, ClapArgs)]
pub struct Args {
    /// Also check the network: one small Easynews search, one NZBGeek search and the LLM endpoint.
    #[arg(long)]
    live: bool,
}

pub fn run(args: &Args, env: EnvLookup<'_>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
            let _ = writeln!(err, "usenaut: cannot start the async runtime: {e}");
            return 1;
        }
    };
    let probe = |llm: &LlmConfig| -> Box<dyn LlmProbe> {
        Box::new(HttpLlmProbe::new(&llm.base_url, llm.connect_timeout_secs))
    };
    let factory = |config: &Config, secrets: &Secrets| -> CoreResult<Box<dyn SearchBackend>> {
        Ok(Box::new(HttpsSearch::new(
            &config.easynews.base_url,
            &secrets.easynews,
        )?))
    };
    let indexer = |config: &Config, secrets: &Secrets| -> CoreResult<Box<dyn Indexer>> {
        let key = secrets
            .indexer_api_key
            .clone()
            .ok_or_else(|| Error::IndexerRequest {
                message: "no API key".to_owned(),
            })?;
        Ok(Box::new(Newznab::new(&config.indexer.base_url, key)?))
    };
    let report = runtime.block_on(doctor::run(
        env,
        args.live,
        &Deps {
            search: &factory,
            indexer: &indexer,
            llm: &probe,
            free_space: &doctor::disk_free,
        },
    ));

    let mut text = String::new();
    for check in &report.checks {
        let label = match check.status {
            Status::Ok => "ok  ",
            Status::Warn => "warn",
            Status::Fail => "FAIL",
        };
        text.push_str(&format!("{label} {}  {}\n", check.name, check.detail));
        if let Some(hint) = &check.fix_hint {
            text.push_str(&format!("    hint: {hint}\n"));
        }
    }
    if let Err(e) = out.write_all(text.as_bytes()) {
        // Ignored on purpose: if stderr itself is broken there is nowhere left to report.
        let _ = writeln!(err, "usenaut: cannot write output: {e}");
        return 1;
    }
    i32::from(report.has_failures())
}
