use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};
use zip::ZipArchive;

use crate::discovery::{BrowserDiscovery, DiscoveryContext, DiscoveryError, Platform, playwright_cache_dir};

/// The build Playwright 1.64 pins, kept where Playwright keeps it, so either finds what the other fetched.
const REVISION: &str = "1248";
const VERSION: &str = "156.0.8078.4";
const HOST: &str = "https://cdn.playwright.dev";

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl BrowserDiscovery {
    /// An installed browser, or else headless Chromium, fetched the first time.
    pub fn find_or_fetch() -> Result<PathBuf, DiscoveryError> {
        let ctx = &DiscoveryContext::from_env();
        match Self::find_in(ctx) {
            // A path the user set is theirs to fix.
            Err(DiscoveryError::NotFound(_)) if ctx.pintura_browser.is_none() => {}
            found => return found,
        }
        eprintln!("  fetching headless Chromium, about 120 MB, once");
        Self::fetch(ctx)?;
        Self::find_in(ctx)
    }

    pub fn fetch(ctx: &DiscoveryContext) -> Result<(), DiscoveryError> {
        fetch(ctx).map_err(|error| DiscoveryError::NotFound(format!("could not fetch headless Chromium: {error}")))
    }
}

fn fetch(ctx: &DiscoveryContext) -> Result<(), String> {
    let (folder, name) = match (ctx.platform, ctx.arch) {
        (Platform::Linux, "x86_64") => ("linux64", "chrome-headless-shell-linux64"),
        (Platform::Linux, "aarch64") => ("linux-arm64", "chrome-headless-shell-linux-arm64"),
        (Platform::MacOs, "x86_64") => ("mac-x64", "chrome-headless-shell-mac-x64"),
        (Platform::MacOs, "aarch64") => ("mac-arm64", "chrome-headless-shell-mac-arm64"),
        (Platform::Windows, _) => ("win64", "chrome-headless-shell-win64"),
        (_, arch) => return Err(format!("there is no build for {arch} processors")),
    };
    let host = ctx.playwright_download_host.as_deref().unwrap_or(HOST).trim_end_matches('/');
    let url = format!("{host}/builds/cft/{VERSION}/{folder}/{name}.zip");
    let cache = playwright_cache_dir(ctx).ok_or("there is no cache folder to keep it in")?;
    let partial = cache.join(format!(
        ".pintura-{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let fetched = unpack(&url, &partial, &cache.join(format!("chromium_headless_shell-{REVISION}")));
    let _ = fs::remove_dir_all(&partial);
    fetched
}

fn unpack(url: &str, partial: &Path, target: &Path) -> Result<(), String> {
    let at = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let unpacked = partial.join("unpacked");
    fs::create_dir_all(&unpacked).map_err(|error| at(&unpacked, error))?;

    let agent: Agent = Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .timeout_connect(Some(Duration::from_secs(30)))
        .build()
        .new_agent();
    let mut response = agent.get(url).call().map_err(|error| format!("{url}: {error}"))?;
    let archive = partial.join("chromium.zip");
    let mut file = File::create(&archive).map_err(|error| at(&archive, error))?;
    io::copy(&mut response.body_mut().as_reader(), &mut file).map_err(|error| format!("{url}: {error}"))?;
    drop(file);

    let file = File::open(&archive).map_err(|error| at(&archive, error))?;
    ZipArchive::new(file).and_then(|mut zip| zip.extract(&unpacked)).map_err(|error| format!("{url}: {error}"))?;
    let marker = unpacked.join("INSTALLATION_COMPLETE");
    File::create(&marker).map_err(|error| at(&marker, error))?;

    // Moved in whole, so a fetch cut short is never taken for a browser. A folder without a browser is one that was.
    if fs::rename(&unpacked, target).is_err() && !target.join("INSTALLATION_COMPLETE").is_file() {
        let _ = fs::remove_dir_all(target);
        fs::rename(&unpacked, target).map_err(|error| at(target, error))?;
    }
    Ok(())
}
