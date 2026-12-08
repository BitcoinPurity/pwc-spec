//! Demo PWC Provider backed by the in-memory wallet, on the LOCAL transport and, with `--relay`, on REMOTE.
//!
//! Usage: pwc-provider [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]... [--delegation];
//! `--dir` is for macOS and Linux. With `--relay`, a line on standard input that starts with `pwc-remote://` is
//! the pairing URI of a Client on another device. `--delegation` lets REMOTE Clients pair as delegators.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pwc_provider::backend::WalletBackend;
use pwc_provider::local;
use pwc_provider::memory::MemoryBackend;
use pwc_provider::prompt::{GrantChoice, PermissionRequest, Prompt};
use pwc_provider::provider::{Config, PromptReceiver, Provider};
use pwc_provider::remote::{self, Remote};
use pwc_provider::types::Network;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

struct Args {
    dir: Option<PathBuf>,
    auto: bool,
    delay: Duration,
    relays: Vec<String>,
    delegation: bool,
}

fn usage() -> ! {
    eprintln!(
        "usage: pwc-provider [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]... [--delegation]"
    );
    std::process::exit(2)
}

fn args() -> Args {
    let mut a = Args {
        dir: None,
        auto: false,
        delay: Duration::from_millis(300),
        relays: Vec::new(),
        delegation: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "--delegation" {
            a.delegation = true;
            continue;
        }
        let value = it.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--dir" => a.dir = Some(PathBuf::from(value)),
            "--approve" => match value.as_str() {
                "ask" => a.auto = false,
                "auto" => a.auto = true,
                _ => usage(),
            },
            "--approve-delay-ms" => a.delay = Duration::from_millis(value.parse().unwrap_or_else(|_| usage())),
            "--relay" => a.relays.push(value),
            _ => usage(),
        }
    }
    a
}

/// Grants what was requested: the requested network or `regtest`, and the requested wallets and accounts or
/// every wallet of that network.
fn as_requested(backend: &dyn WalletBackend, r: &PermissionRequest) -> GrantChoice {
    let network = r.network.clone().unwrap_or_else(|| Network("regtest".into()));
    let (wallet_ids, account_ids) = if r.wallet_ids.is_empty() && r.account_ids.is_empty() {
        let all = backend
            .wallets()
            .into_iter()
            .filter(|w| w.network == network.as_str())
            .map(|w| w.wallet_id)
            .collect();
        (all, Vec::new())
    } else {
        (r.wallet_ids.clone(), r.account_ids.clone())
    };
    GrantChoice {
        network,
        scopes: r.scopes.clone(),
        wallet_ids,
        account_ids,
        expires_at: r.expires_at,
        constraints: r.constraints.clone(),
    }
}

fn answer(backend: &dyn WalletBackend, prompt: Prompt, yes: bool) {
    match prompt {
        Prompt::Pairing { reply, .. } | Prompt::RemotePairing { reply, .. } => {
            let _ = reply.send(yes);
        }
        Prompt::Permissions { request, reply } => {
            let _ = reply.send(yes.then(|| as_requested(backend, &request)));
        }
        Prompt::SignPsbt { reply, .. } | Prompt::SignMessage { reply, .. } => {
            let _ = reply.send(yes);
        }
    }
}

async fn approve_automatically(backend: Arc<MemoryBackend>, mut prompts: PromptReceiver, delay: Duration) {
    while let Some(prompt) = prompts.recv().await {
        eprintln!("[auto-approve]\n{prompt}");
        let backend = backend.clone();
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            answer(&*backend, prompt, true);
        });
    }
}

async fn ask(backend: Arc<MemoryBackend>, mut prompts: PromptReceiver, mut answers: mpsc::UnboundedReceiver<String>) {
    while let Some(prompt) = prompts.recv().await {
        eprintln!("\n{prompt}\nApprove? [y/N] ");
        let yes = matches!(answers.recv().await, Some(l) if l.eq_ignore_ascii_case("y"));
        answer(&*backend, prompt, yes);
    }
}

/// Reads standard input: a pairing URI starts a REMOTE pairing, any other line answers a prompt.
async fn read_input(remote: Option<Arc<Remote>>, answers: mpsc::UnboundedSender<String>) {
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = stdin.next_line().await {
        let line = line.trim().to_string();
        if !line.starts_with("pwc-remote://") {
            let _ = answers.send(line);
            continue;
        }
        let Some(remote) = remote.clone() else {
            eprintln!("pwc-provider: pass --relay URL to pair with a Client on another device");
            continue;
        };
        tokio::spawn(async move {
            match remote.pair(&line).await {
                Ok(c) => eprintln!("pwc-provider: paired with \"{}\" as {}", c.claimed_name, c.client_id),
                Err(e) => eprintln!("pwc-provider: {e}"),
            }
        });
    }
}

#[cfg(unix)]
fn bind(dir: Option<PathBuf>) -> Result<local::Endpoint, String> {
    let dir = dir
        .or_else(local::default_directory)
        .ok_or("cannot determine the endpoint directory; pass --dir")?;
    local::bind(&dir, pwc_provider::PROVIDER_ID).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn bind(dir: Option<PathBuf>) -> Result<local::Endpoint, String> {
    if dir.is_some() {
        return Err("--dir is not used on Windows, where the endpoint is a named pipe".into());
    }
    local::bind_pipe(pwc_provider::PROVIDER_ID).map_err(|e| e.to_string())
}

#[cfg(unix)]
async fn terminated() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    term.recv().await;
}

#[cfg(windows)]
async fn terminated() {
    std::future::pending::<()>().await
}

#[tokio::main]
async fn main() {
    let a = args();
    let backend = Arc::new(MemoryBackend::demo());
    let config = Config {
        delegation: a.delegation,
        ..Config::default()
    };
    let (provider, prompts) = Provider::new(backend.clone(), config);
    let endpoint = bind(a.dir).unwrap_or_else(|e| {
        eprintln!("pwc-provider: {e}");
        std::process::exit(1)
    });
    eprintln!("pwc-provider listening on {}", endpoint.path().display());
    let remote = (!a.relays.is_empty()).then(|| {
        let remote = remote::start(provider.clone(), pwc_provider::PROVIDER_ID, &a.relays).unwrap_or_else(|e| {
            eprintln!("pwc-provider: {e}");
            std::process::exit(1)
        });
        eprintln!("pwc-provider pairs through {}", a.relays.join(", "));
        Arc::new(remote)
    });
    let (answers, lines) = mpsc::unbounded_channel();
    tokio::spawn(read_input(remote, answers));
    if a.auto {
        eprintln!("WARNING: --approve auto approves every pairing and request without asking. Test use only.");
        tokio::spawn(approve_automatically(backend, prompts, a.delay));
    } else {
        tokio::spawn(ask(backend, prompts, lines));
    }
    tokio::select! {
        _ = local::serve(provider, endpoint) => {}
        _ = tokio::signal::ctrl_c() => {}
        _ = terminated() => {}
    }
}
