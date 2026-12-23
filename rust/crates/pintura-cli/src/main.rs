use std::collections::HashMap;
use std::env;
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use chrono::Local;
use pintura_browser::{BrowserDiscovery, HeadlessBrowser};
use pintura_cli::{
    AccountCommand,    BrowserCommands, CommandLineOptions, Documentation, ExportCommand, HeadlessCommand,
    HeadlessRunner, PresentationDiscovery, Starter,
};
use pintura_edit::{CommentChange, CommentEditor, CommentList, DiffCommand, PickList, Saves};
use pintura_export::{Account, AccountCommands};
use pintura_import::{DeckDiffCommand, ImportCommand};
use pintura_loader::{CommentFile, load_presentation};
use pintura_model::{full_path, relative_path};
use pintura_server::{
    Browser, HeadlessServer, InstanceRegistry, PresentationStore, PreviewServer, ServerInstance,
    Viewers,
};
use tokio::sync::watch;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = run(&args);
    ExitCode::from(code as u8)
}

fn run(args: &[String]) -> i32 {
    if args.len() == 1 && args[0] == HeadlessBrowser::INSTALL_ARGUMENT {
        return install_browser();
    }
    if args.len() == 2 && args[0] == HeadlessServer::SERVE_ARGUMENT {
        let served = full_path(Path::new(&args[1]));
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                eprintln!("{err}");
                return 1;
            }
        };
        return runtime.block_on(HeadlessServer::serve(
            &served,
            &InstanceRegistry::default_registry(),
        ));
    }

    let options = match CommandLineOptions::parse(args) {
        Ok(opts) => opts,
        Err(err) => {
            eprintln!("{err}");
            eprintln!("run pintura --help for usage.");
            return 1;
        }
    };

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());

    if options.help {
        if let Err(err) = CommandLineOptions::print_usage(&mut out) {
            eprintln!("{err}");
            return 1;
        }
        let _ = out.flush();
        return 0;
    }

    if options.version {
        println!("1.0.0");
        return 0;
    }

    if let Some(created) = &options.new_folder {
        if let Err(err) = Starter::create(Path::new(created)) {
            eprintln!("{err}");
            return 1;
        }
        println!("created {created}; preview it with: pintura {created}");
        return 0;
    }

    if let Some(doc) = &options.documentation {
        let res = Documentation::write(doc, &mut out, options.documentation_section.as_deref());
        let _ = out.flush();
        return match res {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("{err}");
                1
            }
        };
    }

    if let Some(command) = &options.account {
        let account = Account::default_account();
        let result = match command {
            AccountCommand::Login => AccountCommands::login(&account, &mut out),
            AccountCommand::Logout => AccountCommands::logout(&account, &mut out),
            AccountCommand::WhoAmI => AccountCommands::show(&account, &mut out),
        };
        let _ = out.flush();
        return result.unwrap_or_else(|err| {
            eprintln!("{err}");
            1
        });
    }

    if let Some(import) = &options.import {
        let folder = options.import_folder.as_deref().unwrap_or_default();
        let result = ImportCommand::run(import, folder, options.theme_only, &mut out, options.slides.as_ref());
        let _ = out.flush();
        return result.unwrap_or_else(|err| {
            eprintln!("{err}");
            1
        });
    }

    let root = match &options.root {
        Some(r) => {
            let full = full_path(Path::new(r));
            if !full.join("presentation.yaml").is_file() {
                eprintln!("no presentation.yaml in {}", full.display());
                return 1;
            }
            full
        }
        None => {
            let start = match env::current_dir() {
                Ok(dir) => dir,
                Err(err) => {
                    eprintln!("{err}");
                    return 1;
                }
            };
            let found = PresentationDiscovery::find(&start);
            if found.is_empty() {
                eprintln!(
                    "no presentation found under {}; pass a presentation folder.",
                    start.display()
                );
                eprintln!("run pintura --help for usage.");
                return 1;
            }
            if found.len() > 1 {
                eprintln!(
                    "several presentations under {}; pass the one you want:",
                    start.display()
                );
                for candidate in &found {
                    eprintln!("  {}", relative_path(&start, candidate));
                }
                return 1;
            }
            found.into_iter().next().unwrap()
        }
    };

    let result = match options.command {
        Some(HeadlessCommand::Check | HeadlessCommand::Screenshot) => BrowserCommands::run(
            &root,
            &options,
            &InstanceRegistry::default_registry(),
            &mut out,
        ),
        Some(
            cmd @ (HeadlessCommand::List
            | HeadlessCommand::Outline
            | HeadlessCommand::Slide
            | HeadlessCommand::Element),
        ) => HeadlessRunner::run(
            &root,
            cmd,
            options.slide.as_deref(),
            options.element.as_deref(),
            options.json,
            &mut out,
            options.slides.as_ref(),
        ),
        Some(HeadlessCommand::Diff) => {
            let revision = options.revision.as_deref().unwrap_or("HEAD");
            let run = if DiffCommand::is_deck(revision) { DeckDiffCommand::run } else { DiffCommand::run };
            run(&root, revision, options.json, &mut out, options.slides.as_ref())
        }
        Some(HeadlessCommand::ExportPptx) => ExportCommand::pptx(
            &root,
            options.output.as_deref().unwrap_or_default(),
            options.slides.as_ref(),
            &mut out,
            &mut io::stderr(),
            io::stderr().is_terminal(),
        ),
        Some(HeadlessCommand::ExportHtml) => {
            ExportCommand::html(&root, options.output.as_deref().unwrap_or_default(), &mut out)
        }
        Some(HeadlessCommand::ExportJson) => ExportCommand::json(&root, &mut out),
        Some(HeadlessCommand::Comments) => {
            if options.resolved {
                CommentList::write_resolved(
                    &root,
                    options.json,
                    &mut out,
                    options.slides.as_ref(),
                    options.last.map(|n| n as usize),
                )
            } else {
                load_presentation(&root, None, None, None)
                    .map_err(|e| e.to_string())
                    .and_then(|p| {
                        CommentList::write(
                            &p,
                            options.json,
                            &mut out,
                            options.slides.as_ref(),
                            options.all,
                        )
                    })
            }
        }
        Some(HeadlessCommand::Resolve) => {
            let ids = options.ids.as_deref().unwrap_or(&[]);
            resolve_comments(&root, ids, &mut out)
        }
        Some(HeadlessCommand::Picks) => {
            if options.resolved {
                PickList::write_resolved(&root, options.json, &mut out)
            } else {
                load_presentation(&root, None, None, None)
                    .map_err(|e| e.to_string())
                    .and_then(|p| PickList::write(&p, options.json, &mut out))
            }
        }
        Some(HeadlessCommand::Url) => {
            let registry = InstanceRegistry::default_registry();
            match registry.find(&root, false) {
                Some(running) => writeln!(out, "{}", running.url())
                    .map(|()| 0)
                    .map_err(|e| e.to_string()),
                None => Err(format!("no server is running {}.", root.display())),
            }
        }
        None => {
            drop(out);
            return match run_preview(&root, &options) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("{err}");
                    1
                }
            };
        }
    };

    let _ = out.flush();
    match result {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{err}");
            1
        }
    }
}

fn install_browser() -> i32 {
    match BrowserDiscovery::find() {
        Ok(path) => {
            println!("using browser at {}", path.display());
            0
        }
        Err(err) => {
            eprintln!(
                "Rust Pintura drives an installed Edge, Chrome, Chromium, or cached Playwright browser directly."
            );
            eprintln!("{err}");
            1
        }
    }
}

fn resolve_comments(root: &Path, ids: &[String], output: &mut dyn Write) -> Result<i32, String> {
    let presentation = load_presentation(root, None, None, None).map_err(|e| e.to_string())?;
    let change = CommentChange {
        many: Some(
            ids.iter()
                .map(|id| CommentChange {
                    resolve: Some(id.clone()),
                    ..Default::default()
                })
                .collect(),
        ),
        ..Default::default()
    };
    let author = CommentEditor::author(root);
    let now = Local::now().naive_local();
    let snap = Saves::snapshot(root);
    CommentEditor::apply(&presentation, &change, &author, now, snap.as_ref(), None)
        .map_err(|e| e.message)?;

    let resolved = CommentFile::load_resolved(root, root, None).map_err(|e| e.to_string())?;
    let mut outcomes: HashMap<String, String> = HashMap::new();
    for comment in resolved {
        if let Some(res) = comment.resolved {
            outcomes.insert(comment.id, res.outcome);
        }
    }
    let left = CommentFile::load(root, root, None)
        .map_err(|e| e.to_string())?
        .len();
    let summary: Vec<String> = ids
        .iter()
        .map(|id| {
            let outcome = outcomes.get(id).map(String::as_str).unwrap_or("withdrawn");
            format!("{id} ({outcome})")
        })
        .collect();
    writeln!(
        output,
        "resolved {} into {}; {left} comment{} left",
        summary.join(", "),
        CommentEditor::RESOLVED_NAME,
        if left == 1 { "" } else { "s" }
    )
    .map_err(|e| e.to_string())?;
    Ok(0)
}

struct UnregisterGuard<'a> {
    registry: &'a InstanceRegistry,
    instance: &'a ServerInstance,
}

impl Drop for UnregisterGuard<'_> {
    fn drop(&mut self) {
        self.registry.unregister(self.instance);
    }
}

fn run_preview(root: &Path, options: &CommandLineOptions) -> Result<i32, String> {
    let watched = env::var("DOTNET_WATCH").ok().as_deref() == Some("1");
    let first_run = matches!(
        env::var("DOTNET_WATCH_ITERATION").ok().as_deref(),
        None | Some("1")
    );
    let registry = InstanceRegistry::default_registry();

    if !watched {
        if let Some(existing) = registry.find(root, false) {
            if options.port_specified && existing.port as i32 != options.port {
                return Err(format!(
                    "{} is already served at {}.",
                    root.display(),
                    existing.url()
                ));
            }
            println!("  already serving {} at {}", root.display(), existing.url());
            if !options.no_open {
                Browser::open(&existing.url());
            }
            return Ok(0);
        }
    }

    let assets = PreviewServer::interface_folder();
    let port = PreviewServer::choose_port(options.port as u16, options.port_specified)
        .map_err(|e| e.to_string())?;
    let store = PresentationStore::new(root, &assets, PresentationStore::stdout_log(), None, true);
    let instance = ServerInstance::new(
        std::process::id(),
        root.to_string_lossy().into_owned(),
        port,
        false,
        Some(ServerInstance::current_build()),
        None,
    );

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let viewers_tx = shutdown_tx.clone();
    let viewers = Viewers::new(Duration::from_secs(10), move || {
        println!("  stopped   {}  no page open", Local::now().format("%H:%M:%S"));
        let _ = viewers_tx.send(true);
    });
    if options.no_open && !watched {
        viewers.expect();
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    let exit = runtime.block_on(async {
        let server = PreviewServer::start_with_shutdown(
            store.clone(),
            if watched { None } else { Some(viewers.clone()) },
            port,
            shutdown_tx.clone(),
            shutdown_rx,
        )
        .await
        .map_err(|e| e.to_string())?;

        println!("  {}", root.display());
        println!("  interface {}", assets.display());
        println!("  watching for changes, serving http://localhost:{port}");

        registry.register(&instance).map_err(|e| e.to_string())?;
        let _guard = UnregisterGuard {
            registry: &registry,
            instance: &instance,
        };

        let signal_tx = shutdown_tx.clone();
        tokio::spawn(async move {
            wait_for_termination_signal().await;
            let _ = signal_tx.send(true);
        });

        if first_run && !options.no_open {
            Browser::open(&instance.url());
        }

        server.wait().await;
        Ok::<i32, String>(0)
    });

    viewers.dispose();
    store.dispose();
    exit
}

async fn wait_for_termination_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
