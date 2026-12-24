pub mod cdp;
pub mod discovery;
mod fetch;
pub mod headless;
pub mod ws;

pub use cdp::{CdpClient, CdpError, CdpEvent, CdpSession, ViewportClip};
pub use discovery::{
    BrowserDiscovery, DiscoveryContext, DiscoveryError, LaunchedBrowser, Platform,
    build_launch_args, is_executable_file, looks_like_sandbox_error, parse_devtools_ws_url,
};
pub use headless::{BrowserError, FontFolders, HeadlessBrowser};
pub use ws::{
    WsError, WsMessage, WsReader, WsStream, WsWriter, base64_decode, base64_encode,
    compute_accept_key, sha1,
};
