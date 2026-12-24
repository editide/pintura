use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::editide::EditideTools;
use crate::tools::ToolHosts;

/// An editide account's plan, as `whoami` answers for a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountPlan {
    pub product: String,
    pub tier: String,
    pub slides_used: i64,
    pub slides_included: i64,
}

/// The API key export and import sign in with, kept in one file only its owner can read: on Windows in the folder that
/// stays on this machine, encrypted for this Windows account, and elsewhere in the user's config folder, readable by
/// its owner alone. A key in `EDITIDE_API_KEY` stands in for the one signed in with.
pub struct Account {
    file: PathBuf,
    environment_key: Option<String>,
}

impl Account {
    pub const KEY_VARIABLE: &str = "EDITIDE_API_KEY";
    pub const DASHBOARD: &str = "https://app.editide.com/dashboard/keys";

    pub fn new(file: PathBuf, environment_key: Option<String>) -> Self {
        Self { file, environment_key: environment_key.filter(|key| !key.is_empty()) }
    }

    pub fn default_account() -> Self {
        Self::new(folder().join("pintura").join("account.json"), std::env::var(Self::KEY_VARIABLE).ok())
    }

    /// The key in `EDITIDE_API_KEY`, or else the one signed in with.
    pub fn key(&self) -> Option<String> {
        self.environment_key.clone().or_else(|| self.stored())
    }

    /// Where the key comes from, in words.
    pub fn key_source(&self) -> &'static str {
        if self.environment_key.is_some() { Self::KEY_VARIABLE } else { "pintura --login" }
    }

    /// Asks editide for `key`'s plan and keeps the key, refusing one editide doesn't accept.
    pub fn login(
        &self,
        key: &str,
        who_am_i: impl FnOnce(&str) -> Result<AccountPlan, String>,
    ) -> Result<AccountPlan, String> {
        let plan = who_am_i(key)?;
        self.write(key).map_err(|error| format!("{}: {error}", self.file.display()))?;
        Ok(plan)
    }

    pub fn logout(&self) -> Result<(), String> {
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!("{}: {error}", self.file.display())),
            _ => Ok(()),
        }
    }

    fn stored(&self) -> Option<String> {
        let json: Value = serde_json::from_slice(&fs::read(&self.file).ok()?).ok()?;
        match json["protected_key"].as_str() {
            Some(sealed) => unseal(sealed),
            None => json["key"].as_str().map(str::to_string),
        }
    }

    fn write(&self, key: &str) -> io::Result<()> {
        let text = serde_json::to_string_pretty(&entry(key)?)?;
        fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")))?;
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut file = options.mode(0o600).open(&self.file)?;
            // The mode above applies only to a file it creates.
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
            file.write_all(text.as_bytes())
        }
        #[cfg(not(unix))]
        options.open(&self.file)?.write_all(text.as_bytes())
    }
}

/// `--login`, `--logout`, and `--whoami`, against editide at [`ToolHosts::url`].
pub struct AccountCommands;

impl AccountCommands {
    pub fn who_am_i(key: &str) -> Result<AccountPlan, String> {
        EditideTools::connect_with(&ToolHosts::url(), key)?.plan()
    }

    /// Takes the key from standard input, unechoed when it's a terminal, and keeps it once editide accepts it.
    pub fn login(account: &Account, output: &mut dyn Write) -> Result<i32, String> {
        let key = read_key().map_err(|error| error.to_string())?;
        if key.is_empty() {
            return Err(format!("no key given; make one at {}", Account::DASHBOARD));
        }
        let plan = account.login(&key, Self::who_am_i)?;
        let mut text = format!("Signed in on editide's {} {} plan.\n", plan.product, plan.tier);
        if account.key().as_deref() != Some(key.as_str()) {
            let variable = Account::KEY_VARIABLE;
            text.push_str(&format!("{variable} is set, though, and Pintura uses that key instead while it is.\n"));
        }
        say(output, &text)
    }

    pub fn logout(account: &Account, output: &mut dyn Write) -> Result<i32, String> {
        account.logout()?;
        match account.key() {
            None => say(output, "Signed out.\n"),
            Some(_) => {
                let variable = Account::KEY_VARIABLE;
                say(output, &format!("Signed out, though Pintura still uses the key in {variable}.\n"))
            }
        }
    }

    pub fn show(account: &Account, output: &mut dyn Write) -> Result<i32, String> {
        let key = account.key().ok_or_else(|| {
            format!("Not signed in: sign in with `pintura --login`, or set {}.", Account::KEY_VARIABLE)
        })?;
        let plan = Self::who_am_i(&key)?;
        say(
            output,
            &format!(
                "{} {}, with the key from {}\n{} of {} slides exported this billing period\n",
                plan.product,
                plan.tier,
                account.key_source(),
                plan.slides_used,
                plan.slides_included
            ),
        )
    }
}

fn say(output: &mut dyn Write, text: &str) -> Result<i32, String> {
    output.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
    Ok(0)
}

fn read_key() -> io::Result<String> {
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        return Ok(line.trim().to_string());
    }
    eprint!("API key, from {} (hidden as you type or paste): ", Account::DASHBOARD);
    Ok(rpassword::read_password()?.trim().to_string())
}

/// The user's folder for settings. Windows copies the roaming one between the machines of a network account, so the key
/// stays in the local one.
fn folder() -> PathBuf {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    if cfg!(windows) {
        return variable("LOCALAPPDATA").unwrap_or_default();
    }
    let home = || variable("HOME").unwrap_or_default();
    if cfg!(target_os = "macos") {
        return home().join("Library/Application Support");
    }
    variable("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

#[cfg(not(windows))]
fn entry(key: &str) -> io::Result<Value> {
    Ok(json!({ "key": key }))
}

#[cfg(windows)]
fn entry(key: &str) -> io::Result<Value> {
    use base64::prelude::{BASE64_STANDARD, Engine};
    Ok(json!({ "protected_key": BASE64_STANDARD.encode(protection::run(key.as_bytes(), true)?) }))
}

#[cfg(not(windows))]
fn unseal(_sealed: &str) -> Option<String> {
    None
}

/// The key, or none when this Windows account can't decrypt it, such as on another machine.
#[cfg(windows)]
fn unseal(sealed: &str) -> Option<String> {
    use base64::prelude::{BASE64_STANDARD, Engine};
    String::from_utf8(protection::run(&BASE64_STANDARD.decode(sealed).ok()?, false).ok()?).ok()
}

/// Windows' data protection, under the current user's credentials.
#[cfg(windows)]
mod protection {
    use std::{io, ptr, slice};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    pub fn run(bytes: &[u8], seal: bool) -> io::Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
        // SAFETY: both blobs outlive the call, which only reads the input, and the output is copied before it's freed.
        unsafe {
            let done = if seal {
                CryptProtectData(
                    &input,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
            let copied = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(copied)
        }
    }
}
