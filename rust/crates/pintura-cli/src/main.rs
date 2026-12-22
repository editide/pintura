use std::collections::HashMap;
use std::env;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::process::ExitCode;

use chrono::Local;
use pintura_cli::{
    CheckRunner, CommandLineOptions, Documentation, HeadlessCommand, HeadlessRunner,
    PresentationDiscovery,
};
use pintura_edit::{CommentChange, CommentEditor, CommentList, DiffCommand, PickList, Saves};
use pintura_loader::{CommentFile, load_presentation};
use pintura_model::{full_path, relative_path};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = run(&args);
    ExitCode::from(code as u8)
}

fn run(args: &[String]) -> i32 {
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

    if options.new_folder.is_some() {
        eprintln!("--new is not supported in Milestone 1.");
        return 1;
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

    if options.account.is_some() {
        eprintln!("account commands (--login, --logout, --whoami) are not supported in Milestone 1.");
        return 1;
    }

    if options.import.is_some() {
        eprintln!("--import is not supported in Milestone 1.");
        return 1;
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
        Some(HeadlessCommand::Check) => {
            if options.revision.is_some() {
                Err("--check --diff is not supported in Milestone 1.".to_string())
            } else {
                CheckRunner::run(
                    &root,
                    options.export,
                    options.slides.as_ref(),
                    options.json,
                    &mut out,
                )
            }
        }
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
        Some(HeadlessCommand::Screenshot) => {
            Err("--screenshot is not supported in Milestone 1.".to_string())
        }
        Some(HeadlessCommand::Diff) => DiffCommand::run(
            &root,
            options.revision.as_deref().unwrap_or("HEAD"),
            options.json,
            &mut out,
            options.slides.as_ref(),
        ),
        Some(HeadlessCommand::ExportPptx) => {
            Err("--export <file> is not supported yet.".to_string())
        }
        Some(HeadlessCommand::ExportHtml) => {
            Err("--export-html is not supported yet.".to_string())
        }
        Some(HeadlessCommand::ExportJson) => {
            Err("--export-json is not supported yet.".to_string())
        }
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
        Some(HeadlessCommand::Url) => Err("--url is not supported yet.".to_string()),
        None => Err("live preview server is not supported in Milestone 1.".to_string()),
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
