use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use pintura_model::SlideSelection;

use crate::docs::TOPICS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessCommand {
    List,
    Slide,
    Element,
    Screenshot,
    Check,
    Url,
    ExportJson,
    ExportHtml,
    ExportPptx,
    Diff,
    Comments,
    Resolve,
    Picks,
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountCommand {
    Login,
    Logout,
    WhoAmI,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError(pub String);

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CliError {}

#[derive(Debug, Clone)]
pub struct CommandLineOptions {
    pub root: Option<String>,
    pub port: i32,
    pub port_specified: bool,
    pub no_open: bool,
    pub command: Option<HeadlessCommand>,
    pub slide: Option<String>,
    pub element: Option<String>,
    pub output: Option<String>,
    pub json: bool,
    pub resolved: bool,
    pub all: bool,
    pub last: Option<i32>,
    pub ids: Option<Vec<String>>,
    pub revision: Option<String>,
    pub export: bool,
    pub help: bool,
    pub documentation: Option<String>,
    pub documentation_section: Option<String>,
    pub import: Option<String>,
    pub import_folder: Option<String>,
    pub theme_only: bool,
    pub slides: Option<SlideSelection>,
    pub account: Option<AccountCommand>,
    pub new_folder: Option<String>,
    pub version: bool,
}

impl Default for CommandLineOptions {
    fn default() -> Self {
        Self {
            root: None,
            port: 5180,
            port_specified: false,
            no_open: false,
            command: None,
            slide: None,
            element: None,
            output: None,
            json: false,
            resolved: false,
            all: false,
            last: None,
            ids: None,
            revision: None,
            export: false,
            help: false,
            documentation: None,
            documentation_section: None,
            import: None,
            import_folder: None,
            theme_only: false,
            slides: None,
            account: None,
            new_folder: None,
            version: false,
        }
    }
}

fn is_deck(revision: &str) -> bool {
    Path::new(revision)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pptx") || ext.eq_ignore_ascii_case("potx"))
}

impl CommandLineOptions {
    pub fn parse<S: AsRef<str>>(arguments: &[S]) -> Result<Self, CliError> {
        let args: Vec<&str> = arguments.iter().map(AsRef::as_ref).collect();
        let mut root: Option<String> = None;
        let mut first = 0usize;
        if !args.is_empty() && !args[0].starts_with('-') {
            root = Some(args[0].to_string());
            first = 1;
        }

        let mut port = 5180;
        let mut port_specified = false;
        let mut no_open = false;
        let mut command: Option<HeadlessCommand> = None;
        let mut slide: Option<String> = None;
        let mut element: Option<String> = None;
        let mut output: Option<String> = None;
        let mut output_flag = false;
        let mut revision: Option<String> = None;
        let mut json = false;
        let mut resolved = false;
        let mut all = false;
        let mut last: Option<i32> = None;
        let mut ids: Option<Vec<String>> = None;
        let mut export = false;
        let mut documentation: Option<String> = None;
        let mut documentation_section: Option<String> = None;
        let mut import: Option<String> = None;
        let mut import_folder: Option<String> = None;
        let mut theme_only = false;
        let mut slides: Option<SlideSelection> = None;

        let mut index = first;
        while index < args.len() {
            let argument = args[index];
            match argument {
                "--port" => {
                    require(&args, index, 1)?;
                    port_specified = true;
                    index += 1;
                    let parsed: i32 = args[index].parse().map_err(|_| {
                        CliError("--port requires a number from 1 through 65535.".to_string())
                    })?;
                    if !(1..=65535).contains(&parsed) {
                        return Err(CliError(
                            "--port requires a number from 1 through 65535.".to_string(),
                        ));
                    }
                    port = parsed;
                }
                "--no-open" => {
                    no_open = true;
                }
                "--list" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::List);
                }
                "--outline" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::Outline);
                }
                "--slide" => {
                    require_no_command(command, argument)?;
                    require(&args, index, 1)?;
                    command = Some(HeadlessCommand::Slide);
                    index += 1;
                    slide = Some(args[index].to_string());
                }
                "--element" => {
                    require_no_command(command, argument)?;
                    require(&args, index, 2)?;
                    command = Some(HeadlessCommand::Element);
                    index += 1;
                    slide = Some(args[index].to_string());
                    index += 1;
                    element = Some(args[index].to_string());
                }
                "--screenshot" => {
                    require_no_command(command, argument)?;
                    require(&args, index, 1)?;
                    command = Some(HeadlessCommand::Screenshot);
                    index += 1;
                    slide = Some(args[index].to_string());
                }
                "--output" => {
                    require(&args, index, 1)?;
                    index += 1;
                    output = Some(args[index].to_string());
                    output_flag = true;
                }
                "--check" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::Check);
                }
                "--comments" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::Comments);
                }
                "--picks" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::Picks);
                }
                "--resolved" => {
                    resolved = true;
                }
                "--all" => {
                    all = true;
                }
                "--last" => {
                    require(&args, index, 1)?;
                    index += 1;
                    let count: i32 = args[index]
                        .parse()
                        .map_err(|_| CliError("--last requires a positive number.".to_string()))?;
                    if count < 1 {
                        return Err(CliError("--last requires a positive number.".to_string()));
                    }
                    last = Some(count);
                }
                "--resolve" => {
                    require_no_command(command, argument)?;
                    require(&args, index, 1)?;
                    command = Some(HeadlessCommand::Resolve);
                    index += 1;
                    let parsed: Vec<String> = args[index]
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                    ids = Some(parsed);
                }
                "--url" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::Url);
                }
                "--export-json" => {
                    require_no_command(command, argument)?;
                    command = Some(HeadlessCommand::ExportJson);
                }
                "--export-html" => {
                    require_no_command(command, argument)?;
                    require(&args, index, 1)?;
                    command = Some(HeadlessCommand::ExportHtml);
                    index += 1;
                    output = Some(args[index].to_string());
                }
                "--diff" => {
                    if revision.is_some() {
                        return Err(CliError("Use --diff only once.".to_string()));
                    }
                    if index + 1 < args.len() && !args[index + 1].starts_with('-') {
                        index += 1;
                        revision = Some(args[index].to_string());
                    } else {
                        revision = Some("HEAD".to_string());
                    }
                }
                "--json" => {
                    json = true;
                }
                "--export" => {
                    if index + 1 < args.len() && !args[index + 1].starts_with('-') {
                        require_no_command(command, argument)?;
                        command = Some(HeadlessCommand::ExportPptx);
                        index += 1;
                        output = Some(args[index].to_string());
                    } else {
                        export = true;
                    }
                }
                "--docs" => {
                    if documentation.is_some() {
                        return Err(CliError("Use --docs only once.".to_string()));
                    }
                    documentation = Some(String::new());
                    if index + 1 < args.len() && !args[index + 1].starts_with('-') {
                        index += 1;
                        let topic = args[index];
                        if !TOPICS.contains(&topic) {
                            return Err(CliError(format!(
                                "Unknown documentation topic '{topic}'. Available: {}.",
                                TOPICS.join(", ")
                            )));
                        }
                        documentation = Some(topic.to_string());
                        if index + 1 < args.len() && !args[index + 1].starts_with('-') {
                            index += 1;
                            documentation_section = Some(args[index].to_string());
                        }
                    }
                }
                "--import" => {
                    require(&args, index, 2)?;
                    index += 1;
                    import = Some(args[index].to_string());
                    index += 1;
                    import_folder = Some(args[index].to_string());
                }
                "--theme" => {
                    theme_only = true;
                }
                "--slides" => {
                    require(&args, index, 1)?;
                    index += 1;
                    slides = Some(
                        SlideSelection::parse(args[index]).map_err(|e| CliError(e.to_string()))?,
                    );
                }
                "--login" | "--logout" | "--whoami" => {
                    if args.len() != 1 {
                        return Err(CliError(format!(
                            "{argument} cannot be combined with a presentation or another option."
                        )));
                    }
                    return Ok(Self {
                        account: Some(match argument {
                            "--login" => AccountCommand::Login,
                            "--logout" => AccountCommand::Logout,
                            _ => AccountCommand::WhoAmI,
                        }),
                        ..Default::default()
                    });
                }
                "--new" => {
                    if args.len() != 2 || index != 0 {
                        return Err(CliError(
                            "--new takes the folder to create and nothing else.".to_string(),
                        ));
                    }
                    return Ok(Self {
                        new_folder: Some(args[1].to_string()),
                        ..Default::default()
                    });
                }
                "--version" => {
                    if args.len() != 1 {
                        return Err(CliError(
                            "--version cannot be combined with a presentation or another option."
                                .to_string(),
                        ));
                    }
                    return Ok(Self {
                        version: true,
                        ..Default::default()
                    });
                }
                "--help" | "-h" => {
                    return Ok(Self {
                        help: true,
                        ..Default::default()
                    });
                }
                _ => {
                    return Err(CliError(format!("Unknown option '{argument}'.")));
                }
            }
            index += 1;
        }

        if let Some(ref rev) = revision {
            if command.is_none() {
                command = Some(HeadlessCommand::Diff);
            } else if is_deck(rev) {
                return Err(CliError(
                    "--diff against a .pptx combines with nothing but --json.".to_string(),
                ));
            } else if !matches!(
                command,
                Some(HeadlessCommand::Check | HeadlessCommand::Screenshot)
            ) {
                return Err(CliError(
                    "--diff combines only with --check and --screenshot.".to_string(),
                ));
            }
        }
        if command.is_some() && port_specified {
            return Err(CliError(
                "--port cannot be combined with --list, --outline, --slide, --element, --screenshot, --check, --comments, --picks, --url, --export, --export-json or --export-html or --diff."
                    .to_string(),
            ));
        }
        if no_open && (command.is_some() || documentation.is_some() || import.is_some()) {
            return Err(CliError(
                "--no-open leaves the server's page to the caller, so it cannot be combined with a command that starts no server."
                    .to_string(),
            ));
        }
        if resolved
            && !matches!(
                command,
                Some(HeadlessCommand::Comments | HeadlessCommand::Picks)
            )
        {
            return Err(CliError(
                "--resolved requires --comments or --picks.".to_string(),
            ));
        }
        if all && (command != Some(HeadlessCommand::Comments) || resolved) {
            return Err(CliError(
                "--all requires --comments without --resolved.".to_string(),
            ));
        }
        if last.is_some() && (command != Some(HeadlessCommand::Comments) || !resolved) {
            return Err(CliError(
                "--last requires --comments --resolved.".to_string(),
            ));
        }
        if matches!(
            command,
            None | Some(
                HeadlessCommand::Screenshot
                    | HeadlessCommand::Url
                    | HeadlessCommand::ExportJson
                    | HeadlessCommand::ExportHtml
                    | HeadlessCommand::ExportPptx
                    | HeadlessCommand::Resolve
            )
        ) && json
        {
            return Err(CliError(
                "--json requires --list, --outline, --slide, --element, --check, --comments, --picks or --diff."
                    .to_string(),
            ));
        }
        if command != Some(HeadlessCommand::Check) && export {
            return Err(CliError("--export requires --check.".to_string()));
        }
        if output_flag && command != Some(HeadlessCommand::Screenshot) {
            return Err(CliError("--output requires --screenshot.".to_string()));
        }
        if documentation.is_some()
            && (root.is_some()
                || command.is_some()
                || port_specified
                || json
                || export
                || output.is_some())
        {
            return Err(CliError(
                "--docs cannot be combined with a presentation or another option.".to_string(),
            ));
        }
        if import.is_some()
            && (root.is_some()
                || command.is_some()
                || revision.is_some()
                || port_specified
                || json
                || export
                || output.is_some()
                || documentation.is_some())
        {
            return Err(CliError(
                "--import cannot be combined with a presentation or another option but --theme or --slides."
                    .to_string(),
            ));
        }
        if theme_only && import.is_none() {
            return Err(CliError("--theme requires --import.".to_string()));
        }
        if slides.is_some()
            && (theme_only
                || (import.is_none()
                    && !matches!(
                        command,
                        Some(
                            HeadlessCommand::ExportPptx
                                | HeadlessCommand::Diff
                                | HeadlessCommand::Check
                                | HeadlessCommand::Comments
                                | HeadlessCommand::Outline
                        )
                    )))
        {
            return Err(CliError(
                "--slides requires --check, --comments, --outline, --diff, --export <deck.pptx>, or --import without --theme."
                    .to_string(),
            ));
        }

        Ok(Self {
            root,
            port,
            port_specified,
            no_open,
            command,
            slide,
            element,
            output,
            json,
            resolved,
            all,
            last,
            ids,
            revision,
            export,
            help: false,
            documentation,
            documentation_section,
            import,
            import_folder,
            theme_only,
            slides,
            account: None,
            new_folder: None,
            version: false,
        })
    }

    pub fn print_usage(writer: &mut dyn Write) -> std::io::Result<()> {
        writeln!(writer, "usage: pintura [<presentation>] [<command>] [options]")?;
        writeln!(writer)?;
        writeln!(writer, "  [<presentation>] [--port <n>] [--no-open]   live preview (port 5180+)")?;
        writeln!(writer, "  --list [--json]   slides, layouts, and titles")?;
        writeln!(writer, "  --outline [--slides <list>] [--json]   deck text, charts, and tables")?;
        writeln!(writer, "  --slide <slide> [--json]   slide elements and frames")?;
        writeln!(writer, "  --element <slide> <id> [--json]   effective properties and origins")?;
        writeln!(writer, "  --screenshot <slide>|all|theme [--diff [<rev>]] [--output <png>]   render PNG")?;
        writeln!(writer, "  --check [--export] [--diff [<rev>|<a>..<b>]] [--slides <list>] [--json]   check deck")?;
        writeln!(writer, "  --comments [--all|--resolved [--last <n>]] [--slides <list>] [--json]   reviewer comments")?;
        writeln!(writer, "  --resolve <id>[,<id>...]   archive comments")?;
        writeln!(writer, "  --picks [--resolved] [--json]   variant picks")?;
        writeln!(writer, "  --url   running server URL")?;
        writeln!(writer, "  --export <deck.pptx> [--slides <list>]   export .pptx*")?;
        writeln!(writer, "  --export-json   resolved model JSON")?;
        writeln!(writer, "  --export-html <file>   standalone HTML")?;
        writeln!(writer, "  --diff [<rev>|<a>..<b>|<deck.pptx>] [--slides <list>] [--json]   diff git rev or .pptx*")?;
        writeln!(writer)?;
        writeln!(writer, "standalone:")?;
        writeln!(writer, "  --new <folder>   new presentation (default theme)")?;
        writeln!(writer, "  --import <deck.pptx>|<deck.json> <folder> [--theme|--slides <list>]   import .pptx* or JSON")?;
        writeln!(writer, "  --docs [<topic> [<section>]]   format reference")?;
        writeln!(writer, "  --login | --logout | --whoami   editide API key (or EDITIDE_API_KEY)")?;
        writeln!(writer, "  --install-browser | --version | --help   fetch Chromium, version, help")?;
        writeln!(writer)?;
        writeln!(writer, "<presentation> defaults to the single presentation within 3 folders below cwd.")?;
        writeln!(writer, "--slides takes ids, numbers, ranges (e.g. cover,3-5). *Needs editide API key.")?;
        Ok(())
    }
}

fn require(arguments: &[&str], option_index: usize, value_count: usize) -> Result<(), CliError> {
    if option_index + value_count >= arguments.len()
        || arguments[option_index + 1..option_index + 1 + value_count]
            .iter()
            .any(|arg| arg.starts_with('-'))
    {
        return Err(CliError(format!(
            "{} requires {value_count} value(s).",
            arguments[option_index]
        )));
    }
    Ok(())
}

fn require_no_command(command: Option<HeadlessCommand>, argument: &str) -> Result<(), CliError> {
    if command.is_some() {
        return Err(CliError(format!(
            "Use only one of --list, --outline, --slide, --element, --screenshot, --check, --comments, --picks, --resolve, --url, --export, --export-json or --export-html; found '{argument}' after another."
        )));
    }
    Ok(())
}

/// The one presentation at or below the working folder. Descent stops at a presentation, and the depth
/// cap keeps a run from the wrong folder off the rest of the disk.
pub struct PresentationDiscovery;

impl PresentationDiscovery {
    const MAXIMUM_DEPTH: usize = 3;

    pub fn find(start: &Path) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        Self::descend(start, 0, &mut roots);
        roots.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
        roots
    }

    fn descend(folder: &Path, depth: usize, roots: &mut Vec<PathBuf>) {
        if folder.join("presentation.yaml").is_file() {
            roots.push(folder.to_path_buf());
            return;
        }
        if depth == Self::MAXIMUM_DEPTH {
            return;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if Self::searchable(&path) {
                Self::descend(&path, depth + 1, roots);
            }
        }
    }

    fn searchable(folder: &Path) -> bool {
        let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
            return false;
        };
        if name.starts_with('.') || matches!(name, "bin" | "obj" | "node_modules") {
            return false;
        }
        match fs::symlink_metadata(folder) {
            Ok(meta) => meta.is_dir() && !meta.file_type().is_symlink(),
            Err(_) => false,
        }
    }
}
